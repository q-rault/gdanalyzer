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
3. Done: 495 of Godot's 496 analyzer tests match exactly. The one left
   (`analyzer/errors/cyclic_reference.gd`, line 31) is a cycle through a
   member of another script ("Could not resolve external class member"):
   it needs the cross-script resolution state, and a wrong guess there
   would be a false error.
4. Done: gdsyntax's `Error` nodes are lowered to *unknown* types, so code
   being typed is analyzed, and a scope error placed before a syntax error
   is reported first, as Godot does.

## What is ported

- Parsing (gdsyntax plus the lowering): all of it, identifiers that look
  like a keyword included (Unicode's confusables, from `unicode-security`).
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
  `self`; calls (`reduce_call`, `validate_call_arg`) to script methods,
  native and built-in methods, utility and GDScript functions and built-in
  constructors, with their arity, argument types, return values and
  static, abstract, virtual and `super` errors; enums of scripts (named and
  unnamed) and of the engine (global, built-in and native) as types and
  values (`Enum.VALUE`); `await` types and lambdas; abstract classes and
  override signatures; variable and class annotations (`@export` checks,
  `@onready`, `@tool`, `@static_unload`); typed array and dictionary
  literals; `for` loop variables; `get_node` shorthands; returns
  (`resolve_return`); casts (`reduce_cast`); subscripts with an index; and
  the unused, shadowing (base scripts included), confusable, narrowing,
  integer division, missing tool, unsafe property, method, call argument
  and cast access, return value discarded, static called on instance,
  missing await, unsafe void return and enum (`INT_AS_ENUM_*`,
  `ENUM_VARIABLE_WITHOUT_DEFAULT`), confusable identifiers, temporary
  modifications and capture reassignments warnings; constant arrays and
  utility functions on constants; getter and setter types; local
  constants as types; abstract native classes; cyclic references within
  a script.

Not ported yet: cycles through members of other scripts, autoloads as
types, non-GDScript resources.
