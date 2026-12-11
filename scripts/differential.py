#!/usr/bin/env python3
"""Differential testing: gdanalyzer against Godot, on real projects.

Each project is checked twice by gdcompile: by Godot (`gdcompile`) and by
gdanalyzer (`gdcompile --fast`). gdcompile is built from ../gdcompile against
this checkout of gdanalyzer, so local changes are tested.

- An error gdanalyzer reports on a line where Godot reports none is a false
  error: a bug. The script exits with 1 when there is one.
- On a line where both report an error, a different message is listed: the
  same mistake, explained otherwise (gdcompile keeps the first error of a
  line, and Godot may find another one first).
- Errors only Godot reports are what is left to port; they are counted by
  message, most frequent first.
- Warnings are compared the same way, by line and warning name, with the
  project's warning settings: a warning gdanalyzer reports where Godot
  doesn't is a false warning, a bug too.

Godot's results are cached (they don't change with gdanalyzer), keyed by the
project's scripts and settings and by the Godot version.

    scripts/differential.py                              # tests/godot-cases only
    scripts/differential.py ../lol-clone ../newgame      # local projects
    scripts/differential.py --corpus                     # scripts/corpus.json
    scripts/differential.py --corpus --fetch             # clone what is missing
    scripts/differential.py --corpus --all-warnings      # every warning on

The small projects of tests/godot-cases, each one a case checked against
Godot while porting a rule, are always included (unless --no-cases).

Each project is checked in a copy made with the Godot it is compared with:
its project.godot's `config/features` names that Godot's series (4.6, 4.7,
4.8), so that gdanalyzer follows the same version as Godot, whatever the
project was made with. The weekly workflow runs it once per version GDSuite
supports.

--all-warnings also sets every warning to "warn" in the copies (the two
typing warnings too), to compare them all on real code.

The corpus is cloned into --cache (default ../gdanalyzer-corpus) only with
--fetch. Each repository is checked out as it was for the series of the
Godot compared with: a commit pinned in scripts/corpus.json, or the newest
of its branch (fetched with --fetch) for the newest series.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent


def build_gdcompile(gdcompile_dir: Path) -> Path:
    target = ROOT / "target" / "differential"
    patch = f'patch.crates-io.gdanalyzer.path="{ROOT}"'
    # A patch is only used when its version meets gdcompile's requirement:
    # require this checkout's version, and put Cargo.toml and Cargo.lock back
    # afterwards.
    version = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
    manifest = gdcompile_dir / "Cargo.toml"
    lock = gdcompile_dir / "Cargo.lock"
    saved_manifest = manifest.read_bytes()
    saved = lock.read_bytes() if lock.exists() else None
    try:
        manifest.write_text(re.sub(r'^gdanalyzer = "[^"]*"', f'gdanalyzer = "={version}"',
                                   saved_manifest.decode(), flags=re.M))
        build = subprocess.run(
            ["cargo", "build", "--quiet", "--release", "--config", patch,
             "--target-dir", str(target)],
            cwd=gdcompile_dir, check=True, capture_output=True, text=True,
        )
        if "was not used" in build.stderr:
            sys.exit(f"gdcompile was not built against this checkout:\n{build.stderr}")
    finally:
        manifest.write_bytes(saved_manifest)
        if saved is not None:
            lock.write_bytes(saved)
    return target / "release" / "gdcompile"


def godot_version(godot: str) -> str:
    out = subprocess.run([godot, "--version"], capture_output=True, text=True).stdout
    return out.strip().splitlines()[-1] if out.strip() else "unknown"


def godot_series(version: str) -> str:
    """`4.7.2.stable.official.abc` -> `4.7`."""
    match = re.match(r"(\d+)\.(\d+)", version)
    if not match:
        sys.exit(f"can't tell Godot's version from {version!r}")
    return f"{match[1]}.{match[2]}"


def set_series(project_godot: Path, series: str) -> None:
    """Makes `config/features` name `series` (keeping its other features,
    such as "GL Compatibility"): gdanalyzer follows the version it names."""
    lines = project_godot.read_text().splitlines()
    for i, line in enumerate(lines):
        if line.startswith("config/features="):
            features = re.findall(r'"([^"]*)"', line)
            features = [series] + [f for f in features if not re.fullmatch(r"\d+\.\d+", f)]
            lines[i] = "config/features=PackedStringArray(" + ", ".join(f'"{f}"' for f in features) + ")"
            break
    else:
        feature = f'config/features=PackedStringArray("{series}")'
        if "[application]" in lines:
            at = lines.index("[application]") + 1
            lines[at:at] = [feature]
        else:
            lines += ["", "[application]", "", feature]
    project_godot.write_text("\n".join(lines) + "\n")


def project_key(project: Path, version: str) -> str:
    # "warnings": results that hold the warnings too.
    digest = hashlib.sha256(f"{version} warnings".encode())
    for path in sorted(project.rglob("*")):
        if ".godot" in path.parts or not path.is_file():
            continue
        if path.suffix in (".gd", ".godot", ".tscn", ".tres", ".import", ".gdignore"):
            digest.update(str(path.relative_to(project)).encode())
            digest.update(path.read_bytes())
    return digest.hexdigest()[:20]


def default_jobs() -> int:
    """Projects checked at a time: one Godot each, a CPU each."""
    return min(4, os.cpu_count() or 1)


def in_parallel(items: list, work, jobs: int, name) -> list:
    """`work(item)` for each of `items`, `jobs` at a time, in order. Each one
    done is counted on stderr, as `[3/149] name (12s)`, out of the results
    that the summary prints on stdout."""
    results = [None] * len(items)
    start = time.monotonic()
    with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        futures = {pool.submit(work, item): i for i, item in enumerate(items)}
        for done, future in enumerate(as_completed(futures), 1):
            i = futures[future]
            results[i] = future.result()
            print(f"[{done}/{len(items)}] {name(items[i])} ({time.monotonic() - start:.0f}s)",
                  file=sys.stderr, flush=True)
    return results


def run(gdcompile: Path, project: Path, fast: bool, godot: str, warnings: bool = True):
    """gdcompile on `project`: ((errors, warnings), scripts checked), or
    (None, why it failed). Without `warnings`, Godot's warning passes are
    skipped (the warnings found are then only those set to "error")."""
    args = [str(gdcompile), "--project-root", str(project), "--format", "json"]
    # Addons too: third-party code is more code to compare.
    args += ["."] + (["addons"] if (project / "addons").is_dir() else [])
    if fast:
        args.append("--fast")
    else:
        args += ["--godot-exe", godot]
    if not warnings:
        args.append("--no-warnings")
    out = subprocess.run(args, capture_output=True, text=True)
    try:
        report = json.loads(out.stdout)
    except json.JSONDecodeError:
        return None, out.stderr.strip() or out.stdout.strip()
    if "tool_error" in report:
        return None, report["tool_error"]
    # A warning the project sets to "error" is an error, named after it.
    errors = {
        (d["file"], d["line"], d["message"])
        for d in report["diagnostics"]
        if d["rule"] == "gdscript" and d.get("code") != "load-error"
    }
    warnings = {
        (d["file"], d["line"], d["code"])
        for d in report["diagnostics"]
        if d["rule"] == "gdscript-warning"
    }
    return (errors, warnings), report["files_checked"]


def copy_for(project: Path, copies: Path, series: str, all_warnings: bool) -> Path:
    """A copy of `project` made with Godot `series`, and with every warning
    set to "warn" when `all_warnings`."""
    digest = hashlib.sha256(str(project).encode()).hexdigest()[:12]
    copy = copies / f"{project.name}-{digest}"
    if copy.exists():
        shutil.rmtree(copy)
    shutil.copytree(project, copy, symlinks=True)
    set_series(copy / "project.godot", series)
    if all_warnings:
        all_warnings_on(copy)
    return copy


def all_warnings_on(copy: Path) -> None:
    """Sets every warning to "warn" in `copy`'s project.godot."""
    text = (copy / "project.godot").read_text()
    lines = [line for line in text.splitlines()
             if not line.startswith("gdscript/warnings/")]
    warnings = ["gdscript/warnings/enable=true",
                'gdscript/warnings/directory_rules={"res://addons": 0}']
    warnings += [f"gdscript/warnings/{code}=1" for code in WARNING_CODES]
    if "[debug]" in lines:
        at = lines.index("[debug]") + 1
        lines[at:at] = warnings
    else:
        lines += ["", "[debug]", ""] + warnings
    (copy / "project.godot").write_text("\n".join(lines) + "\n")


