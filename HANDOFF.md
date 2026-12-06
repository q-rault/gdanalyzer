# Handoff: gdanalyzer and gdsyntax

Where the two crates stand, what was decided and why, and what comes next.
Written 2026-12-06, on branch `lowering-prototype` (not committed yet).

## The two crates

- **gdsyntax** (`../gdsyntax`, published on crates.io, 0.1.6): a lossless
  rowan CST for GDScript, ported from Godot's tokenizer and parser. Syntax
  only. It deliberately leaves out scope errors (listed in
  `tests/godot/semantic-errors.txt`), bounds nesting at 256, and is the base
  of gdtidy, gdtest and gdhealth. `gdsyntax::project` (`Graph::build`)
  already builds the project's `class_name` / `extends` / `preload` table.
- **gdanalyzer** (this repo, proof of concept): Godot 4.7.2's tokenizer,
  parser and analyzer ported to Rust function by function, checked against
  Godot's own test suite (`conformance`). Its rule: silence over guessing,
  0 false errors (scripts Godot accepts that gdanalyzer rejects).

## Why gdanalyzer matters beyond gdcompile

The first goal is to replace the headless Godot run that gdcompile uses to
check scripts. The bigger value is a **semantic model of GDScript outside
Godot**: a type on every node, plus the engine API of a given version
(`data/engine-X.json`), in milliseconds, anywhere (WASM included). Uses
discussed:

- a standalone LSP (hover types, inlay hints, go to definition, references,
  completion) and per-keystroke diagnostics in the gdsuite addon;
- safe refactorings: project-wide rename including `.tscn` signal
  connections, **auto-typing** (`var x = …` → `var x: int = …`, to let a
  project turn on `untyped_declaration`), signature changes;
- checks Godot doesn't do statically: `$Path` / `%Unique` typed and checked
  from the scene, `.tscn` signal connections against method signatures;
- **Godot upgrade checks**: load another `engine-X.Y.json` and ask "does
  this project compile under 4.8?";
- sharper gdsuite tools: real call graph and dead code in gdhealth,
  function-level test selection and pre-filtered mutants in gdtest,
  type-aware lint rules in gdtidy;
- AI agents: a semantic MCP server, a millisecond generate → check loop;
- differential testing and fuzzing against Godot (upstream bug reports).

Suggested first deliveries: auto-typing and version-compatibility checks.
Most project-level uses need script classes and script inheritance ported
first.

## Architecture decision: lowering (option C)

Problem: two ports of the same `gdscript_parser.cpp` (gdsyntax and
gdanalyzer's `tokenizer.rs` + `parser.rs`, about 4.6k lines each), so every
Godot release has to be carried over twice. And LSP, rename and autofixes
need types **and** a lossless tree.

Constraint: `analyzer.rs` is a translation of `gdscript_analyzer.cpp`, which
mutates Godot's AST in place (`datatype`, `reduced_value`, `usages`, block
`locals`, class `members`). Rewriting it over rowan would lose "a new Godot
version is a diff to carry over" on the biggest file. **The analyzer keeps a
Godot-shaped AST**; only where that AST comes from changes.

Options considered:

- A. keep both parsers, bridge by positions: double maintenance, positions
  are ambiguous (several nodes share a range). Rejected.
- B. gdsyntax's parser builds both trees at once: puts scopes and warnings in
  a crate that is purely syntactic and used by four tools. Rejected.
