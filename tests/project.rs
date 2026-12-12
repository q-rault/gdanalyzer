//! Scripts analyzed within a project: script classes as types, inheritance
//! from scripts, and member lookup through it.

use gdanalyzer::project::Project;

fn project(files: &[(&str, &str)]) -> Project {
    let mut p = Project::new();
    for (path, source) in files {
        p.add_script(path, source);
    }
    p
}

fn check(p: &Project, path: &str) -> String {
    p.check_like_godot_tests(path).expect("script exists")
}

const ACTOR: &str = "\
class_name Actor
extends Node

const SPEED := 4.0
var health: int = 10
signal died

func hit(amount: int) -> int:
\thealth -= amount
\treturn health

class Stats:
\tvar armor: int = 0
";

#[test]
fn global_class_is_a_type() {
    let p = project(&[
        ("res://actor.gd", ACTOR),
        (
            "res://main.gd",
            "extends Node\n\nfunc f(actor: Actor) -> void:\n\tvar node: Node = actor\n\tvar text: String = actor\n\tprint(node, text)\n",
        ),
    ]);
    let out = check(&p, "res://main.gd");
    assert!(out.starts_with("GDTEST_ANALYZER_ERROR"), "{out}");
    assert!(
        out.contains(
            "line 5: Cannot assign a value of type Actor to variable \"text\" with specified type String."
        ),
        "{out}"
    );
    assert!(!out.contains("line 4"), "Actor is a Node: {out}");
}

#[test]
fn a_class_is_not_its_unrelated_class() {
    let p = project(&[
        ("res://actor.gd", ACTOR),
        ("res://item.gd", "class_name Item\nextends RefCounted\n"),
        (
            "res://main.gd",
            "func f(actor: Actor) -> void:\n\tvar item: Item = actor\n\tprint(item)\n",
        ),
    ]);
    let out = check(&p, "res://main.gd");
    assert!(
        out.contains(
            "Cannot assign a value of type Actor to variable \"item\" with specified type Item."
        ),
        "{out}"
    );
}

#[test]
fn members_are_inherited_from_a_global_class() {
    let p = project(&[
        ("res://actor.gd", ACTOR),
        (
            "res://player.gd",
            "extends Actor\n\nfunc _ready() -> void:\n\tvar a: String = health\n\tvar b: float = SPEED\n\tprint(a, b, name)\n",
        ),
    ]);
    let out = check(&p, "res://player.gd");
    assert_eq!(
        out,
        "GDTEST_ANALYZER_ERROR\n>> ERROR at line 4: Cannot assign a value of type int to variable \"a\" with specified type String.\n"
    );
}

#[test]
fn members_are_inherited_from_a_script_path() {
    let p = project(&[
        ("res://actors/actor.gd", ACTOR),
        (
            "res://actors/player.gd",
            "extends \"actor.gd\"\n\nfunc _ready() -> void:\n\tvar a: String = health\n\tprint(a)\n",
        ),
        (
            "res://enemy.gd",
            "extends \"./actors/player.gd\"\n\nfunc _process(_delta: float) -> void:\n\tvar s: Stats = Stats.new()\n\tvar a: String = s.armor\n\tprint(a)\n",
        ),
    ]);
    let out = check(&p, "res://actors/player.gd");
    assert!(
        out.contains("line 4: Cannot assign a value of type int"),
        "{out}"
    );
    let out = check(&p, "res://enemy.gd");
    assert!(
        out.contains("line 5: Cannot assign a value of type int"),
        "{out}"
    );
}

#[test]
fn inner_classes_of_another_script() {
    let p = project(&[
        ("res://actor.gd", ACTOR),
        (
            "res://main.gd",
            "func f(stats: Actor.Stats) -> void:\n\tvar armor: String = stats.armor\n\tvar x: Actor.Missing\n\tprint(armor, x)\n",
        ),
    ]);
    let out = check(&p, "res://main.gd");
    assert!(
        out.contains("line 2: Cannot assign a value of type int to variable \"armor\""),
        "{out}"
    );
    assert!(
        out.contains("line 3: Could not find type \"Missing\" under base \"Actor\"."),
        "{out}"
    );
}

#[test]
fn preloaded_scripts_are_types() {
    let p = project(&[
        ("res://lib/actor.gd", ACTOR),
        (
            "res://main.gd",
            "const A = preload(\"lib/actor.gd\")\n\nfunc f(a: A) -> void:\n\tvar s: String = A.SPEED\n\tvar h: int = a.health\n\tprint(s, h)\n",
        ),
    ]);
    let out = check(&p, "res://main.gd");
    assert_eq!(
        out,
        "GDTEST_ANALYZER_ERROR\n>> ERROR at line 4: Cannot assign a value of type \"float\" as \"String\".\n>> ERROR at line 4: Cannot assign a value of type float to variable \"s\" with specified type String.\n"
    );
}

#[test]
fn shadowing_a_member_of_a_script_base() {
    let p = project(&[
        ("res://actor.gd", ACTOR),
        (
            "res://player.gd",
            "extends Actor\n\nfunc f() -> void:\n\tvar health := 3\n\tprint(health)\n",
        ),
    ]);
    let out = check(&p, "res://player.gd");
    assert!(
        out.contains("(SHADOWED_VARIABLE_BASE_CLASS) The local variable \"health\" is shadowing an already-declared variable at line 5 in the base class \"Actor\"."),
        "{out}"
    );
}

#[test]
fn unknown_and_missing_scripts_stay_silent() {
    let p = project(&[(
        "res://main.gd",
        "extends \"res://missing.gd\"\n\nfunc f() -> void:\n\tvar a: String = anything\n\tprint(a, more.stuff)\n",
    )]);
    assert_eq!(check(&p, "res://main.gd"), "GDTEST_OK\n");
}

#[test]
fn dependency_cycles_are_safe() {
    let p = project(&[
        (
            "res://a.gd",
            "class_name A\nconst B_SCRIPT = preload(\"b.gd\")\nvar b: B\n\nfunc f() -> int:\n\treturn b.value\n",
        ),
        (
            "res://b.gd",
            "class_name B\nconst A_SCRIPT = preload(\"a.gd\")\nvar value: int = 1\nvar a: A\n\nfunc g() -> void:\n\tprint(a.b)\n",
        ),
        ("res://c.gd", "extends \"d.gd\"\n"),
        ("res://d.gd", "extends \"c.gd\"\n"),
    ]);
    assert_eq!(check(&p, "res://a.gd"), "GDTEST_OK\n");
    assert_eq!(check(&p, "res://b.gd"), "GDTEST_OK\n");
    // Godot reports the cycle; the port stays silent, without looping.
    assert!(!check(&p, "res://c.gd").contains("PANIC"));
}

