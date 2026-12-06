//! Node spans: each node of the lowered tree points at the bytes of the
//! source it was lowered from, separately from Godot's line and column
//! extents.

use gdanalyzer::ast::{Kind, Node, TextRange};
use gdanalyzer::lower;
use std::path::{Path, PathBuf};

/// The text of each node of a given kind, in allocation order (an operation
/// after its left operand).
fn texts<'a>(source: &'a str, nodes: &[Node], pred: impl Fn(&Kind) -> bool) -> Vec<&'a str> {
    nodes
        .iter()
        .filter(|n| pred(&n.kind))
        .map(|n| &source[n.span])
        .collect()
}

const SCRIPT: &str = "\
@tool
extends Node
class_name Player # the player

## Speed.
@export var speed: float = 1.5 * 2 # px/s
const NAMES: Array[String] = [\"a\", \"b\"]
signal hit(damage: int, from)
enum State { IDLE, RUN = 3 }

var health := 10:
\tset(value):
\t\thealth = clampi(value, 0, 100)
\tget:
\t\treturn health

func move(delta: float) -> void:
\t# Move.
\tvar step = (speed + 1) * delta
\tif step > 1 and not step in [2, 3]:
\t\tposition.x += step
\telif step is not int:
\t\tpass
\telse:
\t\treturn
\tmatch step:
\t\t1, 2:
\t\t\tpass
\t\tvar other when other > 2:
\t\t\tprint(other)
\t\t{\"k\": [_, ..]}:
\t\t\tpass
\tvar f = func(x): return x
\tfor i: int in range(3):
\t\twhile i < 2:
\t\t\tbreak

func bodyless()
";

#[test]
fn spans_cover_what_the_node_was_lowered_from() {
    let syntax = gdsyntax::parse(SCRIPT);
    let script = lower::lower(&syntax, "res://player.gd");
    assert!(script.errors.is_empty(), "{:?}", script.errors);
    let nodes = &script.tree.nodes;
    let s = SCRIPT;

    // The script's class spans the code, without the final newline.
    let head = &script.tree[script.head()];
    assert_eq!(
        head.span,
        TextRange::new(0.into(), (s.len() as u32 - 1).into())
    );

    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::Variable { .. })),
        [
            "@export var speed: float = 1.5 * 2",
            "var health := 10:\n\tset(value):\n\t\thealth = clampi(value, 0, 100)\n\tget:\n\t\treturn health",
            "var step = (speed + 1) * delta",
            "var f = func(x): return x",
        ]
    );
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::Constant(_))),
        ["const NAMES: Array[String] = [\"a\", \"b\"]"]
    );
    // Types span the type only; Godot's extents start at the token before.
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::Type { .. })),
        [
            "float",
            "Array[String]",
            "String",
            "int",
            "float",
            "void",
            "int",
            "int"
        ]
    );
    let float_type = nodes
        .iter()
        .find(|n| matches!(n.kind, Kind::Type { .. }))
        .unwrap();
    assert_eq!((float_type.start_line, float_type.start_column), (6, 18));
    assert_eq!(
        texts(s, nodes, |k| matches!(
            k,
            Kind::Signal { .. } | Kind::Enum { .. }
        )),
        [
            "signal hit(damage: int, from)",
            "enum State { IDLE, RUN = 3 }"
        ]
    );
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::Parameter(_))),
        ["damage: int", "from", "value", "delta: float", "x"]
    );
    // Binary operations start at their left operand, in both; a
    // parenthesized operand keeps its parentheses in the operation's span.
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::BinaryOp { .. })),
        [
            "1.5 * 2",
            "speed + 1",
            "(speed + 1) * delta",
            "step > 1",
            "step > 1 and not step in [2, 3]",
            "step in [2, 3]",
            "other > 2",
            "i < 2",
        ]
    );
    // `not in` and `is not` add a negation spanning the whole test.
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::UnaryOp { .. })),
        ["not step in [2, 3]", "step is not int"]
    );
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::Call { .. })),
        ["clampi(value, 0, 100)", "print(other)", "range(3)"]
    );
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::Assignment { .. })),
        ["health = clampi(value, 0, 100)", "position.x += step"]
    );
    // The `if` and the `elif` nested in its `else` block.
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::If { .. })),
        [
            "if step > 1 and not step in [2, 3]:\n\t\tposition.x += step\n\telif step is not int:\n\t\tpass\n\telse:\n\t\treturn",
            "elif step is not int:\n\t\tpass\n\telse:\n\t\treturn",
        ]
    );
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::MatchBranch { .. })),
        [
            "1, 2:\n\t\t\tpass",
            "var other when other > 2:\n\t\t\tprint(other)",
            "{\"k\": [_, ..]}:\n\t\t\tpass",
        ]
    );
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::Pattern { .. })),
        [
            "1",
            "2",
            "var other",
            "{\"k\": [_, ..]}",
            "[_, ..]",
            "_",
            ".."
        ]
    );
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::Lambda { .. })),
        ["func(x): return x"]
    );
    assert_eq!(
        texts(s, nodes, |k| matches!(k, Kind::Annotation { .. })),
        ["@tool", "@export"]
    );
    // Identifiers span their token; the inline setter and getter, which
    // Godot names `@health_setter` and `@health_getter`, their accessor.
    let accessors: Vec<_> = nodes
        .iter()
        .filter_map(|n| match &n.kind {
            Kind::Identifier { name, .. } if name.starts_with('@') => {
                Some((name.as_str(), &s[n.span]))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        accessors,
        [("@health_setter", "set"), ("@health_getter", "get")]
    );
    for n in nodes {
        if let Kind::Identifier { name, .. } = &n.kind
            && !name.starts_with('@')
        {
            assert_eq!(&s[n.span], name);
        }
    }
    // A function without a body has an empty one, where it would start.
    let bodyless = nodes
        .iter()
        .rev()
        .find_map(|n| match &n.kind {
            Kind::Function(f) => f.body,
            _ => None,
        })
        .unwrap();
    let end = s.find("func bodyless()").unwrap() + "func bodyless()".len();
    assert_eq!(
        script.tree[bodyless].span,
        TextRange::empty((end as u32).into())
    );

    // Every span finds its syntax node or token back.
    for n in nodes {
        if n.span.is_empty() {
            continue;
        }
        let element = syntax.root().covering_element(n.span);
        assert!(element.text_range().contains_range(n.span));
    }
}

#[test]
fn spans_end_before_semicolons() {
    let source = "func f():\n\tvar a = 1; return a;\n";
    let syntax = gdsyntax::parse(source);
    let script = lower::lower(&syntax, "res://a.gd");
    let nodes = &script.tree.nodes;
    assert_eq!(
        texts(source, nodes, |k| matches!(
            k,
            Kind::Variable { .. } | Kind::Return { .. } | Kind::Suite(_)
        )),
        ["var a = 1; return a", "var a = 1", "return a"]
    );
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else if path.extension().is_some_and(|e| e == "gd") {
            out.push(path);
        }
    }
}

