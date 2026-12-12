//! What GDScript does differently from one Godot version to the next.
//!
//! The code asks a rule (`rules.linter_pass`), never a version number:
//! this table is the one place that knows which version does what. Adding
//! a version is adding its row; when a rule has the same value in every
//! version gdanalyzer supports, it goes, and so does its code
//! (`every_rule_still_differs` checks it).
//!
//! What differs in the engine API (classes, methods, constants) is data,
//! one file per version (`engine::engine_for`), not rules.

use crate::engine::GodotVersion;

/// GDScript's behaviour in one Godot version. Only the rows of
/// [`Rules::of`] are real Godot versions: don't mix rules from several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Rules {
    /// Godot 4.8's `GDScriptLinter`: a pass after the analysis, on a script
    /// without errors, with `ONREADY_WITH_CAST` and `CONFUSABLE_IDENTIFIER`
    /// (only on declared names; the parser checked every identifier
    /// before). Its warnings are reported apart from the others' (a tool
    /// running Godot runs it apart).
    pub linter_pass: bool,
    /// Godot 4.8 counts a local's uses while analyzing (`reduce_identifier`),
    /// not while parsing: `obj.name` is not a use of a local `name`, and
    /// the unused warnings come at the end of the block.
    pub counts_usages_in_analyzer: bool,
    /// `CONFUSABLE_TEMPORARY_MODIFICATION`, new in Godot 4.7.
    pub confusable_temporary_modification: bool,
    /// Godot 4.8: `extends` doesn't find the class itself among the
    /// classes in scope, and a class extending itself is an error.
    pub extends_skips_own_class: bool,
    /// Godot 4.8 takes the type of an untyped getter as a hard type
    /// (`as_hard_type`): an inferred one is a Variant.
    pub untyped_getter_is_hard: bool,
    /// Godot 4.6 folds an operation on a null object at once
    /// (`reduce_binary_op`); 4.7 doesn't fold objects, shared values.
    pub folds_null_object_operations: bool,
    /// Godot 4.7 reduces an operation on an array or dictionary literal
    /// later, once the literal is constant; 4.6 leaves it not constant.
    pub reduces_container_operations_later: bool,
    /// `@export_enum` also takes a StringName (Godot 4.8).
    pub export_enum_takes_string_name: bool,
    /// Godot 4.8's message for a member used as a type names what it is
    /// ("is a variable, so it can't be used as a type").
    pub member_as_type_names_its_kind: bool,
    /// Godot 4.8: a variable holding a script is not a type, only a
    /// constant is.
    pub script_variable_is_not_a_type: bool,
    /// Before Godot 4.8, an untyped rest parameter is also warned about
    /// with the function, not only in `resolve_parameter`.
    pub warns_untyped_rest_with_function: bool,
    /// `char()` checks a constant code point (Godot 4.8, GH-120049).
    pub checks_char_code: bool,
    /// `self.free()` is an error (Godot 4.8).
    pub self_free_is_an_error: bool,
    /// `Color("...")` checks a constant color code (Godot 4.8, GH-89357).
    pub checks_color_code: bool,
    /// Godot 4.8's test runner turns on `UNTYPED_DECLARATION` and
    /// `INFERRED_DECLARATION` in a script with a `# enable <CODE>` line.
    pub tests_enable_warnings_by_comment: bool,
    /// Godot 4.8 warns about a string alone on a line
    /// (`STANDALONE_EXPRESSION`); older versions take it as a comment.
    pub warns_standalone_string: bool,
    /// Godot 4.8 names the token found where a condition's `:` is missing.
    pub missing_colon_names_token: bool,
    /// Godot 4.6's parser puts the tokenizer's errors where the previous
    /// token is (`push_error(current.literal)`).
    pub tokenizer_errors_at_previous_token: bool,
}

impl Rules {
    /// The rules of a Godot version.
    pub const fn of(version: GodotVersion) -> Rules {
        match version {
            GodotVersion::V4_6 => GODOT_4_6,
            GodotVersion::V4_7 => GODOT_4_7,
            GodotVersion::V4_8 => GODOT_4_8,
        }
    }
}

impl GodotVersion {
    /// What GDScript does in this version: see [`Rules`].
    pub const fn rules(self) -> Rules {
        Rules::of(self)
    }
}

const GODOT_4_6: Rules = Rules {
    linter_pass: false,
    counts_usages_in_analyzer: false,
    confusable_temporary_modification: false,
    extends_skips_own_class: false,
    untyped_getter_is_hard: false,
    folds_null_object_operations: true,
    reduces_container_operations_later: false,
    export_enum_takes_string_name: false,
    member_as_type_names_its_kind: false,
    script_variable_is_not_a_type: false,
    warns_untyped_rest_with_function: true,
    checks_char_code: false,
    self_free_is_an_error: false,
    checks_color_code: false,
    tests_enable_warnings_by_comment: false,
    warns_standalone_string: false,
    missing_colon_names_token: false,
    tokenizer_errors_at_previous_token: true,
};

const GODOT_4_7: Rules = Rules {
    confusable_temporary_modification: true,
    folds_null_object_operations: false,
    reduces_container_operations_later: true,
    tokenizer_errors_at_previous_token: false,
    ..GODOT_4_6
};

const GODOT_4_8: Rules = Rules {
    linter_pass: true,
    counts_usages_in_analyzer: true,
    extends_skips_own_class: true,
    untyped_getter_is_hard: true,
    export_enum_takes_string_name: true,
    member_as_type_names_its_kind: true,
    script_variable_is_not_a_type: true,
    warns_untyped_rest_with_function: false,
    checks_char_code: true,
    self_free_is_an_error: true,
    checks_color_code: true,
    tests_enable_warnings_by_comment: true,
    warns_standalone_string: true,
    missing_colon_names_token: true,
    ..GODOT_4_7
};

#[cfg(test)]
mod tests {
    use super::*;

    /// A rule with the same value in every supported version is no longer
    /// a difference: remove it and the code it guards.
    #[test]
    fn every_rule_still_differs() {
        let rows = [GODOT_4_6, GODOT_4_7, GODOT_4_8].map(|r| format!("{r:?}"));
        let fields = |row: &str| -> Vec<(String, String)> {
            let inner = &row[row.find('{').unwrap() + 1..row.rfind('}').unwrap()];
            inner
                .split(',')
                .filter_map(|f| f.split_once(':'))
                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                .collect()
        };
        let all: Vec<_> = rows.iter().map(|r| fields(r)).collect();
        for (i, (name, value)) in all[0].iter().enumerate() {
            assert!(
                all.iter().any(|row| &row[i].1 != value),
                "the rule {name} is the same in every supported version"
            );
        }
    }
}