WARNING_CODES = [
    code.lower() for code in re.findall(
        r'"([A-Z_]+)",', (ROOT / "src" / "warning.rs").read_text().split("pub const CODES")[1].split("];")[0])
]


def shape(message: str) -> str:
    """A message with its names and types left out, to count kinds of errors."""
    return re.sub(r'"[^"]*"', '"…"', message)


def projects_of(folder: Path):
    found = []
    for path in sorted(folder.rglob("project.godot")):
        if not any(part.startswith(".") for part in path.relative_to(folder).parts):
            found.append(path.parent)
    return found


def corpus_revision(repo: dict, series: str) -> str:
    """What to check out of `repo` for Godot `series`: its pinned commit, or
    the newest of its branch for a series not pinned."""
    return repo["commits"].get(series) or f"origin/{repo['branch']}"


def corpus_projects(cache: Path, fetch: bool, series: str):
    """The projects of scripts/corpus.json, each repository checked out as it
    was for Godot `series`. With `fetch`, missing repositories are cloned and
    followed branches updated."""
    corpus = json.loads((HERE / "corpus.json").read_text())
    projects = []
    for repo in corpus["repositories"]:
        dest = cache / repo["name"]
        if not dest.exists():
            if not fetch:
                print(f"skipped {repo['name']}: not in {cache} (pass --fetch to clone it)")
                continue
            cache.mkdir(parents=True, exist_ok=True)
            subprocess.run(["git", "clone", "--quiet", repo["url"], str(dest)], check=True)
        revision = corpus_revision(repo, series)
        if fetch and series not in repo["commits"]:
            subprocess.run(["git", "-C", str(dest), "fetch", "--quiet", "origin", repo["branch"]],
                           check=True)
        # Forced: Godot's imports rewrite some files of the clone, which
        # is only ever the repository as it was.
        subprocess.run(["git", "-C", str(dest), "checkout", "--quiet", "--force", "--detach",
                        revision], check=True)
        commit = subprocess.run(["git", "-C", str(dest), "rev-parse", "--short", "HEAD"],
                                check=True, capture_output=True, text=True).stdout.strip()
        print(f"{repo['name']} at {commit} ({revision}), for Godot {series}")
        projects += projects_of(dest)
    return projects


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("projects", nargs="*", type=Path, help="local Godot projects")
    parser.add_argument("--corpus", action="store_true", help="also check scripts/corpus.json")
    parser.add_argument("--no-cases", action="store_true", help="leave out tests/godot-cases")
    parser.add_argument("--fetch", action="store_true", help="clone corpus repositories that are missing")
    parser.add_argument("--cache", type=Path, default=ROOT.parent / "gdanalyzer-corpus")
    parser.add_argument("--gdcompile-dir", type=Path, default=ROOT.parent / "gdcompile")
    parser.add_argument("--list-missed", action="store_true",
                        help="list each error and warning only Godot reports, with its place")
    parser.add_argument("--all-warnings", action="store_true",
                        help="set every warning to \"warn\" in a copy of each project")
    parser.add_argument("--godot", default=os.environ.get("GODOT_EXE", "godot"))
    parser.add_argument("--top", type=int, default=25, help="kinds of missed errors to list")
    parser.add_argument("--jobs", type=int, default=default_jobs(),
                        help="projects checked at a time (default: CPUs, at most 4)")
    parser.add_argument("--json", type=Path, help="write the totals as JSON")
    parser.add_argument("--coverage-json", type=Path,
                        help="also write the projects' type coverage (examples/coverage.rs) as JSON")
    args = parser.parse_args()

    version = godot_version(args.godot)
    series = godot_series(version)
    # Nested projects included: each folder with a project.godot.
    projects = [q for p in args.projects for q in projects_of(p.resolve())]
    if not args.no_cases:
        projects += projects_of(ROOT / "tests" / "godot-cases")
    if args.corpus:
        projects += corpus_projects(args.cache, args.fetch, series)
    if not projects:
        parser.error("no project: name local projects, or pass --corpus")

    if args.coverage_json:
        coverage = subprocess.run(
            ["cargo", "run", "--quiet", "--release", "--example", "coverage", "--"]
            + [str(p) for p in projects],
            cwd=ROOT, check=True, capture_output=True, text=True,
        )
        args.coverage_json.write_text(coverage.stdout)
        types = json.loads(coverage.stdout)
        print(f"Types: {types['expressions_typed_percent']}% of expressions, "
              f"{types['scripts_fully_typed_percent']}% of scripts fully typed")

    copies = args.cache / ("all-warnings" if args.all_warnings else "as-godot") / series
    copies.mkdir(parents=True, exist_ok=True)
    projects = [copy_for(p, copies, series, args.all_warnings) for p in projects]

    gdcompile = build_gdcompile(args.gdcompile_dir)
    results = args.cache / "godot-results"
    results.mkdir(parents=True, exist_ok=True)

    false_errors, other_message, missed = [], [], Counter()
    false_warnings, other_warnings, missed_warnings = [], [], Counter()
    missed_list = []
    totals = Counter()

    def check(project: Path):
        """(Godot's errors and warnings, gdanalyzer's, scripts checked), or
        why it couldn't be compared."""
        cached = results / f"{project_key(project, version)}.json"
        if cached.exists():
            saved = json.loads(cached.read_text())
            # A project Godot could not check (a crash or a timeout) is not
            # tried again.
            if "failed" in saved:
                return f"{project}: Godot failed before: {saved['failed']}"
            godot = {tuple(e) for e in saved["errors"]}
            godot_warnings = {tuple(w) for w in saved["warnings"]}
        else:
            found, info = run(gdcompile, project, False, args.godot)
            if found is None:
                reason = info.splitlines()[-1] if info else "?"
                cached.write_text(json.dumps({"failed": reason}))
                return f"{project}: Godot failed: {reason}"
            godot, godot_warnings = found
            cached.write_text(json.dumps({"errors": sorted(godot),
                                          "warnings": sorted(godot_warnings)}))
        found, info = run(gdcompile, project, True, args.godot)
        if found is None:
            return f"{project}: gdcompile --fast failed: {info}"
        return godot, godot_warnings, found[0], found[1], info

    checked = in_parallel(projects, check, args.jobs, lambda p: p.name)
    for project, result in zip(projects, checked):
        if isinstance(result, str):
            print(result)
            continue
        godot, godot_warnings, fast, fast_warnings, info = result
        totals["projects"] += 1
        totals["scripts"] += info
        totals["godot"] += len(godot)
        totals["both"] += len(godot & fast)
        godot_lines = {(file, line) for file, line, _ in godot}
        for error in sorted(fast - godot):
            if error[:2] in godot_lines:
                other_message.append((project, error))
            else:
                false_errors.append((project, error))
        for error in sorted(godot - fast):
            missed[shape(error[2])] += 1
            missed_list.append((project, error))
        totals["godot warnings"] += len(godot_warnings)
        totals["both warnings"] += len(godot_warnings & fast_warnings)
        godot_warning_lines = {(file, line) for file, line, _ in godot_warnings}
        for warning in sorted(fast_warnings - godot_warnings):
            # gdcompile keeps the first warning of a line: another one there
            # is one Godot reports first, and gdanalyzer misses.
            if warning[:2] in godot_warning_lines:
                other_warnings.append((project, warning))
            else:
                false_warnings.append((project, warning))
        for warning in sorted(godot_warnings - fast_warnings):
            missed_warnings[warning[2]] += 1
            missed_list.append((project, warning))

    print(f"{totals['projects']} projects, {totals['scripts']} scripts: "
          f"Godot reports {totals['godot']} errors, gdanalyzer {totals['both']} of them, "
          f"and {len(false_errors)} false error(s); "
          f"{len(other_message)} other message(s) on a line Godot reports.")
    for project, (file, line, message) in false_errors:
        print(f"FALSE ERROR {project}/{file}:{line}: {message}")
    for project, (file, line, message) in other_message:
        print(f"other message {project}/{file}:{line}: {message}")
    print(f"Warnings: Godot reports {totals['godot warnings']}, "
          f"gdanalyzer {totals['both warnings']} of them, "
          f"and {len(false_warnings)} false warning(s); "
          f"{len(other_warnings)} other warning(s) on a line Godot reports.")
    for project, (file, line, code) in false_warnings:
        print(f"FALSE WARNING {project}/{file}:{line}: {code}")
    for project, (file, line, code) in other_warnings:
        print(f"other warning {project}/{file}:{line}: {code}")
    if missed_warnings:
        print(f"\nMissed warnings ({sum(missed_warnings.values())}):")
        for code, n in missed_warnings.most_common(args.top):
            print(f"{n:6}  {code}")
    if missed:
        print(f"\nMissed, by kind ({sum(missed.values())}):")
        for message, n in missed.most_common(args.top):
            print(f"{n:6}  {message}")
    if args.json:
        args.json.write_text(json.dumps({
            "godot": version, "projects": totals["projects"], "scripts": totals["scripts"],
            "all_warnings": args.all_warnings,
            "errors": {"godot": totals["godot"], "found": totals["both"],
                       "false": len(false_errors), "other_message": len(other_message)},
            "warnings": {"godot": totals["godot warnings"], "found": totals["both warnings"],
                         "false": len(false_warnings)},
            "missed_errors": [{"message": m, "count": n} for m, n in missed.most_common(args.top)],
            "missed_warnings": [{"code": c, "count": n} for c, n in missed_warnings.most_common(args.top)],
        }, indent=2) + "\n")
    if args.list_missed:
        for project, (file, line, message) in sorted(missed_list):
            print(f"missed {project.name}/{file}:{line}: {message}")
    return 1 if false_errors or false_warnings else 0


if __name__ == "__main__":
    sys.exit(main())
