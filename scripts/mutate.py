#!/usr/bin/env python3
"""Semantic differential testing: mutated scripts, gdanalyzer against Godot.

Real projects are mostly correct code: they show whether gdanalyzer reports
errors Godot doesn't, much less whether it finds the errors Godot does. This
copies each project, puts one mistake in each of some of its scripts (a
misspelled method or variable, a wrong type, an argument too many or too
few...), and checks the copies with Godot and gdanalyzer, as
scripts/differential.py does.

Each mutated script is compared with the same script unmutated (a copy
checked first): the errors on new lines are the mutation's. A wrong return
type, say, gives its error on the `return` lines, not on the `func` line.
- both report a new error on a line: found (with the same message, or
  another);
- only Godot reports new errors: missed, counted by mutation and message;
- gdanalyzer reports a new error on a line Godot doesn't: a false error, a
  bug: the script exits with 1;
- neither: the mutation was harmless there (a dynamic call...).

    scripts/mutate.py ../lol-clone ../newgame
    scripts/mutate.py ../lol-clone --rounds 5 --per-project 40 --seed 7
    scripts/mutate.py --corpus --fetch        # scripts/corpus.json, as CI

Mutations are picked at random from `--seed`, so a run can be replayed.
Godot's results are cached, as for differential.py.
"""

import argparse
import json
import os
import random
import re
import shutil
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import differential as diff  # noqa: E402

IDENT = r"[A-Za-z_][A-Za-z_0-9]*"


def _method_call(line: str, rng: random.Random):
    """`x.move(` -> `x.movex(`: a method that doesn't exist."""
    hits = [m for m in re.finditer(rf"\.({IDENT})\(", line)]
    if not hits:
        return None
    m = rng.choice(hits)
    return line[: m.end(1)] + "x" + line[m.end(1):]


def _local_use(line: str, rng: random.Random, locals_: set[str]):
    """A use of a local variable, misspelled: an undeclared identifier."""
    if re.match(r"\s*(var|const|for|func|static)\b", line):
        return None
    hits = [m for m in re.finditer(rf"(?<![.\w$%\"']){IDENT}\b(?!\s*\()", line)
            if m.group(0) in locals_]
    if not hits:
        return None
    m = rng.choice(hits)
    return line[: m.end()] + "x" + line[m.end():]


def _typed_var(line: str, rng: random.Random):
    """`var a: int = ...` -> `var a: Node3D = ...`, or the other way."""
    m = re.match(rf"(\s*var {IDENT}\s*:\s*)({IDENT})(\s*=)", line)
    if not m or m.group(2) in ("Variant",):
        return None
    new = "String" if m.group(2) not in ("String", "StringName", "NodePath") else "int"
    return line[: m.start(2)] + new + line[m.end(2):]


def _return_type(line: str, rng: random.Random):
    """`func f() -> int:` -> `-> String`, or `-> void` -> `-> int`."""
    m = re.match(rf"(\s*(static\s+)?func {IDENT}\(.*\)\s*->\s*)({IDENT})(\s*:)", line)
    if not m:
        return None
    old = m.group(3)
    new = {"void": "int", "String": "int"}.get(old, "String")
    return line[: m.start(3)] + new + line[m.end(3):]


def _drop_argument(line: str, rng: random.Random):
    """`f(a, b)` -> `f(a)`: an argument too few, on a call with simple
    arguments."""
    hits = list(re.finditer(rf"\b{IDENT}\(([^()\[\]{{}}\"']+), ([^()\[\]{{}}\"',]+)\)", line))
    if not hits or re.match(r"\s*(static\s+)?func\b", line):
        return None
    m = rng.choice(hits)
    return line[: m.start(2) - 2] + line[m.end(2):]


def _extra_argument(line: str, rng: random.Random):
    """`f(a)` -> `f(a, 1)`: an argument too many."""
    hits = list(re.finditer(rf"(?<!func ){IDENT}\(([^()\[\]{{}}\"',]+)\)", line))
    if not hits or re.match(r"\s*(static\s+)?func\b", line):
        return None
    m = rng.choice(hits)
    return line[: m.end(1)] + ", 1" + line[m.end(1):]