/// On Godot's test scripts: spans are within the source, start and end on
/// token boundaries without whitespace around them, and contain the spans
/// of the nodes inside them.
#[test]
fn spans_on_godot_tests() {
    let root = match std::env::var_os("GDANALYZER_GODOT_TESTS") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../gdsyntax/tests/godot/4.7"),
    };
    let mut files = vec![];
    walk(&root, &mut files);
    if files.is_empty() {
        eprintln!("skipped: no Godot test scripts at {}", root.display());
        return;
    }
    let mut checked = 0;
    for f in files {
        let source = std::fs::read_to_string(&f).unwrap();
        let syntax = gdsyntax::parse(source.as_str());
        let script = lower::lower(&syntax, "res://test.gd");
        for n in &script.tree.nodes {
            let r = n.span;
            assert!(usize::from(r.end()) <= source.len(), "{}", f.display());
            if r.is_empty() {
                continue;
            }
            checked += 1;
            // With syntax errors, a span may end in text the tokenizer gave
            // up on (an unterminated string, whitespace included).
            if syntax.errors().is_empty() {
                let text = &source[r];
                assert_eq!(text.trim(), text, "{}: {:?}", f.display(), n.kind);
                let first = syntax.root().token_at_offset(r.start()).right_biased();
                assert_eq!(first.map(|t| t.text_range().start()), Some(r.start()));
                let last = syntax.root().token_at_offset(r.end()).left_biased();
                assert_eq!(last.map(|t| t.text_range().end()), Some(r.end()));
            }
            let inside: Vec<_> = match &n.kind {
                Kind::BinaryOp { left, right, .. } => vec![*left, *right],
                Kind::Assignment {
                    assignee,
                    assigned_value,
                    ..
                } => vec![*assignee, *assigned_value],
                Kind::Call {
                    callee, arguments, ..
                } => arguments
                    .iter()
                    .copied()
                    .map(Some)
                    .chain([*callee])
                    .collect(),
                Kind::Subscript { base, index, .. } => vec![*base, *index],
                Kind::Array { elements } => elements.iter().copied().map(Some).collect(),
                Kind::If {
                    condition,
                    true_block,
                    false_block,
                } => vec![*condition, *true_block, *false_block],
                _ => vec![],
            };
            for child in inside.into_iter().flatten() {
                let c = script.tree[child].span;
                assert!(r.contains_range(c), "{}: {:?}", f.display(), n.kind);
            }
        }
    }
    assert!(checked > 10_000, "{checked}");
}
