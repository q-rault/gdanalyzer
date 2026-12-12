//! GDScript's type analyzer, translated from Godot's (`modules/gdscript`,
//! Godot 4.7.2) and checked against Godot's own test suite.
//!
//! A script is parsed by [gdsyntax](https://crates.io/crates/gdsyntax), then
//! lowered ([`lower`]) into the tree Godot's analyzer works on. The
//! [`analyzer`] then gives every expression a type and a constant value when
//! it has one, and reports Godot's errors and warnings, with Godot's
//! messages. The engine's classes, methods and constants come from Godot's
//! extension API ([`engine`]).
//!
//! What the analyzer does not cover yet gets an *unknown* type and is not
//! checked: gdanalyzer reports less than Godot, never an error Godot does
//! not report.
//!
//! The quickest way in is [`check_like_godot_tests`], which prints what
//! Godot's test runner prints for a script:
//!
//! ```
//! let source = "extends Node\n\nfunc _ready() -> void:\n\tvar speed: int = \"fast\"\n";
//! let report = gdanalyzer::check_like_godot_tests(source, "res://player.gd");
//! assert!(report.starts_with("GDTEST_ANALYZER_ERROR"));
//! assert!(report.contains("line 4: Cannot assign a value of type \"String\" as \"int\"."));
//! ```
//!
//! The same steps by hand, to reach the tree and its types:
//!
//! ```
//! use gdanalyzer::{analyzer::Analyzer, lower, warning};
//!
//! let source = "extends Node\n\nfunc _ready() -> void:\n\tvar half: int = 5 / 2\n\tprint(half)\n";
//! let mut script = lower::parse(source, "res://player.gd");
//! assert!(script.errors.is_empty(), "syntax or scope errors");
//! Analyzer::new(&mut script).analyze();
//! script.apply_pending_warnings();
//! for w in &script.warnings {
//!     println!("line {}: {}", w.start_line, warning::message(w.code, &w.symbols));
//! }
//! assert_eq!(script.warnings[0].code, "INTEGER_DIVISION");
//! ```

// The README's examples run as doctests.
#[doc = include_str!("../README.md")]
#[cfg(doctest)]
pub struct ReadmeDoctests;

pub mod analyzer;
pub mod ast;
pub mod conformance;
mod confusable;
pub mod coverage;
pub mod engine;
pub mod inferred;
pub mod lower;
pub mod project;
pub mod rename;
pub mod rules;
pub mod script;
pub mod types;
pub mod uses;
pub mod variant;
pub mod warning;

/// What Godot's GDScript test runner prints for a script, without what the
/// script prints when it runs: the status line, then errors or warnings.
///
/// The script is analyzed alone: other scripts' `class_name`s are names
/// without types (see [`analyzer::set_global_classes`]). To analyze it within
/// its project, use [`project::Project::check_like_godot_tests`].
pub fn check_like_godot_tests(source: &str, path: &str) -> String {
    let mut parser = lower::parse(source, path);
    parser.follow_godot(engine::GodotVersion::LATEST);
    parser.apply_pending_warnings();
    let parsed = parser.errors.is_empty();
    if parsed {
        analyzer::Analyzer::new(&mut parser).analyze();
        parser.apply_pending_warnings();
    }
    let enabled = enabled_by(source, engine::GodotVersion::LATEST);
    report_enabling(&parser, parsed, &enabled)
}

/// [`report_like_godot_tests`] for a script of a project made with
/// `version`, whose `source` may turn warnings on.
pub(crate) fn report_like_godot_tests_of(
    parser: &script::ParsedScript,
    parsed: bool,
    source: &str,
    version: engine::GodotVersion,
) -> String {
    report_enabling(parser, parsed, &enabled_by(source, version))
}

/// The report of [`check_like_godot_tests`] for a script already analyzed;
/// `parsed` tells whether it parsed without errors (and was analyzed).
pub fn report_like_godot_tests(parser: &script::ParsedScript, parsed: bool) -> String {
    report_enabling(parser, parsed, &[])
}

/// The warnings off by default that a test script turns on: Godot 4.8's
/// runner reports `UNTYPED_DECLARATION` and `INFERRED_DECLARATION` in a
/// script with a `# enable <CODE>` line.
fn enabled_by(source: &str, version: engine::GodotVersion) -> Vec<&'static str> {
    if !version.rules().tests_enable_warnings_by_comment {
        return vec![];
    }
    ["UNTYPED_DECLARATION", "INFERRED_DECLARATION"]
        .into_iter()
        .filter(|code| source.contains(&format!("# enable {code}")))
        .collect()
}

fn report_enabling(parser: &script::ParsedScript, parsed: bool, enabled: &[&str]) -> String {
    if !parsed {
        return format!("GDTEST_PARSER_ERROR\n{}\n", parser.errors[0].message);
    }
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
    // Godot's test runner sets every warning to "warn", but these two.
    let ignored = ["UNTYPED_DECLARATION", "INFERRED_DECLARATION"];
    for w in parser
        .warnings
        .iter()
        .filter(|w| !ignored.contains(&w.code) || enabled.contains(&w.code))
    {
        out += &format!(
            "~~ WARNING at line {}: ({}) {}\n",
            w.start_line,
            w.code,
            warning::message(w.code, &w.symbols)
        );
    }
    out
}