def _string_for_number(line: str, rng: random.Random):
    """A number argument replaced by a string: a wrong argument type."""
    if re.match(r"\s*(var|const|static|func|@)", line):
        return None
    hits = list(re.finditer(r"(?<=[(,] )-?\d+(\.\d+)?(?=[,)])|(?<=\()-?\d+(\.\d+)?(?=[,)])", line))
    if not hits:
        return None
    m = rng.choice(hits)
    return line[: m.start()] + '"x"' + line[m.end():]


MUTATIONS = {
    "missing-method": _method_call,
    "undeclared-local": None,  # needs the script's locals
    "wrong-variable-type": _typed_var,
    "wrong-return-type": _return_type,
    "argument-too-few": _drop_argument,
    "argument-too-many": _extra_argument,
    "wrong-argument-type": _string_for_number,
}


def mutate(text: str, rng: random.Random):
    """One mutation of a script: (kind, line number, new text), or None."""
    lines = text.split("\n")
    locals_ = set(re.findall(rf"^\s+var ({IDENT})", text, re.M))
    candidates = []
    for number, line in enumerate(lines):
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        for kind, fn in MUTATIONS.items():
            new = _local_use(line, rng, locals_) if fn is None else fn(line, rng)
            if new is not None and new != line:
                candidates.append((kind, number, new))
    if not candidates:
        return None
    # Each kind as likely, whatever how often its lines are.
    kind = rng.choice(sorted({k for k, _, _ in candidates}))
    kind, number, new = rng.choice([c for c in candidates if c[0] == kind])
    lines[number] = new
    return kind, number + 1, "\n".join(lines)


def checked_scripts(root: Path):
    """The scripts gdcompile checks in a project: not in a hidden folder, a
    folder with a `.gdignore`, a nested project, or `addons`."""
    for folder, dirs, files in os.walk(root):
        here = Path(folder)
        dirs[:] = [d for d in dirs
                   if not d.startswith(".")
                   and not (here / d / ".gdignore").exists()
                   and not (here / d / "project.godot").exists()
                   and not (here == root and d == "addons")]
        yield from (here / f for f in files if f.endswith(".gd"))


def dependencies(copy: Path, scripts: list[Path]) -> dict[Path, set[Path]]:
    """Each script's scripts, directly or not: those it names by
    `class_name` or by path."""
    texts = {p: p.read_text(encoding="utf-8", errors="replace") for p in scripts}
    names = {}
    for p, text in texts.items():
        found = re.search(rf"^class_name\s+({IDENT})", text, re.M)
        # By path: `res://a/b.gd`, or relative (`extends "../b.gd"`).
        by_path = re.compile(rf"[\"'/]{re.escape(p.name)}[\"']")
        names[p] = ([re.compile(rf"\b{found[1]}\b")] if found else []) + [by_path]
    direct = {p: {q for q in scripts if q != p and any(n.search(texts[p]) for n in names[q])}
              for p in scripts}
    closure = {}
    for p in scripts:
        seen, todo = set(), list(direct[p])
        while todo:
            q = todo.pop()
            if q not in seen:
                seen.add(q)
                todo.extend(direct[q])
        closure[p] = seen
    return closure