- **C. lower gdsyntax's CST into the Godot AST, inside gdanalyzer**
  (rust-analyzer's CST → HIR model). Chosen.
- D. drop gdsyntax for gdanalyzer's parser: loses losslessness, byte
  offsets, the nesting bound, and four tools depend on it. Rejected.

Why C: one parser port to follow (gdsyntax already has `godot.toml` and
`just godot-sync`); each node can keep a pointer into the lossless tree for
exact spans; the deep-nesting stack overflow goes away (an LSP must not
crash); script classes can come from `gdsyntax::project` instead of the
global `OnceLock` (`set_global_classes`), which allows several projects and
incremental work.

Consequence: **stop working on gdanalyzer's own parser.** The 4
`parser/errors` tests that still differ are not worth fixing there.

## The prototype (`src/lower.rs`)

`lower::parse(source, path) -> Parser` runs `gdsyntax::parse`. On syntax
errors it returns gdsyntax's errors and lowers nothing (Godot doesn't analyze
a script that doesn't parse). Otherwise it builds the same `Tree` as
`Parser::parse`, and does what gdsyntax leaves out:

- per-suite locals and identifier resolution at parse time, `add_usage`;
- duplicate-name errors (members, locals);
- `@tool`, `@icon`, `@static_unload`, `@abstract`, `@warning_ignore*`;
- parser warnings: EMPTY_FILE, STANDALONE_EXPRESSION, STANDALONE_TERNARY,
  RETURN_VALUE_DISCARDED, UNREACHABLE_CODE, UNREACHABLE_PATTERN;
- Godot's extents, which warnings' lines depend on: binary, ternary,
  assignment, cast, subscript, attribute, call and type-test nodes start at
  their left operand; declarations end before their newline; a Type starts
  at the token before it; a suite starts at its first statement token; an
  `elif` is an If inside an else Suite; DEDENT doesn't move extents; a
  NEWLINE token is one column wide, and the empty one at EOF sits on col−1;
  inline setters/getters become `@var_setter` / `@var_getter` functions.

Pitfalls met:

- Godot's `is_identifier` includes `PI`, `TAU`, `INF`, `NAN`: they are
  Identifier nodes, not literals.
- rowan's `first_token` / `last_token` / `next_token` / `prev_token` stop at
  empty nodes (an empty SUITE, a PARAM ending in one): use
  `token_at_offset`, with a subtree fallback (`find_forward`, `backward`).
- Preload's path and assert's arguments sit under ARG_LIST.
- `var match` and similar: names can be MATCH_KW, WHEN_KW or CONST_* tokens.

Migration oracle: `src/dump.rs` (canonical form of a tree, independent of
allocation order) and `src/bin/lowering.rs` (compares parser vs lowering per
script). Results on the 543 scripts of `../gdsyntax/tests/godot/4.7`: 470
identical trees, extents and warnings, 73 identical first errors, 0
differences, 0 panics; `conformance --lower` gives the same 414/496 exact,
449/496 status, 0 false errors; 10,820 fuzzed scripts, 0 panics.

```bash
cargo build --release
./target/release/lowering ../gdsyntax/tests/godot/4.7
./target/release/conformance ../gdsyntax/tests/godot/4.7 --lower
```

Known limits: an error-free tree only, so a scope error placed before a
syntax error is not reported first (no test has that case). Not optimized:
the full check is about 47 ms over the 543 scripts vs 26 ms with the parser
(gdsyntax 11 ms, lowering about 29 ms); it walks rowan nodes repeatedly. In
gdsuite the gdsyntax tree would be shared, so only the lowering is extra.

Other changes on the branch: `gdsyntax` as a path dependency, `pub(crate)`
on five parser helpers, `check_like_godot_tests_lowered` in `lib.rs`, a
`--lower` flag on `conformance`, a README section.

## gdsyntax raw strings (fixed 2026-12-06, not released)

`gdsyntax::literal::string_value` dropped the backslash before a quote or a
backslash in raw strings. Godot keeps raw strings verbatim: `r"\""` is `\"`
(`tests/godot/4.7/parser/features/r_strings.out`). Fixed in
`../gdsyntax/src/literal.rs`, with a test that checks every raw string of
`r_strings.gd` against `r_strings.out`; uncommitted on gdsyntax's `main`.
The workaround in `lower.rs` was removed. gdtidy (`fmt.rs`) and gdhealth
(`extract.rs`) use gdsyntax 0.1.6 from crates.io, so they get the fix with
the next gdsyntax release.

## Next steps

1. Run `lowering` on real projects too (gdsyntax's `GDSYNTAX_CORPUS`).
2. When everything matches, switch `check_like_godot_tests` to the lowering
   and delete `parser.rs` and `tokenizer.rs`.
3. Keep a `SyntaxNodePtr` or `TextRange` in each `Node` for exact spans.
4. Optimize the lowering (one walk per node, no repeated token searches).
5. Resume porting the analyzer: script classes as types and script
   inheritance first (from `gdsyntax::project`), then calls, enums,
   subscripts, casts.
6. Later: lower `Error` nodes to *unknown* types to analyze code being typed.
