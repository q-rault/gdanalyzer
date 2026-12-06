//! GDScript's parser and analyzer, ported from Godot to Rust and checked
//! against Godot's own test suite.

pub mod analyzer;
pub mod ast;
pub mod dump;
pub mod engine;
pub mod lower;
pub mod parser;
pub mod tokenizer;
pub mod types;
pub mod variant;
pub mod warning;

/// What Godot's GDScript test runner prints for a script, without what the
/// script prints when it runs: the status line, then errors or warnings.
pub fn check_like_godot_tests(source: &str, path: &str) -> String {
    let mut parser = parser::Parser::new(source, path);
    let ok = parser.parse();
    check_parsed(parser, ok)
}

/// `check_like_godot_tests`, with the tree lowered from gdsyntax's instead
/// of parsed by gdanalyzer's own parser.
pub fn check_like_godot_tests_lowered(source: &str, path: &str) -> String {
    let parser = lower::parse(source, path);
    check_parsed(parser, true)
}

fn check_parsed(mut parser: parser::Parser, ok: bool) -> String {
    parser.apply_pending_warnings();
    if !ok || !parser.errors.is_empty() {
        return format!("GDTEST_PARSER_ERROR\n{}\n", parser.errors[0].message);
    }
    let mut analyzer = analyzer::Analyzer::new(&mut parser);
    analyzer.analyze();
    parser.apply_pending_warnings();
    if !parser.errors.is_empty() {
        let mut errors = parser.errors.clone();
        errors.sort_by_key(|e| e.start_line);
        let mut out = String::from("GDTEST_ANALYZER_ERROR\n");
        for e in errors {
            out += &format!(">> ERROR at line {}: {}\n", e.start_line, e.message);
        }
        return out;
    }
    let mut out = String::from("GDTEST_OK\n");
    for w in &parser.warnings {
        out += &format!("~~ WARNING at line {}: ({}) {}\n", w.start_line, w.code, warning::message(w.code, &w.symbols));
    }
    out
}