def mutant(project: Path, copies: Path, rng: random.Random, per_project: int, tag: str,
           series: str, skip=frozenset()):
    """A copy of `project`, made with Godot `series`, with up to
    `per_project` scripts mutated (not those in `skip`), and
    {file: (line, kind)}."""
    digest = diff.hashlib.sha256(str(project).encode()).hexdigest()[:8]
    copy = copies / f"{project.name}-{digest}-{tag}"
    if copy.exists():
        shutil.rmtree(copy)
    # .godot too: the global class cache, which addons' classes need.
    shutil.copytree(project, copy, symlinks=True)
    # gdanalyzer follows the version of the Godot it is compared with.
    diff.set_series(copy / "project.godot", series)
    scripts = sorted(p for p in checked_scripts(copy)
                     if not p.is_symlink()
                     and str(p.relative_to(copy)).replace("\\", "/") not in skip)
    rng.shuffle(scripts)
    mutated = {}
    if per_project == 0:
        return copy, mutated
    # A script whose base class (or any script it uses) is broken too fails
    # otherwise in Godot: no two mutated scripts depend on one another.
    uses = dependencies(copy, scripts)
    taken: list[Path] = []
    for script in scripts:
        if len(mutated) >= per_project:
            break
        if any(t in uses[script] or script in uses[t] for t in taken):
            continue
        text = script.read_text(encoding="utf-8", errors="replace")
        result = mutate(text, rng)
        if result is None:
            continue
        kind, line, new = result
        script.write_text(new, encoding="utf-8")
        taken.append(script)
        mutated[str(script.relative_to(copy)).replace("\\", "/")] = (line, kind)
    return copy, mutated


