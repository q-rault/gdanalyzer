# Roadmap

## What it is for

The first use is checking scripts without running Godot: gdcompile, in
[gdsuite](https://github.com/q-rault/gdsuite), starts a headless Godot to
compile-check a project; gdanalyzer can answer most of that in
milliseconds.

The larger one is a model of GDScript's meaning outside the engine: a type
on every node and the engine API of a given Godot version, anywhere Rust
runs (WebAssembly included). It opens:

- **Editor features**: a standalone language server (hover types, inlay
  hints, go to definition, references, completion) and diagnostics on every
  keystroke in the gdsuite editor addon.
- **Safe refactorings**: renaming across a project, `.tscn` signal
  connections included; adding types (`var x = 1` → `var x: int = 1`), so a
  project can turn on the `untyped_declaration` warning; changing
  signatures.
- **Checks Godot does not make statically**: `$Path` and `%Unique` nodes
  typed and checked against the scene, signal connections in `.tscn` files
  checked against method signatures.
- **Upgrade checks**: load another `engine-X.Y.json` and ask whether a
  project still compiles under that Godot version.
- **Sharper gdsuite tools**: a real call graph and dead code in gdhealth,
  test selection by function and pre-filtered mutants in gdtest, lint rules
  that know types in gdtidy.
- **Tools for AI agents**: a fast generate-then-check loop, a semantic MCP
  server.
- **Differential testing** against Godot, which can find bugs upstream.

The first deliveries suggested are adding types and upgrade checks. Most
project-level uses need script classes and inheritance first.

## Next steps

1. Done: each node keeps its exact span (`Node::span`, a `TextRange` in
   gdsyntax's tree).
2. Done: the lowering walks a flattened tree once (7 ms instead of 29 ms
   over Godot's tests).
3. Carry on with the analyzer: script classes as types and inheritance
   from scripts first (from `gdsyntax::project`), then calls and their
   arguments, enums, subscripts, casts.
4. Done: gdsyntax's `Error` nodes are lowered to *unknown* types, so code
   being typed is analyzed, and a scope error placed before a syntax error
   is reported first, as Godot does.

## What is ported

- Parsing (gdsyntax plus the lowering): all of it; 4 of Godot's parser
  error tests still differ.
- Analyzer, a first slice: declared and inferred types, built-in and native
  type specifiers, identifiers (locals, members, members of native bases,
  globals), literals, arrays, dictionaries (duplicate keys),
  binary, unary and ternary operators with constant folding, assignments
  and constants, type tests, and the unused, shadowing, confusable,
  narrowing and integer division warnings. That is 18 of the analyzer's 203
  errors and 22 of its 69 warnings.

Not ported yet: script classes as types, inheritance from scripts, enums,
calls and their arguments, subscripts, casts, `await`, lambdas' captures,
`super`, abstract classes, `@export` checks, getters and setters, return
checks, the `UNSAFE_*` warnings.
