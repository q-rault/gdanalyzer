//! Showing inferred types, and adding one on request (`gdanalyzer::inferred`).

use gdanalyzer::inferred::{self, AddTypeError, DeclarationKind};
use gdanalyzer::project::Project;

const PLAYER: &str =
    "class_name Player\nextends Node\nenum State { IDLE, RUN }\n\nclass Inner:\n\tvar v = 1\n";

const SCRIPT: &str = "\
extends Node
enum Mode { A, B }
const SPEED = 4.0
var player = Player.new()
var state = Player.State.RUN
var mode := Mode.A
var nodes = get_children()
var pm = PROCESS_MODE_ALWAYS
var inner = Player.Inner.new()
var nothing = null

func f(a = 1, b := \"x\") -> void:
\tfor n in nodes:
\t\tprint(n)
\tvar label = Label.new()
\tprint(a, b, label)
";

fn project(script: &str) -> Project {
    let mut p = Project::new();
    p.add_script("res://player.gd", PLAYER);
    p.add_script("res://a.gd", script);
    p
}

#[test]
fn inferred_types_are_listed_with_how_to_write_them() {
    let p = project(SCRIPT);
    let found = inferred::project_declarations(&p, "res://a.gd").unwrap();
    let shown: Vec<(i32, &str, DeclarationKind, bool, Option<&str>)> = found
        .iter()
        .map(|d| {
            (
                d.line,
                d.name.as_str(),
                d.kind,
                d.colon_equal,
                d.annotation.as_deref(),
            )
        })
        .collect();
    use DeclarationKind::*;
    assert_eq!(
        shown,
        [
            (3, "SPEED", Constant, false, Some("float")),
            (4, "player", Variable, false, Some("Player")),
            (5, "state", Variable, false, Some("Player.State")),
            (6, "mode", Variable, true, Some("Mode")),
            (7, "nodes", Variable, false, Some("Array[Node]")),
            (8, "pm", Variable, false, Some("Node.ProcessMode")),
            // An inner class has no name to write; `null` infers nothing.
            (9, "inner", Variable, false, None),
            (12, "a", Parameter, false, Some("int")),
            (12, "b", Parameter, true, Some("String")),
            (13, "n", LoopVariable, false, Some("Node")),
            (15, "label", Variable, false, Some("Label")),
        ]
    );
}

#[test]
fn a_type_is_added_on_request() {
    let p = project(SCRIPT);
    let line = |source: String, n: usize| source.lines().nth(n - 1).unwrap().to_string();
    let add = |l, name| inferred::add_type(&p, "res://a.gd", l, name).unwrap();
    assert_eq!(line(add(3, None), 3), "const SPEED: float = 4.0");
    assert_eq!(line(add(6, None), 6), "var mode: Mode = Mode.A");
    assert_eq!(
        line(add(7, None), 7),
        "var nodes: Array[Node] = get_children()"
    );
    assert_eq!(
        line(add(12, Some("b")), 12),
        "func f(a = 1, b: String = \"x\") -> void:"
    );
    assert_eq!(line(add(13, None), 13), "\tfor n: Node in nodes:");
}

#[test]
fn a_type_is_refused_when_it_cant_be_written_or_would_break_the_script() {
    let p = project(SCRIPT);
    assert!(matches!(
        inferred::add_type(&p, "res://a.gd", 9, None),
        Err(AddTypeError::NotWritable(_))
    ));
    assert_eq!(
        inferred::add_type(&p, "res://a.gd", 12, None),
        Err(AddTypeError::Ambiguous(vec!["a".into(), "b".into()]))
    );
    assert_eq!(
        inferred::add_type(&p, "res://a.gd", 2, None),
        Err(AddTypeError::NoDeclaration)
    );
    // `name` gets a number later: typed `String`, that would be an error.
    let p = project("extends Node\nvar name_ = \"a\"\n\nfunc f() -> void:\n\tname_ = 3\n");
    assert_eq!(
        inferred::add_type(&p, "res://a.gd", 2, None),
        Err(AddTypeError::WouldBreak {
            line: 5,
            message: "Cannot assign a value of type \"int\" as \"String\".".into()
        })
    );
    let p = project("extends Node\nvar x = 1\nvar y: int = \"a\"\n");
    assert!(matches!(
        inferred::add_type(&p, "res://a.gd", 2, None),
        Err(AddTypeError::ScriptHasErrors(_))
    ));
}
