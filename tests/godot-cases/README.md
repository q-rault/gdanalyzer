# Cases checked against Godot

Small Godot projects, each written while porting a rule of Godot's analyzer
and compared line by line with Godot 4.7.2. `scripts/differential.py` always
includes them, so a change that breaks one shows up as a missed or false
error.

| Project | What it covers |
|---|---|
| `nil-constants` | typed constants whose value failed hold `null` |
| `undeclared-inference` | `:=` from undeclared names and types not found (containers, signals, loops) |
| `external-nil-constants` | such constants read from another script |
| `missing-files` | missing autoload scripts and `extends` paths |
| `failed-inheritance` | analysis stopping after an inheritance error |
| `external-members` | `Could not resolve external class member` / `class`, once per analysis |
| `comparison-operands` | `==` and `!=` between types that have no such operator (`1 == "1"`) |
| `null-object` | a failed `preload`: a null object, not `null` |
| `constant-calls` | built-in constructors and math functions on constants: Godot calls them while analyzing (`Vector2(1.0)`, `String(1)`, `maxf(1.0)`) |

Each folder is its own project: several declare the same `class_name`.
Godot's results are cached by the bench; `.godot/` is not committed.