def check(gdcompile, copy: Path, version: str, results: Path, godot_exe: str, notes: list):
    """(Godot's errors, gdanalyzer's errors) on `copy`, each as
    {file: {line: first message}}, or None when one fails (why, in `notes`).
    Only errors count here: Godot's warning passes are skipped."""
    cached = results / f"{diff.project_key(copy, version)}.json"
    if cached.exists():
        saved = json.loads(cached.read_text())
        if "failed" in saved:
            notes.append(f"{copy}: Godot failed before: {saved['failed']}")
            return None
        godot = {tuple(e) for e in saved["errors"]}
    else:
        found, info = diff.run(gdcompile, copy, False, godot_exe, warnings=False)
        if found is None:
            reason = info.splitlines()[-1] if info else "?"
            notes.append(f"{copy}: Godot failed: {reason}")
            cached.write_text(json.dumps({"failed": reason}))
            return None
        godot = found[0]
        cached.write_text(json.dumps({"errors": sorted(godot)}))
    found, info = diff.run(gdcompile, copy, True, godot_exe)
    if found is None:
        notes.append(f"{copy}: gdcompile --fast failed: {info}")
        return None

    def by_file(errors):
        out = {}
        for file, line, message in sorted(errors):
            out.setdefault(file, {}).setdefault(line, message)
        return out

    return by_file(godot), by_file(found[0])


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("projects", nargs="*", type=Path)
    parser.add_argument("--corpus", action="store_true", help="also mutate scripts/corpus.json")
    parser.add_argument("--fetch", action="store_true", help="clone corpus repositories that are missing")
    parser.add_argument("--rounds", type=int, default=3, help="mutated copies of each project")
    parser.add_argument("--per-project", type=int, default=30, help="scripts mutated in a copy")
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--cache", type=Path, default=diff.ROOT.parent / "gdanalyzer-corpus")
    parser.add_argument("--gdcompile-dir", type=Path, default=diff.ROOT.parent / "gdcompile")
    parser.add_argument("--godot", default=diff.os.environ.get("GODOT_EXE", "godot"))
    parser.add_argument("--list", action="store_true", help="list each missed and harmless mutation")
    parser.add_argument("--json", type=Path, help="write the totals as JSON")
    parser.add_argument("--jobs", type=int, default=diff.default_jobs(),
                        help="projects checked at a time (default: CPUs, at most 4)")
    args = parser.parse_args()
    version = diff.godot_version(args.godot)
    series = diff.godot_series(version)
    projects = [q for p in args.projects for q in diff.projects_of(p.resolve())]
    if args.corpus:
        projects += diff.corpus_projects(args.cache, args.fetch, series)
    if not projects:
        parser.error("no project: name local projects, or pass --corpus")

    gdcompile = diff.build_gdcompile(args.gdcompile_dir)
    copies = args.cache / "mutants" / series
    copies.mkdir(parents=True, exist_ok=True)
    results = args.cache / "godot-results"
    results.mkdir(parents=True, exist_ok=True)

    outcome = {k: Counter() for k in MUTATIONS}
    missed_messages = Counter()
    false_errors, listed = [], []
    def check_project(project: Path):
        """The project unmutated, then each round: (notes, base, [(copy,
        mutated, checked)]), base None when it can't be checked."""
        notes = []
        base_copy, _ = mutant(project, copies, random.Random(0), 0, "base", series)
        base = check(gdcompile, base_copy, version, results, args.godot, notes)
        if base is None:
            return notes, None, []
        # A script Godot already rejects (a missing base class...) shows
        # nothing of its mutation.
        rejected = set(base[0])
        rounds = []
        for round_ in range(args.rounds):
            rng = random.Random(f"{args.seed}:{project.name}:{round_}")
            copy, mutated = mutant(project, copies, rng, args.per_project, f"{args.seed}-{round_}",
                                   series, rejected)
            rounds.append((copy, mutated, check(gdcompile, copy, version, results, args.godot, notes)))
        return notes, base, rounds

    # Nested projects are projects of their own.
    for notes, base, rounds in diff.in_parallel(projects, check_project, args.jobs, lambda p: p.name):
        for note in notes:
            print(note)
        if base is None:
            continue
        base_godot, base_fast = base
        for copy, mutated, checked in rounds:
            if checked is None:
                continue
            godot, fast = checked
            for file, (line, kind) in mutated.items():
                g = {n: m for n, m in godot.get(file, {}).items() if n not in base_godot.get(file, {})}
                f = {n: m for n, m in fast.get(file, {}).items() if n not in base_fast.get(file, {})}
                where = f"{copy.name}/{file}:{line}"
                both = sorted(set(g) & set(f))
                for n in sorted(set(f) - set(g)):
                    false_errors.append((f"{copy.name}/{file}:{n}", kind, f[n]))
                if set(f) - set(g):
                    outcome[kind]["false error"] += 1
                elif both:
                    same = all(g[n] == f[n] for n in both)
                    outcome[kind]["same message" if same else "other message"] += 1
                elif g:
                    outcome[kind]["missed"] += 1
                    first = g[min(g)]
                    missed_messages[diff.shape(first)] += 1
                    listed.append(("missed", kind, where, first))
                else:
                    outcome[kind]["harmless"] += 1
                    listed.append(("harmless", kind, where, ""))

    print(f"{'mutation':22} {'mutants':>8} {'found':>8} {'missed':>8} {'harmless':>9} {'false':>6}")
    totals = Counter()
    for kind, c in outcome.items():
        found_ = c["same message"] + c["other message"]
        n = found_ + c["missed"] + c["harmless"] + c["false error"]
        totals.update({"mutants": n, "found": found_, "missed": c["missed"],
                       "harmless": c["harmless"], "false": c["false error"],
                       "same message": c["same message"]})
        print(f"{kind:22} {n:8} {found_:8} {c['missed']:8} {c['harmless']:9} {c['false error']:6}")
    errors = totals["found"] + totals["missed"]
    share = f"{100 * totals['found'] / errors:.1f}%" if errors else "-"
    print(f"\nGodot reports an error on {errors} mutated lines; gdanalyzer finds {totals['found']} "
          f"({share}), {totals['same message']} with Godot's message.")
    print(f"False errors: {len(false_errors)}")
    for where, kind, message in false_errors:
        print(f"FALSE ERROR {where} ({kind}): {message}")
    if missed_messages:
        print("\nMissed, by Godot's message:")
        for message, n in missed_messages.most_common(15):
            print(f"{n:6}  {message}")
    if args.list:
        for what, kind, where, message in listed:
            print(f"{what} {kind} {where} {message}")
    if args.json:
        args.json.write_text(json.dumps({
            "godot": version, "seed": args.seed, "rounds": args.rounds,
            "by_mutation": {k: dict(c) for k, c in outcome.items()},
            "mutated_lines_with_godot_error": errors, "found": totals["found"],
            "same_message": totals["same message"], "false_errors": len(false_errors),
        }, indent=2) + "\n")
    return 1 if false_errors else 0


if __name__ == "__main__":
    sys.exit(main())
