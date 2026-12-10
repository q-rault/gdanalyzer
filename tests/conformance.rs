//! Godot's own tests, as a regression floor: no script Godot accepts may be
//! rejected, and the exact matches may not go down.
//!
//! The test scripts are the ones gdsyntax vendors in `tests/godot/<series>`,
//! each checked as a project of that Godot version.
//! `GDANALYZER_GODOT_TESTS` points at the latest series' folder; without it,
//! a gdsyntax checkout next to this repository is used. CI sets it, and
//! there the test fails if the folder is missing; elsewhere it is skipped.

use gdanalyzer::conformance;
use std::path::PathBuf;

fn tests_root() -> Option<PathBuf> {
    let root = match std::env::var_os("GDANALYZER_GODOT_TESTS") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../gdsyntax/tests/godot/4.8"),
    };
    if root.is_dir() {
        return Some(root);
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "Godot's test scripts are missing: {}",
        root.display()
    );
    eprintln!(
        "skipped: no Godot test scripts at {}; set GDANALYZER_GODOT_TESTS to gdsyntax's tests/godot/4.8",
        root.display()
    );
    None
}

/// The suite of a series, next to the latest one.
fn series_root(series: &str) -> Option<PathBuf> {
    let latest = tests_root()?;
    let root = latest.parent()?.join(series);
    root.is_dir().then_some(root)
}

fn check(root: &std::path::Path, floor: usize) {
    let cases = conformance::run(root, "");
    let false_errors: Vec<_> = cases
        .iter()
        .filter(|c| c.false_error())
        .map(|c| c.path.display().to_string())
        .collect();
    assert!(
        false_errors.is_empty(),
        "scripts Godot accepts were rejected: {false_errors:?}"
    );
    let panics: Vec<_> = cases
        .iter()
        .filter(|c| c.actual == "PANIC\n")
        .map(|c| c.path.display().to_string())
        .collect();
    assert!(panics.is_empty(), "panics: {panics:?}");
    let exact = cases.iter().filter(|c| c.exact()).count();
    assert!(exact >= floor, "{exact}/{} exact, was {floor}", cases.len());
}

#[test]
fn godot_4_8_tests() {
    let Some(root) = tests_root() else { return };
    check(&root, 509);
}

#[test]
fn godot_4_7_tests() {
    let Some(root) = series_root("4.7") else {
        return;
    };
    check(&root, 496);
}
