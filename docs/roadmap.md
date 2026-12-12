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

- Done (gdcompile 0.3.0): a `--fast` option. It analyzes the scripts gdcompile would
  check (same targets, same skipped folders) with `project::Project`, and
  reports what Godot's loader would: the first syntax error of a script,
  or all its analyzer errors, as `gdscript` errors with the same messages
  and lines. No shaders, resources, warnings or `--strict`: it says so in
  its summary line. Like Godot's check, it keeps the first error of a
  line.
- Next: a hybrid default. gdanalyzer runs first and its errors are
  reported at once; Godot runs only for what gdanalyzer doesn't cover
  (shaders, resources, warnings set by the project), or not at all when
  the project has none.
- Done: warnings. The project's settings (`debug/gdscript/warnings/*`
  in `project.godot`, directory rules included) set each warning's
  level; one set to "error" is reported as an error, with Godot's suffix.

### 2. Showing inferred types, adding a type on request

Types are never added automatically. What gdanalyzer infers is shown,
and a type is written only when the user asks for it.

- Done: `inferred::declarations` lists each declaration without a type
  (`var`, `const`, parameter with a default, `for` variable), with or
  without `:=`, its inferred type and how to write it, if it can be
  (`Player`, `Player.State`, `Array[Node]`; not an inner class, a script
  without `class_name`, `Variant`). `gdanalyzer types` prints it
  (`a.gd:2:5: var speed: float`).
- Done: `inferred::add_type`, and `gdanalyzer add-type FILE:LINE[:NAME]
  [--write]`, write one declaration's type (`var x = 1` and `var x := 1`
  → `var x: int = 1`, `for n in` → `for n: Node in`). Refused when the
  script has errors, when the type can't be written, and when the script
  with the type would have an error (a later `x = "a"`). Other scripts
  are not checked again. On lol-clone, all 1,034 types it accepted, added
  together, gave Godot no new error.
- Done: a language server, `gdsuite lsp` (in gdsuite): errors and
  warnings as you type, the inferred type on hover and as an inlay hint,
  and **Add the type** as a code action.
- Next: a selection at once; functions' inferred return types.

### 3. Autoloads and non-GDScript resources

The two gaps that matter most on real projects.

- Done: an autoload enabled as a global (`*`) that is a script is an
  instance of that script's class (`Global.score` typed), its class as a
  type and in `extends` ("Singleton X is not a GDScript." for a scene).
  An autoload not enabled as a global is no name, as in Godot.
- Left: a scene autoload. Godot types it by its root's script only once
  the autoload exists, in the editor; on the command line it is a `Node`.
  It stays unknown.
- Done: a preload of a scene or `.scn` is a `PackedScene`, a shader a
  `Shader`, a `.tres` its header's class or its script's, an imported
  file its `.import` file's type (`CompressedTexture2D`).
- Left: the values of a `.tres` (Godot folds `preload("x.tres").power`
  to its value), binary `.res` files.
- Each was checked against Godot on small projects.

### 4. Differential testing on real projects

Godot's tests all pass, so they can't find more bugs. The risk of a false
error is now in code they don't exercise.

- Done: `scripts/differential.py` (`just differential`) checks projects
  with gdcompile and `gdcompile --fast`, built against this checkout,
  addons and nested projects included. An error gdanalyzer reports on a
  line where Godot reports none is a false error; the errors only Godot
  reports are counted by kind, most frequent first. Godot's results are
  cached.
- Corpus: `scripts/corpus.json` pins `godotengine/godot-demo-projects`
  for each Godot series (the newest follows its branch); it is cloned
  only with `--fetch` (about 570 MB). On lol-clone and its
  nested projects: 197 of Godot's 254 errors, no false error. Left to
  port, by frequency: Godot's errors on operands typed `Nil` after an
  undeclared name, and `extends` of a missing path.
- Done: warnings. With `--all-warnings`, every warning on: on the corpus
  (149 projects, 483 scripts, Godot 4.7.2), 2,821 of Godot's 2,828
  warnings found, no false error and no false warning.
  `docs/fidelity.json` holds the latest weekly numbers.
- Done: a scheduled CI job (`differential.yml`).
- Done: a semantic bench, `scripts/mutate.py` (`just mutate`). Real
  projects are mostly correct code, so they exercise few errors: it puts
  one mistake in each of some scripts (a misspelled method or variable, a
  wrong type, an argument too many or too few, a string for a number) and
  compares with Godot script by script. Its first run found that calls
  on constants (`Vector2(1.0)`, `maxf(1.0)`), which Godot evaluates while
  analyzing, weren't checked: on lol-clone, 94.5% of the mutated lines
  Godot rejects were found, 99.6% since (99.1% on the corpus).

### 5. Godot versions

- Done: the engine API of Godot 4.6.2 and 4.7.2
  (`engine::GodotVersion`), picked from `project.godot`'s
  `config/features`; warnings 4.7 added are not reported for 4.6. A
  scheduled job (`engine-data.yml`) checks the data against each
  release's `extension_api.json`.
- Done: Godot 4.6.3, 4.7.2 and 4.8, the latest three series. What one
  version does differently is a named rule in one table (`rules::Rules`,
  `GodotVersion::rules()`), never a version number in the code: adding a
  version is adding its row, and a rule left with the same value in every
  supported version is removed with its code (a test says which).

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

Not ported yet: scene autoloads as types, the values of resources, a
constant built from a packed array's constructor (`const A :=
PackedInt32Array([1, 2])`, not a constant expression for Godot), the
`REDUNDANT_STATIC_UNLOAD` and `DEPRECATED_KEYWORD` warnings, and Godot's
downgrade of a weakly typed member to `Variant`
(`downgrade_node_type_source`): methods are looked up on a weak base only
when it is exactly known.
