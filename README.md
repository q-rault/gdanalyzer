# gdanalyzer

GDScript's analyzer (`modules/gdscript` in Godot), ported to Rust function
by function and checked against Godot's own test suite. Scripts are parsed
by [gdsyntax](../gdsyntax), then lowered into the tree Godot's analyzer
works on.

Status: **proof of concept**, to measure how fast such a port can go. Target:
Godot **4.7.2-stable**.

## Approach

- **Translate, don't reinvent.** `analyzer.rs` follows
  `gdscript_analyzer.cpp`: same functions, same order, same messages, so a
  new Godot version is a diff to carry over. Syntax is gdsyntax's port of
  `gdscript_tokenizer.cpp` and `gdscript_parser.cpp`; what Godot's parser
  does beyond syntax is in `lower.rs`.
- **Godot's tests are the oracle.** `conformance` runs the scripts of
  `modules/gdscript/tests/scripts/{parser,analyzer,runtime}` and compares the
  status line and every error and warning with Godot's `.out` files.
- **Silence over guessing.** What the port doesn't cover yet gets an
  *unknown* type, and every check that involves it is skipped. The number
  that matters for a checker is the *false errors* count: scripts Godot
  accepts and gdanalyzer rejects. It must stay at 0.
- **Engine API from Godot itself.** `data/engine-4.7.2.json` is extracted
  from `godot --dump-extension-api` by `scripts/slim_api.py`.

## Results (Godot 4.7.2 test suite)

```
category                      exact      status only
analyzer/errors           14/63           20/63
analyzer/features        104/107         107/107
analyzer/warnings         10/24           24/24
parser/errors             72/76           72/76
parser/features           85/85           85/85
parser/warnings           23/27           27/27
runtime/errors            13/20           20/20
runtime/features          93/94           94/94
TOTAL                    414/496         449/496
false errors (Godot OK, gdanalyzer error): 0
```

"exact" means the same status and the same errors or warnings, line by line.
Caveat: most `features` and `runtime` tests expect no warning at all, so an
analyzer that reports nothing already passes them. The meaningful columns
are `parser/errors`, `analyzer/errors`, `*/warnings` and the false errors.

What's ported:

- parsing (gdsyntax plus `lower.rs`): all of it (4 parser error tests
  still differ);
- analyzer, first slice: declared and inferred types (`resolve_assignable`),
  built-in and native type specifiers, identifiers (locals, members, native
  base members, globals), literals, arrays, dictionaries (duplicate keys),
  binary/unary/ternary operators with constant folding, assignments and
  constants, type tests, unused/shadowing/confusable/narrowing/integer
  division warnings. 18 of the analyzer's 203 `push_error` calls and 22 of
  its 69 `push_warning` calls.

Not ported yet: script classes as types, inheritance from scripts, enums,
calls and their arguments, subscripts, casts, `await`, lambdas' captures,
`super`, abstract classes, `@export` checks, getters/setters, return checks,
the unsafe-* warnings.

## Lowering from gdsyntax

`lower.rs` builds the analyzer's tree from gdsyntax's lossless tree, so that
one port of `gdscript_parser.cpp` serves every tool. It does what gdsyntax
leaves out on purpose: scopes and identifier resolution, names declared
twice, `@tool`/`@icon`/`@warning_ignore*` bookkeeping, the parser's
warnings, and Godot's node extents. `script.rs` holds the result: tree,
errors, warnings, and the annotation rules the analyzer shares.

Before gdanalyzer's own tokenizer and parser were removed, the lowered tree
was compared with theirs node for node (structure, extents, errors,
warnings) on Godot's 543 test scripts, about 1,000 scripts of real projects
and 6,000 mutated ones: identical, except when a script has both a syntax
error and an earlier scope error (see `HANDOFF.md`).

## Usage

```
cargo build --release
./target/release/conformance <godot>/modules/gdscript/tests/scripts [-v] [filter]
cargo test   # Godot's tests vendored in ../gdsyntax: 0 false errors, >= 414 exact
```

The whole suite runs in under 0.1 s.
