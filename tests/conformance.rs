//! Godot's own tests, vendored by gdsyntax, as a regression floor: no script
//! Godot accepts may be rejected, and the exact matches may not go down.

use gdanalyzer::conformance;
use std::path::Path;

const TESTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../gdsyntax/tests/godot/4.7");

#[test]
fn godot_tests() {
    let root = Path::new(TESTS);
    assert!(
        root.is_dir(),
        "{TESTS} is missing: gdsyntax must sit next to gdanalyzer"
    );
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
    assert!(exact >= 414, "{exact}/{} exact, was 414", cases.len());
}
