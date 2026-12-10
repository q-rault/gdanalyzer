# gdanalyzer

GDScript's type analyzer, translated from Godot's own and checked against
Godot's test suite. It gives every expression of a script a type, and a
value when it is a constant, and reports Godot's errors and warnings with
Godot's messages, without running the engine.

```rust
let source = "extends Node\n\nfunc _ready() -> void:\n\tvar speed: int = \"fast\"\n";
let report = gdanalyzer::check_like_godot_tests(source, "res://player.gd");
assert_eq!(
    report,
    "GDTEST_ANALYZER_ERROR\n\
     >> ERROR at line 4: Cannot assign a value of type \"String\" as \"int\".\n\
     >> ERROR at line 4: Cannot assign a value of type String to variable \"speed\" with specified type int.\n"
);
```

Status: **early**. It follows Godot **4.8-stable**, and checks a project
made with Godot 4.6, 4.7 or 4.8 against that version's engine API and analyzer. Parsing is complete;
the analyzer covers a first slice of Godot's (see
[the roadmap](docs/roadmap.md)). What it does not cover yet gets an
*unknown* type and is not checked, so gdanalyzer reports less than Godot but
never an error Godot would not report.

## How it works

- **Parsing** is [gdsyntax](https://github.com/q-rault/gdsyntax)'s, the
  lossless parser of the [gdsuite](https://github.com/q-rault/gdsuite)
  tools. `lower` turns its tree into the tree Godot's analyzer works on, and
  does what Godot's parser does beyond syntax: scopes, names declared twice,
  the parser's warnings, Godot's line and column extents.
- **The analyzer** (`analyzer`) is a translation of `gdscript_analyzer.cpp`,
  function by function, in the same order and with the same messages, so a
  new Godot version is a diff to carry over.
- **The engine API** (`engine`) comes from Godot itself:
  `data/engine-4.8.json`, `data/engine-4.7.2.json` and `data/engine-4.6.3.json` are extracted from
  `godot --dump-extension-api` by `scripts/slim_api.py` (the `engine-data`
  workflow does it for any release). A project's version is the one in
  `config/features` of its `project.godot`: a 4.6 project doesn't see what
  4.7 added, such as new classes, new arguments and the
  `CONFUSABLE_TEMPORARY_MODIFICATION` warning. Godot 4.5 projects get 4.6's
  API: 4.5 is deprecated. What 4.8 changed in the analyzer applies to 4.8
  projects only: uses of locals counted while analyzing, `ONREADY_WITH_CAST`,
  `self.free()`, constant color codes and `char()` codes, a class extending
  itself or its own members, and some messages.

- **Renaming** (`rename`) uses what the analysis resolved: a local in its
  function, or a member variable, constant, function or signal at the
  references that resolve to it in the whole project, and nothing when a
  name could still mean it (an access on a value of unknown type, the name
  in a string or a scene). Checked on lol-clone: 345 members renamed, and
  Godot reports the same errors as before.

[docs/design.md](docs/design.md) explains why it is built this way, and how
the lowering matches Godot.

## Using it

```toml
[dependencies]
gdanalyzer = "0.3"
```

`check_like_godot_tests(source, path)` returns what Godot's test runner
prints: `GDTEST_OK` and the warnings, or `GDTEST_PARSER_ERROR` /
`GDTEST_ANALYZER_ERROR` and the errors. To work with the tree itself:

```rust
use gdanalyzer::{analyzer::Analyzer, lower, warning};

let source = "extends Node\n\nfunc _ready() -> void:\n\tvar half: int = 5 / 2\n\tprint(half)\n";
let mut script = lower::parse(source, "res://player.gd");
if script.errors.is_empty() {
    Analyzer::new(&mut script).analyze();
}
script.apply_pending_warnings();
for w in &script.warnings {
    // line 4: Integer division. Decimal part will be discarded.
    println!("line {}: {}", w.start_line, warning::message(w.code, &w.symbols));
}
```

Every node of `script.tree` then has its type (`datatype`) and, for
constant expressions, its value (`reduced_value`). Analyzed alone, a
script knows other scripts' `class_name`s by name only
(`analyzer::set_global_classes`); `project::Project` analyzes a whole
project, with its script classes, autoloads and resources.

`uses::script_uses` lists the scripts a script uses by `class_name`, by
autoload, or only through a type (`spawner.make().hp`), as the analysis
resolved them: the exact counterpart of `gdsyntax::project`, which reads
names from the text.

`script.warnings` holds every warning, as Godot's tests print them. To
report them as Godot does in a project, apply its settings
(`debug/gdscript/warnings/*` in `project.godot`): ignored warnings go,
those set to "error" become errors, and excluded folders report none.

```rust,ignore
let project = gdanalyzer::project::Project::open(root);
let (mut script, parsed) = project.analyze_source(&source, "res://player.gd");
if parsed {
    script.apply_warning_settings(project.warning_settings());
}
```

### Inferred types

`inferred::declarations` lists the declarations written without a type
and the type inferred for each, and `inferred::add_type` writes one, on
request: it refuses a type that can't be written, or that would make the
script fail. The `gdanalyzer` command does both:

```console
$ gdanalyzer types player.gd
player.gd:2:5: var speed: float
player.gd:3:5: var count: int (:=)
$ gdanalyzer add-type player.gd:2 --write
player.gd:2: var speed: float = 4.0
$ gdanalyzer add-type player.gd:4
gdanalyzer: player.gd:4: with the type, line 7 would fail: Cannot assign a value of type "int" as "String".
```

## How it is tested

Godot's own GDScript tests are the reference: `conformance` runs the
scripts of `modules/gdscript/tests/scripts` (Godot 4.8 below) and compares the status and
every error and warning with Godot's expected output.

```text
category                      exact      status only
analyzer/errors           66/66           66/66
analyzer/features        105/105         105/105
analyzer/warnings         36/36           36/36
parser/errors             77/77           77/77
parser/features           84/84           84/84
parser/warnings           20/20           20/20
runtime/errors            22/22           22/22
runtime/features          99/99           99/99
TOTAL                    509/509         509/509
false errors (Godot OK, gdanalyzer error): 0
```

"exact" means the same status and the same errors or warnings, line by
line. Most `features` and `runtime` tests expect no warning, so an analyzer
that reports nothing passes them: the columns that matter are the `errors`
and `warnings` ones, and the false errors, which must stay at 0.

`cargo test` runs the same suite as a floor (no false error, no panic, at
least 509 exact for 4.8 and 496 for 4.7). It reads the test scripts gdsyntax vendors: clone
[gdsyntax](https://github.com/q-rault/gdsyntax) next to this repository, or
set `GDANALYZER_GODOT_TESTS` to its `tests/godot/4.8` folder. The 4.7
scripts next to it are checked too, as a 4.7 project.

```bash
cargo test
just conformance            # the table above
just conformance -v errors  # with the differences, for tests whose path contains "errors"
just check                  # fmt, clippy and the tests, as CI runs them
```

On real projects, `just differential ../my-game` compares gdanalyzer with
Godot through gdcompile (`gdcompile` and `gdcompile --fast`, built from
`../gdcompile` against this checkout): any error gdanalyzer reports on a
line where Godot reports none is a false error, and the script exits
with 1. Warnings are compared the same way, with each project's settings;
`--all-warnings` turns every one of them on. On the corpus (149 projects,
483 scripts, Godot 4.7.2): all 244 of Godot's errors found, 0 false
errors, and 0 false warnings with every warning on (2,821 of Godot's 2,828
found). `docs/fidelity.json` holds the latest weekly numbers, with the type
coverage: the share of expressions gdanalyzer types (98.8%), and of scripts
it types completely (72.2%), the ones `gdcompile --hybrid` checks without
Godot (`examples/coverage.rs`, `coverage::type_coverage`).

Real code is mostly correct, so it exercises few errors. `just mutate
../my-game` checks copies of the projects with one mistake put in each of
some of their scripts (a misspelled method or variable, a wrong type, an
argument too many or too few...), script by script against Godot; it also
fails on a false error. CI runs both on the corpus every week.

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE),
at your option. The analyzer is translated from Godot's, and the engine data
is extracted from Godot; both are MIT-licensed
([Godot's license](data/LICENSE-GODOT.txt)).

Releases: see [PUBLISHING.md](PUBLISHING.md).
