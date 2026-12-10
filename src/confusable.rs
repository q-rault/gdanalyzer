//! Godot's Unicode security checks on identifiers (`TextServer::spoof_check`
//! and `TextServer::is_confusable`, done with ICU), here with the same
//! Unicode rules (UTS #39) from the `unicode-security` crate.

use unicode_security::{
    GeneralSecurityProfile, RestrictionLevel, RestrictionLevelDetection, skeleton,
};

/// The tokenizer's keyword list, in its order.
pub(crate) const KEYWORDS: &[&str] = &[
    "as",
    "and",
    "assert",
    "await",
    "break",
    "breakpoint",
    "class",
    "class_name",
    "const",
    "continue",
    "elif",
    "else",
    "enum",
    "extends",
    "for",
    "func",
    "if",
    "in",
    "is",
    "match",
    "namespace",
    "not",
    "or",
    "pass",
    "preload",
    "return",
    "self",
    "signal",
    "static",
    "super",
    "trait",
    "var",
    "void",
    "while",
    "when",
    "yield",
    "INF",
    "NAN",
    "PI",
    "TAU",
];

/// `spoof_check`: characters outside the identifier set, or scripts mixed
/// beyond the moderately restrictive level (Latin with one other script
/// that is neither Cyrillic nor Greek). ASCII identifiers always pass.
pub fn spoof_check(name: &str) -> bool {
    if name.is_ascii() {
        return false;
    }
    !name.chars().all(|c| c.identifier_allowed())
        || name.detect_restriction_level() > RestrictionLevel::ModeratelyRestrictive
}

/// The keyword a non-ASCII identifier looks like (`is_confusable` against
/// the keyword list): the first with the same skeleton.
pub fn confusable_keyword(name: &str) -> Option<&'static str> {
    let len = name.chars().count();
    if name.is_ascii() || !(2..=10).contains(&len) {
        return None;
    }
    let skel: String = skeleton(name).collect();
    KEYWORDS
        .iter()
        .find(|k| skeleton(k).collect::<String>() == skel)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn godot_examples() {
        assert!(!spoof_check("port"));
        assert!(spoof_check("pοrt")); // Greek omicron.
        assert!(spoof_check("my_vАr")); // Cyrillic A.
        assert!(!spoof_check("café"));
        assert!(!spoof_check("переменная"));
        assert_eq!(confusable_keyword("аs"), Some("as")); // Cyrillic a.
        assert_eq!(confusable_keyword("as"), None);
        assert_eq!(confusable_keyword("été"), None);
    }
}
