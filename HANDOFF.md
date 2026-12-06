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

Consequence: parsing changes go in gdsyntax, scope and warning emulation in
`lower.rs`. gdanalyzer's own tokenizer and parser were removed on
2026-12-06 (branch `lowering-switch`).

## The lowering (`src/lower.rs`)

`lower::parse(source, path) -> ParsedScript` runs `gdsyntax::parse`. On
syntax errors it returns gdsyntax's errors and lowers nothing (Godot doesn't
analyze a script that doesn't parse). Otherwise it builds the `Tree` Godot's
parser builds, and does what gdsyntax leaves out:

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
  inline setters/getters become `@var_setter` / `@var_getter` functions;
- the end of the file: Godot's tokenizer adds a newline when it reaches the
  end, so a token on the last character ends at column 1 of the next line,
  and the end-of-file token (and its dedents) sits at column 1, one line
  past the last (two if the file ends with a newline);
- Godot's annotation stack: a statement annotation that ends its block
  (`@warning_ignore(...)` then a dedent) goes to the next statement or
  member, even outside that block.

`src/script.rs` holds what the lowering produces and the analyzer mutates
(`ParsedScript`: tree, errors, warnings, ignored lines) and the annotation
rules of `gdscript_parser.cpp` both use.

Pitfalls met:

- Godot's `is_identifier` includes `PI`, `TAU`, `INF`, `NAN`: they are
  Identifier nodes, not literals.
- rowan's `first_token` / `last_token` / `next_token` / `prev_token` stop at
  empty nodes (an empty SUITE, a PARAM ending in one): use
  `token_at_offset`, with a subtree fallback (`find_forward`, `backward`).
- Preload's path and assert's arguments sit under ARG_LIST.
- `var match` and similar: names can be MATCH_KW, WHEN_KW or CONST_* tokens.

Validation before the old parser was removed (`src/dump.rs` and
`src/bin/lowering.rs`, in git history at 3f3a67e, compared both trees per
script): Godot's 543 test scripts, about 1,000 scripts of real projects
(`../lol-clone` with gdUnit4 and GUT, gdtest, gdsuite, gdtidy, newgame) and
6,000 mutated scripts gave identical trees, extents, warnings and first
errors, 0 panics, except 3 mutants: a scope error (a duplicate name, a
`@warning_ignore_restore` without start) before a syntax error. Godot
reports the scope error first; the lowering only sees gdsyntax's syntax
error. Both say the script fails.

```bash
cargo build --release
./target/release/conformance ../gdsyntax/tests/godot/4.7   # 414/496 exact, 0 false errors
cargo test                                                  # the same, as a floor
```

Known limits: an error-free tree only, so a scope error placed before a
syntax error is not reported first. Not optimized: the full check is about
47 ms over the 543 scripts (gdsyntax 11 ms, lowering about 29 ms); it walks
rowan nodes repeatedly. In gdsuite the gdsyntax tree would be shared, so
only the lowering is extra.

## gdsyntax fixes (not released)

`gdsyntax::literal::string_value` dropped the backslash before a quote or a
backslash in raw strings. Godot keeps raw strings verbatim: `r"\""` is `\"`
(`tests/godot/4.7/parser/features/r_strings.out`). Fixed in
`../gdsyntax/src/literal.rs` (539b471, pushed).

Indentation errors on one line (mixed tabs and spaces, the other indent
character, an unindent between levels) came out in the wrong order. Godot's
tokenizer pushes them on a stack and its parser pops them, so the last one
pushed is reported first: "Unindent doesn't match..." before "Mixed use...".
Fixed in `../gdsyntax/src/lexer/mod.rs` (branch `indent-error-order`).

gdtidy (`fmt.rs`) and gdhealth (`extract.rs`) use gdsyntax 0.1.6 from
crates.io, so they get these fixes with the next gdsyntax release.

## Next steps

1. Keep a `SyntaxNodePtr` or `TextRange` in each `Node` for exact spans.
2. Optimize the lowering (one walk per node, no repeated token searches).
3. Resume porting the analyzer: script classes as types and script
   inheritance first (from `gdsyntax::project`), then calls, enums,
   subscripts, casts.
4. Later: lower `Error` nodes to *unknown* types to analyze code being typed
   (this also lifts the scope-error-before-syntax-error limit).
5. Release gdsyntax with the raw-string and indentation-error fixes.
