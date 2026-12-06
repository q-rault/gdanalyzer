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
