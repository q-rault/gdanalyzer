//! Godot's own tests, as a regression floor: no script Godot accepts may be
//! rejected, and the exact matches may not go down.
//!
//! The test scripts are the ones gdsyntax vendors in `tests/godot/4.7`.
//! `GDANALYZER_GODOT_TESTS` points at that folder; without it, a gdsyntax
//! checkout next to this repository is used. CI sets it, and there the test
//! fails if the folder is missing; elsewhere it is skipped.

use gdanalyzer::conformance;
use std::path::PathBuf;

fn tests_root() -> Option<PathBuf> {
    let root = match std::env::var_os("GDANALYZER_GODOT_TESTS") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../gdsyntax/tests/godot/4.7"),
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
        "skipped: no Godot test scripts at {}; set GDANALYZER_GODOT_TESTS to gdsyntax's tests/godot/4.7",
        root.display()
    );
    None
}

#[test]
fn godot_tests() {
    let Some(root) = tests_root() else { return };
    let cases = conformance::run(&root, "");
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
    assert!(exact >= 419, "{exact}/{} exact, was 419", cases.len());
}
