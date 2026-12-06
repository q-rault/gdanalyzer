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

1. Keep a pointer into gdsyntax's tree (`SyntaxNodePtr` or `TextRange`) in
   each node, for exact spans.
2. Optimize the lowering: one walk per node, no repeated token searches.
3. Carry on with the analyzer: calls and their arguments, enums,
   subscripts, casts (script classes as types and inheritance from scripts
   are done, within a `project::Project`).
4. Lower gdsyntax's `Error` nodes to *unknown* types, so that code being
   typed can be analyzed. This also reports a scope error placed before a
   syntax error first, as Godot does.

## What is ported

- Parsing (gdsyntax plus the lowering): all of it; 4 of Godot's parser
  error tests still differ.
- Projects (`project::Project`): a folder or sources in memory; the
  `class_name`s are types, and the scripts a script extends or preloads
  are analyzed on demand, once, and cached, safe in dependency cycles.
- Analyzer: declared and inferred types, built-in and native type
  specifiers, script classes as types (global classes, inner classes,
  preloaded scripts, `A.B` chains), class inheritance from native classes,
  script paths, global classes, inner classes and preloaded constants,
  member lookup through script inheritance chains then the native base
  (`reduce_identifier_from_base`), identifiers (locals, members, globals,
  static context), attributes on objects and built-in values, literals,
  arrays, dictionaries (duplicate keys), binary, unary and ternary operators
  with constant folding, assignments and constants, type tests, preloads,
  `self`, and the unused, shadowing (base scripts included), confusable,
  narrowing, integer division, missing tool and unsafe property access
  warnings.

Not ported yet: enums, calls and their arguments, subscripts, casts,
`await`, lambdas' captures, `super`, abstract classes, `@export` checks,
getters and setters, return checks, most `UNSAFE_*` warnings, autoloads
as types, non-GDScript resources.