#[test]
fn missing_base_class_is_reported_in_a_project() {
    let p = project(&[("res://main.gd", "extends Nothing\n")]);
    assert_eq!(
        check(&p, "res://main.gd"),
        "GDTEST_ANALYZER_ERROR\n>> ERROR at line 1: Could not find base class \"Nothing\".\n"
    );
}

#[test]
fn project_from_disk() {
    let dir = std::env::temp_dir().join(format!("gdanalyzer-project-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("actors")).unwrap();
    std::fs::create_dir_all(dir.join(".hidden")).unwrap();
    std::fs::write(dir.join("project.godot"), "config_version=5\n").unwrap();
    std::fs::write(dir.join("actors/actor.gd"), ACTOR).unwrap();
    std::fs::write(dir.join(".hidden/other.gd"), "class_name Hidden\n").unwrap();
    std::fs::write(
        dir.join("main.gd"),
        "extends Actor\n\nfunc f() -> void:\n\tvar a: String = health\n\tprint(a)\n",
    )
    .unwrap();
    let p = Project::open(&dir);
    assert_eq!(p.class_path("Actor"), Some("res://actors/actor.gd"));
    assert_eq!(p.class_path("Hidden"), None);
    let out = check(&p, "res://main.gd");
    assert!(
        out.contains("line 4: Cannot assign a value of type int"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn calls_to_script_methods_check_arguments() {
    let p = project(&[
        ("res://actor.gd", ACTOR),
        (
            "res://main.gd",
            "extends Node\n\nfunc f(actor: Actor) -> void:\n\tactor.hit()\n\tactor.hit(1, 2)\n\tactor.hit(\"a\")\n\tvar left: int = actor.hit(1)\n\tprint(left)\n",
        ),
    ]);
    let out = check(&p, "res://main.gd");
    assert!(
        out.contains("Too few arguments for \"hit()\" call. Expected at least 1 but received 0."),
        "{out}"
    );
    assert!(
        out.contains("Too many arguments for \"hit()\" call. Expected at most 1 but received 2."),
        "{out}"
    );
    assert!(
        out.contains("Invalid argument for \"hit()\" function: argument 1 should be \"int\" but is \"String\"."),
        "{out}"
    );
    assert!(!out.contains("line 7"), "{out}");
    let p = project(&[
        ("res://actor.gd", ACTOR),
        (
            "res://main.gd",
            "extends Node\n\nfunc f(actor: Actor) -> void:\n\tactor.jump()\n\tjump()\n",
        ),
    ]);
    let out = check(&p, "res://main.gd");
    assert!(
        out.contains("Function \"jump()\" not found in base self."),
        "{out}"
    );
    // Errors hide warnings in the report: check the unsafe call alone.
    let p = project(&[
        ("res://actor.gd", ACTOR),
        (
            "res://main.gd",
            "extends Node\n\nfunc f(actor: Actor) -> void:\n\tactor.jump()\n",
        ),
    ]);
    let out = check(&p, "res://main.gd");
    assert!(out.contains("UNSAFE_METHOD_ACCESS"), "{out}");
}

#[test]
fn calls_to_engine_and_utility_functions() {
    let p = project(&[(
        "res://main.gd",
        "extends Node\n\nfunc _ready() -> void:\n\tvar x = print(1)\n\tadd_child()\n\tvar n := 1\n\tvar v := Vector2(n, n, n)\n\tfree()\n\tprint(x, v)\n\nfunc g() -> void:\n\treturn print(2)\n",
    )]);
    let out = check(&p, "res://main.gd");
    assert!(
        out.contains("Cannot get return value of call to \"print()\" because it returns \"void\"."),
        "{out}"
    );
    assert!(
        out.contains("Too few arguments for \"add_child()\" call."),
        "{out}"
    );
    assert!(
        out.contains("No constructor of \"Vector2\" matches the signature"),
        "{out}"
    );
    // `free()` exists, and a void call may be returned from a void function.
    assert!(!out.contains("free"), "{out}");
    assert!(!out.contains("line 12"), "{out}");
}

#[test]
fn script_enums_are_types() {
    let p = project(&[
        (
            "res://items.gd",
            "class_name Items\n\nenum Kind { SWORD, SHIELD = 5, BOW }\nenum { LOOSE }\n",
        ),
        (
            "res://main.gd",
            "extends Node\n\nenum Other { A, B }\n\nfunc f(kind: Items.Kind) -> Items.Kind:\n\tvar k: Items.Kind = Other.A\n\tkind = Items.Kind.BOW\n\tvar n: int = Items.Kind.SHIELD\n\tprint(k, n, Items.Kind.MISSING)\n\treturn Other.B\n",
        ),
    ]);
    let out = check(&p, "res://main.gd");
    assert!(
        out.contains("Cannot assign a value of type main.gd.Other to variable \"k\" with specified type Items.Kind."),
        "{out}"
    );
    assert!(
        out.contains("Cannot find member \"MISSING\" in base \"Items.Kind\"."),
        "{out}"
    );
    assert!(
        out.contains("Cannot return value of type \"main.gd.Other\" because the function return type is \"Items.Kind\"."),
        "{out}"
    );
    assert!(!out.contains("line 7"), "{out}");
    assert!(!out.contains("line 8"), "{out}");
}

#[test]
fn enum_warnings() {
    let p = project(&[(
        "res://main.gd",
        "extends Node\n\nenum E { A = 1, B = A + 1 }\nvar e: E\nvar f: E = 0\n\nfunc g() -> void:\n\tprint(e, f)\n",
    )]);
    let out = check(&p, "res://main.gd");
    assert!(out.contains("ENUM_VARIABLE_WITHOUT_DEFAULT"), "{out}");
    assert!(out.contains("INT_AS_ENUM_WITHOUT_CAST"), "{out}");
    assert!(out.contains("INT_AS_ENUM_WITHOUT_MATCH"), "{out}");
}

#[test]
fn casts() {
    let p = project(&[(
        "res://main.gd",
        "extends Node\n\nfunc f(n: int, r: RefCounted, o: Object, v) -> void:\n\tprint(n as Array, n as Node, r as int, o as Node)\n\tvar s := \"1\" as int\n\tprint(s, v as int)\n",
    )]);
    let out = check(&p, "res://main.gd");
    assert!(
        out.contains("Invalid cast. Cannot convert from \"int\" to \"Array\"."),
        "{out}"
    );
    assert!(
        out.contains("Invalid cast. Cannot convert from \"int\" to \"Node\"."),
        "{out}"
    );
    assert!(
        out.contains("Invalid cast. Cannot convert from \"RefCounted\" to \"int\"."),
        "{out}"
    );
    assert!(
        out.contains("Cannot cast a value of type \"String\" as \"int\"."),
        "{out}"
    );
    // A downcast between objects is valid.
    assert!(!out.contains("\"Object\" to \"Node\""), "{out}");
    let p = project(&[(
        "res://main.gd",
        "extends Node\n\nenum E { A }\n\nfunc f(v) -> void:\n\tprint(v as int, 3 as E)\n",
    )]);
    let out = check(&p, "res://main.gd");
    assert!(out.contains("UNSAFE_CAST"), "{out}");
    assert!(out.contains("INT_AS_ENUM_WITHOUT_MATCH"), "{out}");
}

#[test]
fn subscripts() {
    let p = project(&[(
        "res://main.gd",
        "extends Node\n\nfunc f(a: Array[int], n: int, v: Vector2, node: Node) -> void:\n\tprint(a[true], n[0], node[0])\n\tvar x: String = a[0]\n\tvar y: float = v[0]\n\tprint(x, y)\n",
    )]);
    let out = check(&p, "res://main.gd");
    assert!(
        out.contains("Invalid index type \"bool\" for a base of type \"Array[int]\"."),
        "{out}"
    );
    assert!(
        out.contains("Cannot use subscript operator on a base of type \"int\"."),
        "{out}"
    );
    assert!(
        out.contains("Only \"String\" or \"StringName\" can be used as index for type \"Node\", but received \"int\"."),
        "{out}"
    );
    assert!(
        out.contains(
            "Cannot assign a value of type int to variable \"x\" with specified type String."
        ),
        "{out}"
    );
    assert!(!out.contains("line 6"), "{out}");
}

#[test]
fn a_native_class_is_an_object() {
    // `Node` as a value is a GDScriptNativeClass, which is a RefCounted.
    let p = project(&[(
        "res://main.gd",
        "extends Node\n\nfunc take(o: Object) -> void:\n\tprint(o)\n\nfunc f() -> void:\n\ttake(Node)\n\tvar r: RefCounted = Node\n\tvar n: Node = Node\n\tprint(r, n)\n",
    )]);
    let out = check(&p, "res://main.gd");
    assert!(!out.contains("line 7") && !out.contains("line 8"), "{out}");
    assert!(out.contains("line 9"), "{out}");
}

#[test]
fn enum_values_are_indices() {
    // Checked against Godot 4.7.2: no error.
    let p = project(&[(
        "res://main.gd",
        "extends Node\n\nenum E { A, B }\n\nfunc f() -> void:\n\tvar b: Array = [1, 2]\n\tb[E.A] = 3\n\tvar e: E = E.B\n\tprint(b[e], b[SIDE_TOP], b[TYPE_NIL])\n",
    )]);
    let out = check(&p, "res://main.gd");
    assert!(!out.contains("ERROR"), "{out}");
}

#[test]
fn getter_type_is_the_last_return() {
    // Checked against Godot 4.7.2: the last `return`, `if` or loop decides
    // the type of a getter without a return type.
    use gdanalyzer::engine::GodotVersion;
    let ok = "extends Node\n\nvar p: int:\n\tget = g\n\nfunc g():\n\tif true:\n\t\treturn \"x\"\n\treturn 1\n";
    let mut p = project(&[("res://ok.gd", ok)]);
    p.set_godot_version(GodotVersion::V4_7);
    assert!(!check(&p, "res://ok.gd").contains("ERROR"));
    let ok2 = "extends Node\n\nvar p: int:\n\tget = g\n\nfunc g():\n\treturn \"x\"\n\treturn 1\n";
    let mut p = project(&[("res://ok2.gd", ok2)]);
    p.set_godot_version(GodotVersion::V4_7);
    assert!(!check(&p, "res://ok2.gd").contains("ERROR"));
    let bad = "extends Node\n\nvar p: int:\n\tget = g\n\nfunc g():\n\tif true:\n\t\tpass\n\treturn \"x\"\n";
    let mut p = project(&[("res://bad.gd", bad)]);
    p.set_godot_version(GodotVersion::V4_7);
    let out = check(&p, "res://bad.gd");
    assert!(
        out.contains("Function with return type \"String\" cannot be used as getter for a property of type \"int\"."),
        "{out}"
    );
    // Godot 4.8 takes an untyped getter as Variant (`as_hard_type`).
    p.set_godot_version(GodotVersion::V4_8);
    assert!(!check(&p, "res://bad.gd").contains("ERROR"));
}

#[test]
fn cycle_through_a_member_of_another_script() {
    // Checked against Godot 4.7.2: resolving `S.x` reaches `m`, which is
    // being resolved; from a function's body, `m` is resolved already.
    let s = "const A = preload(\"res://a.gd\")\nstatic var x = A.m\n";
    let a = "const S = preload(\"res://s.gd\")\nstatic var m = S.x\n";
    let p = project(&[("res://s.gd", s), ("res://a.gd", a)]);
    let out = check(&p, "res://a.gd");
    assert!(
        out.contains("Could not resolve external class member \"x\"."),
        "{out}"
    );
    let a = "const S = preload(\"res://s.gd\")\nstatic var m = 1\n\nfunc f():\n\tprint(S.x)\n";
    let p = project(&[("res://s.gd", s), ("res://a.gd", a)]);
    let out = check(&p, "res://a.gd");
    assert!(!out.contains("ERROR"), "{out}");
}

#[test]
fn a_missing_preload_is_reported_in_a_project_on_disk() {
    // Checked against Godot 4.7.2, relative path included.
    let root = std::env::temp_dir().join(format!("gdanalyzer-preload-{}", std::process::id()));
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("project.godot"), "[application]\n").unwrap();
    std::fs::write(root.join("sub/here.gd"), "extends Node\n").unwrap();
    std::fs::write(
        root.join("sub/a.gd"),
        "extends Node\nconst A = preload(\"nope.gd\")\nconst B = preload(\"here.gd\")\n",
    )
    .unwrap();
    // The failed preload is a constant null object: a typed constant keeps
    // its type, an untyped one is a Variant, and neither is reported again.
    std::fs::write(
        root.join("b.gd"),
        "extends Node\n\
const S: Script = preload(\"res://gone.gd\")\n\
const U = preload(\"res://gone.gd\")\n\
func f() -> void:\n\
\tvar a := S.foo()\n\
\tvar b := S.new()\n\
\tvar c := U.foo()\n\
\tvar d = U.foo()\n\
\tprint(a, b, c, d)\n",
    )
    .unwrap();
    let p = gdanalyzer::project::Project::open(&root);
    let out = p.check_like_godot_tests("res://sub/a.gd").unwrap();
    let out_b = p.check_like_godot_tests("res://b.gd").unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        out_b,
        "GDTEST_ANALYZER_ERROR\n\
>> ERROR at line 2: Preload file \"res://gone.gd\" does not exist.\n\
>> ERROR at line 3: Preload file \"res://gone.gd\" does not exist.\n\
>> ERROR at line 5: Cannot infer the type of \"a\" variable because the value doesn't have a set type.\n\
>> ERROR at line 6: Cannot infer the type of \"b\" variable because the value doesn't have a set type.\n\
>> ERROR at line 7: Cannot infer the type of \"c\" variable because the value doesn't have a set type.\n"
    );
    assert!(
        out.contains(">> ERROR at line 2: Preload file \"res://sub/nope.gd\" does not exist."),
        "{out}"
    );
    assert_eq!(out.matches(">> ERROR").count(), 1, "{out}");
    // In memory, a file can't be known not to exist.
    let p = project(&[(
        "res://a.gd",
        "extends Node\nconst A = preload(\"res://icon.png\")\n",
    )]);
    assert!(!check(&p, "res://a.gd").contains("ERROR"));
}

#[test]
fn types_not_found_in_containers_signals_and_loops() {
    // Checked against Godot 4.7.2: `Array[Missing]` is an untyped Array,
    // a loop variable of a type not found a weak Variant, and a signal's
    // parameter types are resolved with the signal.
    let p = project(&[(
        "res://a.gd",
        "extends Node\n\
var m3: Array[Missing] = []\n\
var m5: Dictionary[String, Missing] = {}\n\
signal sig(x: Missing)\n\
func f() -> void:\n\
\tvar a := m3[0]\n\
\tvar b := m5[\"a\"]\n\
\tfor k: Missing in [1, 2]:\n\
\t\tvar c := k\n\
\t\tprint(c)\n\
\tprint(a, b)\n",
    )]);
    assert_eq!(
        check(&p, "res://a.gd"),
        "GDTEST_ANALYZER_ERROR\n\
>> ERROR at line 2: Could not find type \"Missing\" in the current scope.\n\
>> ERROR at line 3: Could not find type \"Missing\" in the current scope.\n\
>> ERROR at line 4: Could not find type \"Missing\" in the current scope.\n\
>> ERROR at line 6: Cannot infer the type of \"a\" variable because the value doesn't have a set type.\n\
>> ERROR at line 7: Cannot infer the type of \"b\" variable because the value doesn't have a set type.\n\
>> ERROR at line 8: Could not find type \"Missing\" in the current scope.\n\
>> ERROR at line 9: Cannot infer the type of \"c\" variable because the value doesn't have a set type.\n"
    );
}

#[test]
fn a_missing_preload_is_a_null_object() {
    // Checked against Godot 4.7.2: the value is an object, null, not `null`.
    // It converts to no builtin type, and only compares with `null` or is
    // tested when a constant is reduced: Godot doesn't fold it otherwise.
    let root = std::env::temp_dir().join(format!("gdanalyzer-null-object-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("project.godot"), "[application]\n").unwrap();
    std::fs::write(
        root.join("t.gd"),
        "extends Node\n\
const U = preload(\"res://gone.gd\")\n\
const K: int = U\n\
const P = U + 1\n\
const Q = U == null\n\
const M = U and true\n\
const I = U in [1]\n\
func f() -> void:\n\
\tvar d: int = U\n\
\tvar s: String = U\n\
\tvar o: Object = U\n\
\tvar q: bool = Q\n\
\tprint(d, s, o, q, P, M, I)\n\
const IN_STRING = U in \"abc\"\n\
const IN_PACKED = U in PackedStringArray([\"a\"])\n\
const IN_OBJECT = 1 in U\n\
const IN_ARRAY = U in [null]\n",
    )
    .unwrap();
    let p = gdanalyzer::project::Project::open(&root);
    let out = p.check_like_godot_tests("res://t.gd").unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        out,
        "GDTEST_ANALYZER_ERROR\n\
>> ERROR at line 2: Preload file \"res://gone.gd\" does not exist.\n\
>> ERROR at line 3: Failed to convert a value of type \"<unresolved type>\" to \"int\".\n\
>> ERROR at line 4: Assigned value for constant \"P\" isn't a constant expression.\n\
>> ERROR at line 9: Failed to convert a value of type \"<unresolved type>\" to \"int\".\n\
>> ERROR at line 10: Failed to convert a value of type \"<unresolved type>\" to \"String\".\n\
>> ERROR at line 14: Assigned value for constant \"IN_STRING\" isn't a constant expression.\n\
>> ERROR at line 15: Assigned value for constant \"IN_PACKED\" isn't a constant expression.\n\
>> ERROR at line 16: Assigned value for constant \"IN_OBJECT\" isn't a constant expression.\n"
    );
}

#[test]
fn script_autoloads_are_typed() {
    // Checked against Godot 4.7.2.
    let global = "extends Node\nvar score: int = 0\n\nfunc add(n: int) -> int:\n\treturn n\n";
    let mut p = project(&[
        ("res://global.gd", global),
        (
            "res://ok.gd",
            "extends Node\n\nfunc f() -> void:\n\tvar s: int = Global.score\n\tvar g: Global = Global\n\tprint(s, g, Scene.anything, Global.add(1))\n",
        ),
        (
            "res://bad.gd",
            "extends Node\n\nfunc f() -> void:\n\tprint(Global.add(\"x\"))\n",
        ),
        (
            "res://ext.gd",
            "extends Global\n\nfunc f() -> void:\n\tscore = 2\n",
        ),
        ("res://ext_scene.gd", "extends Scene\n"),
    ]);
    p.add_autoload("Global", "res://global.gd");
    p.add_autoload("Scene", "res://scene.tscn");
    assert!(
        !check(&p, "res://ok.gd").contains("ERROR"),
        "{}",
        check(&p, "res://ok.gd")
    );
    assert!(
        check(&p, "res://bad.gd").contains("Cannot pass a value of type \"String\" as \"int\".")
    );
    assert!(
        !check(&p, "res://ext.gd").contains("ERROR"),
        "{}",
        check(&p, "res://ext.gd")
    );
    assert!(check(&p, "res://ext_scene.gd").contains("Singleton Scene is not a GDScript."));
}

#[test]
fn preloaded_resources_are_typed_from_their_files() {
    // Checked against Godot 4.7.2.
    let root = std::env::temp_dir().join(format!("gdanalyzer-resources-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let files = [
        (
            "project.godot",
            "[application]\n\n[autoload]\nHidden=\"res://item.gd\"\n",
        ),
        (
            "scene.tscn",
            "[gd_scene format=3]\n\n[node name=\"Root\" type=\"Node\"]\n",
        ),
        (
            "curve.tres",
            "[gd_resource type=\"Curve\" format=3]\n\n[resource]\n",
        ),
        (
            "item.gd",
            "class_name Item\nextends Resource\n@export var power: int = 1\n",
        ),
        (
            "sword.tres",
            "[gd_resource type=\"Resource\" script_class=\"Item\" load_steps=2 format=3]\n\n[ext_resource type=\"Script\" path=\"res://item.gd\" id=\"1\"]\n\n[resource]\nscript = ExtResource(\"1\")\npower = 3\n",
        ),
        ("icon.png", ""),
        (
            "icon.png.import",
            "[remap]\n\nimporter=\"texture\"\ntype=\"CompressedTexture2D\"\n",
        ),
        (
            "ok.gd",
            "extends Node\nconst SCENE = preload(\"res://scene.tscn\")\n\nfunc f() -> void:\n\tvar n: Node = SCENE.instantiate()\n\tvar c: Curve = preload(\"res://curve.tres\")\n\tvar i: Item = preload(\"res://sword.tres\")\n\tvar t: Texture2D = preload(\"res://icon.png\")\n\tprint(n, c, i, t)\n",
        ),
        (
            "bad.gd",
            "extends Node\n\nfunc f() -> void:\n\tvar s: PackedScene = preload(\"res://icon.png\")\n\tvar c: Curve2D = preload(\"res://curve.tres\")\n\tvar p: String = preload(\"res://sword.tres\").power\n\tprint(s, c, p, Hidden)\n",
        ),
    ];
    for (name, text) in files {
        std::fs::write(root.join(name), text).unwrap();
    }
    let p = Project::open(&root);
    let ok = check(&p, "res://ok.gd");
    let bad = check(&p, "res://bad.gd");
    std::fs::remove_dir_all(&root).unwrap();
    assert!(!ok.contains("ERROR"), "{ok}");
    for expected in [
        "line 4: Cannot assign a value of type CompressedTexture2D to variable \"s\" with specified type PackedScene.",
        "line 5: Cannot assign a value of type Curve to variable \"c\" with specified type Curve2D.",
        "line 6: Cannot assign a value of type int to variable \"p\" with specified type String.",
        // An autoload not enabled as a global is no name.
        "line 7: Identifier \"Hidden\" not declared in the current scope.",
    ] {
        assert!(bad.contains(expected), "{expected}\n{bad}");
    }
}

#[test]
fn a_typed_constant_whose_value_failed_is_null() {
    // Godot 4.7.2: the constant keeps its type but holds `null`, and is
    // folded as such wherever every operand is constant.
    let p = project(&[(
        "res://a.gd",
        "extends Node\n\
const W: int = Missing.W\n\
const C: float = Missing.C\n\
var x: float = W * C\n\
var y = W - 1\n\
var z = W * y\n\
func f() -> void:\n\
\tvar r := Rect2i(0, 0, W, W)\n\
\tvar v := Vector2(C, C)\n\
\tvar g := float(W)\n\
\tvar c := Color(Color.RED)\n\
\tprint(r, v, g, c)\n",
    )]);
    let out = check(&p, "res://a.gd");
    for expected in [
        ">> ERROR at line 4: Invalid operands to operator *, Nil and Nil.",
        ">> ERROR at line 5: Invalid operands to operator -, Nil and int.",
        r#">> ERROR at line 8: No constructor of "Rect2i" matches the signature "Rect2i(int, int, int, int)"."#,
        r#">> ERROR at line 9: No constructor of "Vector2" matches the signature "Vector2(float, float)"."#,
        r#">> ERROR at line 10: No constructor of "float" matches the signature "float(int)"."#,
    ] {
        assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
    }
    // `W * y` isn't constant, and `Color.RED` is a value the port doesn't hold.
    assert!(!out.contains("line 6:"), "{out}");
    assert!(!out.contains("line 11:"), "{out}");
}

#[test]
fn values_computed_from_undeclared_names_cannot_be_inferred() {
    // Godot 4.7.2: what comes from an undeclared name, or from a function
    // whose return type isn't found, has a weak type; `:=` fails, and the
    // variable is then a `Variant`, so `:=` from it fails too.
    let p = project(&[(
        "res://a.gd",
        "extends Node\n\
func get_s() -> MissingType:\n\
\treturn null\n\
func f(p: float) -> void:\n\
\tvar dist := sqrt(2.0) * Missing.X\n\
\tvar back := dist * cos(p)\n\
\tvar s := get_s()\n\
\tvar ok1 := Missing is int\n\
\tvar ok2 := [dist]\n\
\tvar ok3 := str(Missing)\n\
\tvar ok4 = Missing\n\
\tprint(back, s, ok1, ok2, ok3, ok4)\n",
    )]);
    let out = check(&p, "res://a.gd");
    for line in [5, 6, 7] {
        assert!(
            out.contains(&format!("line {line}: Cannot infer the type of")),
            "missing line {line} in:\n{out}"
        );
    }
    for line in [8, 9, 10, 11] {
        assert!(!out.contains(&format!("line {line}: Cannot")), "{out}");
        assert!(!out.contains(&format!("line {line}: Could not")), "{out}");
    }
}

#[test]
fn a_declared_type_that_is_not_found_is_a_weak_variant() {
    // Godot 4.7.2's `bad_type`: `:=` from such a variable, parameter or
    // function fails, but `Array[Missing]` stays an `Array`.
    let p = project(&[(
        "res://a.gd",
        "extends Node\n\
var m: Missing\n\
var arr: Array[Missing] = []\n\
func get_m() -> Missing:\n\
\treturn m\n\
func f(x: Missing) -> void:\n\
\tvar a := x\n\
\tvar b := m\n\
\tvar c := get_m()\n\
\tvar d := arr\n\
\tvar e: int = x\n\
\tprint(a, b, c, d, e)\n",
    )]);
    let out = check(&p, "res://a.gd");
    for line in [7, 8, 9] {
        assert!(
            out.contains(&format!("line {line}: Cannot infer the type of")),
            "missing line {line} in:\n{out}"
        );
    }
    assert!(!out.contains("line 10:"), "{out}");
    assert!(!out.contains("line 11:"), "{out}");
}

#[test]
fn a_member_of_another_script_that_fails_is_reported_once() {
    // Checked against Godot 4.7.2: the other script's parser is shared for
    // the whole analysis, so each of its members is resolved once, with
    // what it reaches on the way (`H` resolves `W`).
    let grid = "class_name Grid\n\
extends Node\n\
const W: int = Missing.W\n\
const H: int = W + 1\n\
const OK: int = 3\n\
func setup(a: Missing2) -> void:\n\
\tpass\n\
func fine(a: int) -> void:\n\
\tpass\n";
    let p = project(&[
        ("res://grid.gd", grid),
        (
            "res://gen.gd",
            "extends Node\n\
const _W: int = Grid.W\n\
const _W2: int = Grid.W\n\
const _H: int = Grid.H\n\
const _K := Grid.OK\n\
func f(g: Grid) -> void:\n\
\tg.setup(null)\n\
\tg.setup(null)\n\
\tg.fine(1)\n",
        ),
        (
            "res://gen3.gd",
            "extends Node\nconst _H: int = Grid.H\nconst _W: int = Grid.W\n",
        ),
    ]);
    let errors = |path| {
        check(&p, path)
            .lines()
            .filter(|l| l.contains("external class member"))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        errors("res://gen.gd"),
        [
            r#">> ERROR at line 2: Could not resolve external class member "W"."#,
            r#">> ERROR at line 4: Could not resolve external class member "H"."#,
            r#">> ERROR at line 7: Could not resolve external class member "setup"."#,
        ]
    );
    assert_eq!(
        errors("res://gen3.gd"),
        [r#">> ERROR at line 2: Could not resolve external class member "H"."#]
    );
}

#[test]
fn a_base_script_that_fails_is_reported_by_its_children() {
    // Checked against Godot 4.7.2: the base's interface, then its function
    // bodies, are resolved before the class's own; every interface comes
    // before any body.
    let p = project(&[
        (
            "res://grid.gd",
            "class_name Grid\nextends Node\nconst W: int = Missing.W\nfunc setup(a: Missing2) -> void:\n\tpass\n",
        ),
        (
            "res://b2.gd",
            "class_name B2\nextends Node\nfunc g() -> void:\n\tvar x: int = \"s\"\n",
        ),
        (
            "res://base3.gd",
            "extends Node\nconst W: int = Missing.W\nfunc g() -> void:\n\tvar x: int = \"s\"\n",
        ),
        (
            "res://child.gd",
            "# comment\n\nextends Grid\nfunc f() -> void:\n\tsetup(null)\n\tprint(W)\n",
        ),
        (
            "res://child2.gd",
            "@tool\nclass_name C2\nextends B2\nfunc f() -> void:\n\tg()\n",
        ),
        (
            "res://child3.gd",
            "extends \"res://base3.gd\"\nfunc f() -> void:\n\tprint(W)\n",
        ),
        (
            "res://child4.gd",
            "extends Node\nfunc f() -> void:\n\tvar x: int = Grid.W\nclass Inner extends Grid:\n\tpass\n",
        ),
    ]);
    let errors = |path| {
        check(&p, path)
            .lines()
            .filter(|l| l.contains("Could not resolve"))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        errors("res://child.gd"),
        [r#">> ERROR at line 3: Could not resolve class "Grid"."#]
    );
    assert_eq!(
        errors("res://child2.gd"),
        [r#">> ERROR at line 2: Could not resolve class "B2"."#]
    );
    assert_eq!(
        errors("res://child3.gd"),
        [
            r#">> ERROR at line 1: Could not resolve class "res://base3.gd"."#,
            r#">> ERROR at line 1: Could not resolve class "res://base3.gd"."#,
        ]
    );
    assert_eq!(
        errors("res://child4.gd"),
        [r#">> ERROR at line 4: Could not resolve class "Grid"."#]
    );
}

#[test]
fn missing_files_and_failed_constants_across_scripts() {
    // Checked against Godot 4.7.2.
    let dir = std::env::temp_dir().join(format!("gdanalyzer-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let files = [
        (
            "project.godot",
            "config_version=5\n\n[autoload]\n\nGone=\"*res://gone.gd\"\n",
        ),
        (
            "grid.gd",
            "class_name Grid\nextends Node\nconst W: int = Missing.W\n",
        ),
        // A constant of another script whose value failed is `null`.
        (
            "gen.gd",
            "extends Node\nconst _W: int = Grid.W\nfunc f() -> void:\n\tvar a := _W - 1\n\tvar b := float(_W)\n\tvar c := _W / 2.0\n\tvar d := 1.0 - c\n\tprint(a, b, d)\n",
        ),
        // An autoload without its script is a Node.
        (
            "uses_gone.gd",
            "extends Node\nfunc f() -> void:\n\tvar a := Gone.anything\n\tvar n: Node = Gone\n\tprint(a, n)\n",
        ),
        // A missing base path stops the analysis, inner classes included.
        (
            "orphan.gd",
            "@tool\nextends \"res://missing.gd\"\nclass Inner extends \"res://nope.gd\":\n\tpass\nfunc f() -> void:\n\tvar b: int = \"s\"\n",
        ),
        (
            "inner_orphan.gd",
            "extends Node\nclass Inner extends \"res://nope.gd\":\n\tpass\nfunc f() -> void:\n\tvar b: int = \"s\"\n",
        ),
    ];
    for (path, source) in files {
        std::fs::write(dir.join(path), source).unwrap();
    }
    let p = Project::open(&dir);
    assert_eq!(
        check(&p, "res://gen.gd"),
        "GDTEST_ANALYZER_ERROR\n\
>> ERROR at line 2: Could not resolve external class member \"W\".\n\
>> ERROR at line 4: Invalid operands to operator -, Nil and int.\n\
>> ERROR at line 4: Cannot infer the type of \"a\" variable because the value is \"null\".\n\
>> ERROR at line 5: No constructor of \"float\" matches the signature \"float(int)\".\n\
>> ERROR at line 6: Invalid operands to operator /, Nil and float.\n\
>> ERROR at line 6: Cannot infer the type of \"c\" variable because the value is \"null\".\n\
>> ERROR at line 7: Cannot infer the type of \"d\" variable because the value doesn't have a set type.\n"
    );
    let out = check(&p, "res://uses_gone.gd");
    assert!(
        out.contains("line 3: Cannot infer the type of \"a\""),
        "{out}"
    );
    assert!(!out.contains("line 4"), "{out}");
    assert_eq!(
        check(&p, "res://orphan.gd"),
        "GDTEST_ANALYZER_ERROR\n>> ERROR at line 2: Could not resolve super class path \"res://missing.gd\".\n"
    );
    assert_eq!(
        check(&p, "res://inner_orphan.gd"),
        "GDTEST_ANALYZER_ERROR\n>> ERROR at line 2: Could not resolve super class path \"res://nope.gd\".\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_engine_api_is_the_projects_godot_version() {
    use gdanalyzer::engine::GodotVersion;
    // An argument 4.7 added, and a class new in 4.7.
    let source = "extends Node\n\n\nfunc f() -> void:\n\tCPUParticles2D.new().request_particles_process(1.0, 2.0)\n\tprint(AreaLight3D)\n";
    let mut p = project(&[("res://a.gd", source)]);
    assert_eq!(p.godot_version(), GodotVersion::V4_8);
    assert!(
        check(&p, "res://a.gd").starts_with("GDTEST_OK"),
        "{}",
        check(&p, "res://a.gd")
    );
    p.set_godot_version(GodotVersion::V4_6);
    let report = check(&p, "res://a.gd");
    assert!(report.contains(">> ERROR at line 5: Too many arguments for \"request_particles_process()\" call. Expected at most 1 but received 2."), "{report}");
    assert!(
        report.contains(
            ">> ERROR at line 6: Identifier \"AreaLight3D\" not declared in the current scope."
        ),
        "{report}"
    );
}

#[test]
fn the_godot_version_comes_from_config_features() {
    use gdanalyzer::engine::GodotVersion;
    let of = GodotVersion::of_project_godot;
    assert_eq!(
        of("[application]\nconfig/features=PackedStringArray(\"4.6\", \"Forward Plus\")\n"),
        GodotVersion::V4_6
    );
    assert_eq!(
        of("config/features=PackedStringArray(\"4.5\", \"Mobile\")\n"),
        GodotVersion::V4_6
    );
    assert_eq!(
        of("config/features=PackedStringArray(\"4.7\")\n"),
        GodotVersion::V4_7
    );
    assert_eq!(
        of("config/features=PackedStringArray(\"4.8\")\n"),
        GodotVersion::V4_8
    );
    assert_eq!(
        of("config/features=PackedStringArray(\"5.0\")\n"),
        GodotVersion::V4_8
    );
    assert_eq!(of("[application]\n"), GodotVersion::V4_8);
}

#[test]
fn warnings_on_node_paths_dictionary_keys_constants_and_weak_locals() {
    let source = "extends Node2D

const SIZES: Dictionary = {&\"a\": 1}


func takes_int(_v: int) -> void:
\tpass


func f(result: Dictionary, key: StringName) -> void:
\ttakes_int($A.value)
\ttakes_int(result.code)
\ttakes_int(SIZES[key])
\tvar p = PackedVector2Array()
\tp.append(Vector2())
";
    let p = project(&[("res://a.gd", source)]);
    let report = check(&p, "res://a.gd");
    for line in [
        "~~ WARNING at line 11: (UNSAFE_PROPERTY_ACCESS) The property \"value\" is not present on the inferred type \"Node\" (but may be present on a subtype).",
        "~~ WARNING at line 11: (UNSAFE_CALL_ARGUMENT) The argument 1 of the function \"takes_int()\" requires the subtype \"int\" but the supertype \"Variant\" was provided.",
        "~~ WARNING at line 12: (UNSAFE_CALL_ARGUMENT)",
        "~~ WARNING at line 13: (UNSAFE_CALL_ARGUMENT)",
        "~~ WARNING at line 15: (RETURN_VALUE_DISCARDED) The function \"append()\" returns a value that will be discarded if not used.",
    ] {
        assert!(report.contains(line), "{line}\n{report}");
    }
}

#[test]
fn weak_locals_follow_godot_and_turn_variant_on_a_wrong_type() {
    // Checked against Godot 4.7.2 (the corpus's ik demo): a weak local's
    // methods are looked up on its type, and a value of another type makes
    // it a Variant (`downgrade_node_type_source`).
    let source = "extends Node

var vel := Vector3()


func f(target: Vector3, delta: float) -> void:
\tvar accel
\taccel = 2.0
\tvar hvel = vel
\thvel = hvel.lerp(target, accel * delta)
\tvar q = Vector3()
\tq = 5
\tq = q.lerp(target, accel * delta)
";
    let p = project(&[("res://a.gd", source)]);
    let report = check(&p, "res://a.gd");
    assert!(
        report.contains("~~ WARNING at line 10: (UNSAFE_CALL_ARGUMENT) The argument 2 of the function \"lerp()\" requires the subtype \"float\" but the supertype \"Variant\" was provided."),
        "{report}"
    );
    // `q = 5` made `q` a Variant: its call is a Variant's, unchecked.
    assert!(
        report.contains("~~ WARNING at line 13: (UNSAFE_METHOD_ACCESS) The method \"lerp()\" is not present on the inferred type \"Variant\""),
        "{report}"
    );
    assert!(
        !report.contains("line 13: (UNSAFE_CALL_ARGUMENT)"),
        "{report}"
    );
}

#[test]
fn godot_4_6_folds_operations_on_a_null_object() {
    // Godot 4.6.3 folds them as they come (`reduce_binary_op`); 4.7 doesn't
    // fold a shared value. Checked against both on tests/godot-cases/null-object.
    use gdanalyzer::engine::GodotVersion;
    let source = "extends Node\n\
const U = preload(\"res://gone.gd\")\n\
const Q = U == null\n\
const R = U != U\n\
const L = \"a\" in U\n\
const P = U + 1\n\
const D = U in [null]\n\
func f() -> void:\n\
\tvar q: bool = Q\n\
\tprint(q, R, L, P, D)\n\
\tvar b: bool = D\n\
\tprint(b, N)\n\
const N = U in Vector2(1, 2)\n";
    let root =
        std::env::temp_dir().join(format!("gdanalyzer-null-object-4-6-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("project.godot"), "[application]\n").unwrap();
    std::fs::write(root.join("a.gd"), source).unwrap();
    let mut p = Project::open(&root);
    p.set_godot_version(GodotVersion::V4_6);
    let out = check(&p, "res://a.gd");
    for expected in [
        ">> ERROR at line 5: Invalid base object for 'in' in operator in.",
        ">> ERROR at line 6: Invalid operands to operator +, Object and int.",
        ">> ERROR at line 7: Assigned value for constant \"D\" isn't a constant expression.",
        ">> ERROR at line 11: Cannot assign a value of type \"null\" as \"bool\".",
        ">> ERROR at line 13: Invalid operands to operator in, Object and Vector2.",
    ] {
        assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
    }
    for line in [3, 4, 9] {
        assert!(
            !out.contains(&format!("line {line}:")),
            "line {line}:\n{out}"
        );
    }

    p.set_godot_version(GodotVersion::V4_7);
    let out = check(&p, "res://a.gd");
    std::fs::remove_dir_all(&root).unwrap();
    assert!(
        out.contains(
            ">> ERROR at line 6: Assigned value for constant \"P\" isn't a constant expression."
        ),
        "{out}"
    );
}

#[test]
fn godot_4_6_puts_tokenizer_errors_at_the_token_before() {
    // The Tween demo before Godot 4.7: Godot 4.6.3 reports the unindent on
    // the line before (its parser's `previous` token), 4.7 on its own line.
    use gdanalyzer::engine::GodotVersion;
    let source = "extends Node\n\
func f() -> void:\n\
\tvar t := create_tween()\n\
\tt.tween_callback(func():\n\
\t\t\tprint(1)\n\
\t\t\tprint(2)\n\
\t\t)\n";
    let mut p = project(&[]);
    let line_of = |p: &gdanalyzer::project::Project| {
        let (script, _) = p.analyze_source(source, "res://a.gd");
        let e = &script.errors[0];
        assert_eq!(
            e.message,
            "Unindent doesn't match the previous indentation level."
        );
        e.start_line
    };
    p.set_godot_version(GodotVersion::V4_7);
    assert_eq!(line_of(&p), 7);
    p.set_godot_version(GodotVersion::V4_6);
    assert_eq!(line_of(&p), 6);
}

#[test]
fn godot_4_8_checks_declared_names_in_its_linter() {
    // Godot 4.7's parser checks every identifier `parse_identifier()` reads,
    // attribute names too, even in a script with errors; 4.8's linter only
    // checks declared names, once the script has no error.
    use gdanalyzer::engine::GodotVersion;
    let source = "extends Node\nvar pοrt := 1\nfunc f() -> void:\n\tprint(self.pοrt)\n";
    let broken = format!("{source}\tvar wrong: int = \"a\"\n");
    let mut p = project(&[]);
    let lines = |p: &gdanalyzer::project::Project, source: &str| {
        let (script, _) = p.analyze_source(source, "res://a.gd");
        let mut lines: Vec<i32> = script
            .warnings
            .iter()
            .filter(|w| w.code == "CONFUSABLE_IDENTIFIER")
            .map(|w| w.start_line)
            .collect();
        lines.dedup();
        lines
    };
    p.set_godot_version(GodotVersion::V4_7);
    assert_eq!(lines(&p, source), [2, 4]);
    assert_eq!(lines(&p, &broken), [2, 4]);
    p.set_godot_version(GodotVersion::V4_8);
    assert_eq!(lines(&p, source), [2]);
    assert_eq!(lines(&p, &broken), Vec::<i32>::new());
}

#[test]
fn closes_the_last_gaps_found_on_the_demos() {
    // Each case was checked against Godot 4.7.2.
    use gdanalyzer::engine::GodotVersion;
    let mut p = project(&[(
        "res://walker.gd",
        "class_name Walker\nextends Node2D\nfunc _ready() -> void:\n\tpass\n",
    )]);
    p.set_godot_version(GodotVersion::V4_7);
    let codes = |source: &str| {
        let (script, _) = p.analyze_source(source, "res://a.gd");
        let mut found: Vec<(i32, String)> = script
            .errors
            .iter()
            .map(|e| (e.start_line, e.message.clone()))
            .chain(
                script
                    .warnings
                    .iter()
                    .map(|w| (w.start_line, w.code.to_string())),
            )
            .collect();
        found.sort();
        found
    };
    // A weak member's method gives its type; a member given a value of
    // another type, or one the port can't type, becomes a Variant.
    let members = "extends Node\nvar kept = Vector2(1, 0)\nvar down = Vector2(1, 0)\n\
func a() -> void:\n\tdown = \"text\"\n\
func b() -> void:\n\tprint(rad_to_deg(kept.angle()))\n\tprint(rad_to_deg(down.angle()))\n";
    let found = codes(members);
    assert!(
        !found.contains(&(7, "UNSAFE_CALL_ARGUMENT".into())),
        "{found:?}"
    );
    assert!(
        found.contains(&(8, "UNSAFE_CALL_ARGUMENT".into())),
        "{found:?}"
    );
    // Math functions on constants are folded, so the constructor too.
    let found = codes("extends Node\nfunc f() -> void:\n\tprint(int(min(JOY_AXIS_MAX, 10)))\n");
    assert!(found.is_empty(), "{found:?}");
    // Godot calls them, which checks the argument count.
    let found = codes("extends Node\nfunc f() -> void:\n\tprint(max(0))\n");
    assert_eq!(
        found,
        [(
            3,
            "Too few arguments for \"max()\" call. Expected at least 2 but received 1.".into()
        )]
    );
    // An operation is never a type import.
    let found = codes("extends Node\nconst U = preload(\"res://missing.gd\")\nconst N = not U\n");
    assert!(
        found.contains(&(3, "INFERRED_DECLARATION".into())),
        "{found:?}"
    );
    let found = codes("extends Node\n@export_range(1) var id := 1\n");
    assert_eq!(
        found,
        [(
            2,
            "Annotation \"@export_range\" requires at least 2 arguments, but 1 were given.".into()
        )]
    );
    let found = codes("extends Walker\nfunc _ready() -> void:\n\tsuper._readyx()\n");
    assert_eq!(
        found,
        [(3, "Function \"_readyx()\" not found in base Walker.".into())]
    );
    let found = codes("extends Node\nfunc f() -> void:\n\tprint(Color.from_hsvx(0.1, 0.4, 1.0))\n");
    assert_eq!(
        found[0],
        (
            3,
            "Cannot find member \"from_hsvx\" in base \"Color\".".into()
        )
    );
}

#[test]
fn math_functions_check_their_constant_arguments() {
    // Checked against Godot 4.6.3 and 4.7.2.
    use gdanalyzer::engine::GodotVersion;
    for version in [GodotVersion::V4_6, GodotVersion::V4_7, GodotVersion::V4_8] {
        let mut p = project(&[]);
        p.set_godot_version(version);
        let source = "extends Node\nfunc f() -> void:\n\
\tprint(log(true))\n\tprint(log(\"a\"))\n\tprint(max(1, true))\n\
\tprint(clamp(1, \"a\", 2))\n\tprint(sqrt(null))\n\tprint(min(1, 2, Color()))\n\
\tprint(posmod(1, 2.5))\n";
        let (script, _) = p.analyze_source(source, "res://a.gd");
        let errors: Vec<(i32, &str)> = script
            .errors
            .iter()
            .map(|e| (e.start_line, e.message.as_str()))
            .collect();
        assert_eq!(
            errors,
            [
                (
                    4,
                    "Invalid argument for \"log()\" function: argument 1 should be \"float\" but is \"String\"."
                ),
                (
                    5,
                    "Invalid argument for \"max()\" function: argument 2 should be \"float\" but is \"bool\"."
                ),
                (
                    6,
                    "Invalid argument for \"clamp()\" function: argument 2 should be \"int\" but is \"String\"."
                ),
                (
                    7,
                    "Invalid argument for \"sqrt()\" function: argument 1 should be \"float\" but is \"null\"."
                ),
                (
                    8,
                    "Invalid argument for \"min()\" function: argument 3 should be \"float\" but is \"Color\"."
                ),
            ],
            "{version:?}"
        );
    }
}
