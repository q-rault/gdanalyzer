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
  connections included; adding a type on request (`var x = 1` →
  `var x: int = 1`), one declaration or a selection at a time, never as an
  automatic rewrite; changing signatures.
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

The first deliveries are checks without Godot in gdcompile, showing the
inferred types, and upgrade checks (see Next steps).

## Next steps

Done: exact spans on every node, a lowering in one walk of a flattened
tree, `Error` nodes lowered to *unknown* types, and all 496 of Godot's
analyzer tests matching exactly.

### 1. Checks without Godot in gdcompile

gdcompile starts a headless Godot to compile-check a project (seconds,
and a Godot install). gdanalyzer answers the GDScript part in
milliseconds, with no Godot.

- First step: a `--fast` option. It analyzes the scripts gdcompile would
  check (same targets, same skipped folders) with `project::Project`, and
  reports what Godot's loader would: the first syntax error of a script,
  or all its analyzer errors, as `gdscript` errors with the same messages
  and lines. No shaders, resources, warnings or `--strict`: it says so in
  its summary line.
- Next: a hybrid default. gdanalyzer runs first and its errors are
  reported at once; Godot runs only for what gdanalyzer doesn't cover
  (shaders, resources, warnings set by the project), or not at all when
  the project has none.
- Warnings: read the project's warning settings (`debug/gdscript/
  warnings/*` in `project.godot`) and report what Godot would at those
  levels.

### 2. Showing inferred types, adding a type on request

Types are never added automatically. What gdanalyzer infers is shown,
and a type is written only when the user asks for it.

- Show: for each declaration without a type (`var`, `const`, parameter,
  `for` variable, function without a return type), the type gdanalyzer
  infers, as an inlay hint and on hover in a language server, and in a
  CLI listing (`file:line: speed: float`).
- Add on request: a code action on one declaration, or on a selection,
  writes the inferred type (`var x = 1` → `var x: int = 1`, `:=` kept as
  it is or turned into `: T =`, as the user picks). Only for types that
  can be written (no unknown, no `Variant` guess), and only when the
  analysis of the script has no error.
- Uses the spans of the lowered tree, so the edit keeps the rest of the
  line as it was.

### 3. Autoloads and non-GDScript resources

The two gaps that matter most on real projects.

- Autoloads as types: an autoload that is a script is an instance of that
  script's class (`Global.score` typed); a scene autoload is typed as its
  root node's script, read from the `.tscn`.
- Resources: `preload("x.tscn")` is a `PackedScene`, `preload("x.png")` a
  `Texture2D`, and so on, from the file's extension and, for `.tres` and
  `.tscn`, its header (`[gd_resource type="..."]`).
- Each is checked against Godot on small projects before it is relied on.

### 4. Differential testing on real projects

Godot's tests all pass, so they can't find more bugs. The risk of a false
error is now in code they don't exercise.

- A corpus of open-source Godot 4 projects (pinned commits), checked with
  `godot --check-only` and with gdanalyzer: any error gdanalyzer reports
  that Godot doesn't is a bug, and a script that reproduces it becomes a
  test.
- Run on demand and in a scheduled CI job, not on every push (it needs
  Godot and the corpus).
- What Godot reports and gdanalyzer doesn't is the list of what is left
  to port, by frequency.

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
  constants as types; abstract native classes; cyclic references, within
  a script and through a member of another script.

Not ported yet: autoloads as types, non-GDScript resources.
