//! Scripts with syntax errors are lowered and analyzed: the errors come in
//! Godot's order, and the analysis adds no error a syntax error caused.

use gdanalyzer::analyzer::Analyzer;
use gdanalyzer::ast::Kind;
use gdanalyzer::lower;
use gdanalyzer::project::Project;
use gdanalyzer::script::ParsedScript;
use std::path::{Path, PathBuf};

/// The parser's errors, then the analyzer's, as `line: message`.
fn check(source: &str) -> (Vec<String>, Vec<String>) {
    setup();
    let mut p = lower::parse(source, "res://test.gd");
    let parser = p.errors.len();
    Analyzer::new(&mut p).analyze();
    split(&p, parser)
}

/// [`check`] for the script at `path` in `project`, as conformance
/// analyzes Godot's tests (preloads and script classes are followed).
fn check_in(project: &Project, source: &str, path: &str) -> (Vec<String>, Vec<String>) {
    let mut p = lower::parse(source, path);
    let parser = p.errors.len();
    Analyzer::with_project(&mut p, project).analyze();
    split(&p, parser)
}

fn split(p: &ParsedScript, parser: usize) -> (Vec<String>, Vec<String>) {
    let lines: Vec<String> = p
        .errors
        .iter()
        .map(|e| format!("{}: {}", e.start_line, e.message))
        .collect();
    (lines[..parser].to_vec(), lines[parser..].to_vec())
}

#[test]
fn scope_error_before_syntax_error_comes_first() {
    let (parser, analyzer) = check("func f():\n\tvar a = 1\n\tvar a = 2\n\tvar b = )\n");
    assert_eq!(
        parser,
        [
            "3: There is already a variable named \"a\" declared in this scope.",
            "4: Closing \")\" doesn't have an opening counterpart.",
            "4: Expected expression for variable initial value after \"=\".",
        ]
    );
    assert!(analyzer.is_empty(), "{analyzer:?}");
}

#[test]
fn syntax_error_before_scope_error_comes_first() {
    let (parser, _) = check("func f():\n\tvar b = )\n\tvar a = 1\n\tvar a = 2\n");
    assert!(parser.len() >= 2, "{parser:?}");
    assert!(parser[0].starts_with("2: "), "{parser:?}");
    assert!(
        parser
            .last()
            .unwrap()
            .starts_with("4: There is already a variable named \"a\"")
    );
}

#[test]
fn erroneous_expressions_are_unknown() {
    let source = "func f():\n\tvar x := (1 +\n\tprint(x.y)\n\tx.z()\n";
    let p = lower::parse(source, "res://test.gd");
    assert!(
        p.tree
            .nodes
            .iter()
            .any(|n| matches!(n.kind, Kind::Error { .. }))
    );
    let (parser, analyzer) = check(source);
    assert!(!parser.is_empty());
    assert!(analyzer.is_empty(), "{analyzer:?}");
}

#[test]
fn intact_code_is_still_checked() {
    let (parser, analyzer) = check("func f():\n\tprint(nope)\n\nfunc g():\n\tvar = 1\n");
    assert!(!parser.is_empty());
    assert_eq!(
        analyzer,
        ["2: Identifier \"nope\" not declared in the current scope."]
    );
}

const GARBAGE: &[&str] = &[
    "var = 1",
    "1 +",
    "if :",
    "__gd_x = )",
    "__gd_f(",
    "[1, ",
    "func",
    "var __gd_v: = ",
    "match :",
    "@",
    "$",
    "return )",
    "for in :",
    "while",
    "__gd_a.b(1,,2)",
    "{1: }",
    "var __gd_w := (",
    "func __gd_g(a, :",
    "class",
    "enum {",
    "else:",
    "elif x",
    "super(",
    "x as",
    "x is",
    "await",
    "func(:",
    "preload(",
    "\"unterminated",
    "var __gd_s = func(x): return",
    ")",
    "]",
    "}",
    "\tpass",
    "  pass",
    "extends",
    "signal",
    "const = 2",
    "@export var",
    "static",
    "var __gd_c: Array[ = []",
];

fn godot_tests() -> PathBuf {
    match std::env::var_os("GDANALYZER_GODOT_TESTS") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../gdsyntax/tests/godot/4.7"),
    }
}

/// The `class_name`s of Godot's tests as the project's global classes:
/// once, as the analyzer takes them once, before any test analyzes.
fn setup() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut files = vec![];
        walk(&godot_tests(), &mut files);
        let mut globals = std::collections::HashSet::new();
        for f in &files {
            let source = std::fs::read_to_string(f).unwrap_or_default();
            for line in source.lines() {
                if let Some(rest) = line.strip_prefix("class_name ") {
                    let name = rest.split_whitespace().next().unwrap_or("");
                    globals.insert(name.to_string());
                }
            }
        }
        gdanalyzer::analyzer::set_global_classes(globals);
    });
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "gd") {
            out.push(p);
        }
    }
}

/// Garbage lines put into the scripts Godot accepts: no panic, and no
/// error from the analyzer (only syntax errors and the parser's own).
#[test]
fn injected_syntax_errors_add_no_analyzer_error() {
    let root = godot_tests();
    let mut files = vec![];
    walk(&root, &mut files);
    if files.is_empty() {
        eprintln!("skipped: no Godot test scripts at {}", root.display());
        return;
    }
    files.sort();
    let project = Project::open(&root);
    let mut seed: u64 = 12345;
    let mut random = move |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n
    };
    let (mut runs, mut failures) = (0, vec![]);
    for f in &files {
        let Ok(out) = std::fs::read_to_string(f.with_extension("out")) else {
            continue;
        };
        if !(out.starts_with("GDTEST_OK") || out.starts_with("GDTEST_RUNTIME_ERROR")) {
            continue;
        }
        let source = std::fs::read_to_string(f).unwrap();
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy();
        let path = format!("res://{}", rel.replace('\\', "/"));
        let lines: Vec<&str> = source.split('\n').collect();
        for _ in 0..20 {
            let at = random(lines.len());
            let garbage = GARBAGE[random(GARBAGE.len())];
            let indent: String = lines[at]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            let inserted = format!("{indent}{garbage}");
            let mut edited = lines.clone();
            edited.insert(at, &inserted);
            let edited = edited.join("\n");
            runs += 1;
            let where_ = format!("{} line {} {garbage:?}", f.display(), at + 1);
            // Without a syntax error, the garbage is code the analyzer
            // rightly rejects (`x as` with no `x`).
            let syntax_error = gdsyntax::parse(edited.as_str()).has_errors();
            let run = std::panic::AssertUnwindSafe(|| check_in(&project, &edited, &path));
            match std::panic::catch_unwind(run) {
                Err(_) => failures.push(format!("PANIC {where_}")),
                Ok((_, analyzer)) if syntax_error && !analyzer.is_empty() => {
                    failures.push(format!("{where_}: {analyzer:?}"))
                }
                _ => {}
            }
        }
    }
    assert!(runs > 1000, "{runs} runs");
    assert!(failures.is_empty(), "{failures:#?}");
}
