//! Warning messages, from `gdscript_warning.cpp` (`GDScriptWarning::get_message`).

pub fn message(code: &str, s: &[String]) -> String {
    let a = |i: usize| s.get(i).cloned().unwrap_or_default();
    match code {
        "UNASSIGNED_VARIABLE" => format!("The variable \"{}\" is used before being assigned a value.", a(0)),
        "UNASSIGNED_VARIABLE_OP_ASSIGN" => format!("The variable \"{}\" is modified with the compound-assignment operator \"{}=\" but was not previously initialized.", a(0), a(1)),
        "UNUSED_VARIABLE" => format!("The local variable \"{0}\" is declared but never used in the block. If this is intended, prefix it with an underscore: \"_{0}\".", a(0)),
        "UNUSED_LOCAL_CONSTANT" => format!("The local constant \"{0}\" is declared but never used in the block. If this is intended, prefix it with an underscore: \"_{0}\".", a(0)),
        "UNUSED_PRIVATE_CLASS_VARIABLE" => format!("The class variable \"{}\" is declared but never used in the class.", a(0)),
        "UNUSED_PARAMETER" => format!("The parameter \"{1}\" is never used in the function \"{0}()\". If this is intended, prefix it with an underscore: \"_{1}\".", a(0), a(1)),
        "UNUSED_SIGNAL" => format!("The signal \"{}\" is declared but never explicitly used in the class.", a(0)),
        "SHADOWED_VARIABLE" => format!("The local {} \"{}\" is shadowing an already-declared {} at line {} in the current class.", a(0), a(1), a(2), a(3)),
        "SHADOWED_VARIABLE_BASE_CLASS" => {
            if s.len() > 4 {
                format!("The local {} \"{}\" is shadowing an already-declared {} at line {} in the base class \"{}\".", a(0), a(1), a(2), a(3), a(4))
            } else {
                format!("The local {} \"{}\" is shadowing an already-declared {} in the base class \"{}\".", a(0), a(1), a(2), a(3))
            }
        }
        "SHADOWED_GLOBAL_IDENTIFIER" => format!("The {} \"{}\" has the same name as a {}.", a(0), a(1), a(2)),
        "UNREACHABLE_CODE" => format!("Unreachable code (statement after return) in function \"{}()\".", a(0)),
        "UNREACHABLE_PATTERN" => "Unreachable pattern (pattern after wildcard or bind).".into(),
        "STANDALONE_EXPRESSION" => "Standalone expression (the line may have no effect).".into(),
        "STANDALONE_TERNARY" => "Standalone ternary operator (the return value is being discarded).".into(),
        "INCOMPATIBLE_TERNARY" => "Values of the ternary operator are not mutually compatible.".into(),
        "UNSAFE_PROPERTY_ACCESS" => format!("The property \"{}\" is not present on the inferred type \"{}\" (but may be present on a subtype).", a(0), a(1)),
        "UNSAFE_METHOD_ACCESS" => format!("The method \"{}()\" is not present on the inferred type \"{}\" (but may be present on a subtype).", a(0), a(1)),
        "UNSAFE_CAST" => format!("Casting \"Variant\" to \"{}\" is unsafe.", a(0)),
        "UNSAFE_CALL_ARGUMENT" => format!("The argument {} of the {} \"{}()\" requires the subtype \"{}\" but the supertype \"{}\" was provided.", a(0), a(1), a(2), a(3), a(4)),
        "RETURN_VALUE_DISCARDED" => format!("The function \"{}()\" returns a value that will be discarded if not used.", a(0)),
        "INTEGER_DIVISION" => "Integer division. Decimal part will be discarded.".into(),
        "INT_AS_ENUM_WITHOUT_CAST" => "Integer used when an enum value is expected. If this is intended, cast the integer to the enum type using the \"as\" keyword.".into(),
        "INT_AS_ENUM_WITHOUT_MATCH" => format!("Cannot {} {} as Enum \"{}\": no enum member has matching value.", a(0), a(1), a(2)),
        "ENUM_VARIABLE_WITHOUT_DEFAULT" => format!("The variable \"{}\" has an enum type and does not set an explicit default value. The default will be set to \"0\".", a(0)),
        "UNSAFE_VOID_RETURN" => format!("The method \"{}()\" returns \"void\" but it's trying to return a call to \"{}()\" that can't be ensured to also be \"void\".", a(0), a(1)),
        "NARROWING_CONVERSION" => "Narrowing conversion (float is converted to int and loses precision).".into(),
        "EMPTY_FILE" => "Empty script file.".into(),
        "INFERENCE_ON_VARIANT" => format!("The {} type is being inferred from a Variant value, so it will be typed as Variant.", a(0)),
        "REDUNDANT_AWAIT" => "\"await\" keyword is unnecessary because the expression isn't a coroutine nor a signal.".into(),
        "ASSERT_ALWAYS_TRUE" => "Assert statement is redundant because the expression is always true.".into(),
        "ASSERT_ALWAYS_FALSE" => "Assert statement will raise an error because the expression is always false.".into(),
        "CONFUSABLE_LOCAL_DECLARATION" => format!("The {} \"{}\" is declared below in the parent block.", a(0), a(1)),
        "CONFUSABLE_LOCAL_USAGE" => format!("The identifier \"{}\" will be shadowed below in the block.", a(0)),
        "UNTYPED_DECLARATION" => {
            if a(0) == "Function" {
                format!("{} \"{}()\" has no static return type.", a(0), a(1))
            } else {
                format!("{} \"{}\" has no static type.", a(0), a(1))
            }
        }
        "INFERRED_DECLARATION" => format!("{} \"{}\" has an implicitly inferred static type.", a(0), a(1)),
        "STATIC_CALLED_ON_INSTANCE" => format!("The function \"{0}()\" is a static function but was called from an instance. Instead, it should be directly called from the type: \"{1}.{0}()\".", a(0), a(1)),
        "MISSING_TOOL" => "The base class script has the \"@tool\" annotation, but this script does not have it.".into(),
        "REDUNDANT_STATIC_UNLOAD" => "The \"@static_unload\" annotation is redundant because the file does not have a class with static variables.".into(),
        "MISSING_AWAIT" => "\"await\" keyword might be desired because the expression is a coroutine.".into(),
        "DEPRECATED_KEYWORD" => format!("The \"{}\" keyword is deprecated and will be removed in a future release. Please replace it with \"{}\".", a(0), a(1)),
        "CONFUSABLE_IDENTIFIER" => format!("The identifier \"{}\" has misleading characters and might be confused with something else.", a(0)),
        "CONFUSABLE_CAPTURE_REASSIGNMENT" => format!("Reassigning lambda capture does not modify the outer local variable \"{}\".", a(0)),
        "CONFUSABLE_TEMPORARY_MODIFICATION" => {
            if s.len() > 2 {
                format!("The built-in property \"{}\" will not be modified as a result of calling the method \"{}()\". Consider assigning the desired value to the property instead, or check the \"{}\" class for a specialized API.", a(1), a(2), a(0))
            } else {
                format!("The built-in property \"{}\" will not be modified in the assignment chain. Consider using a temporary variable and assigning it back instead, or check the \"{}\" class for a specialized API.", a(1), a(0))
            }
        }
        "NATIVE_METHOD_OVERRIDE" => format!("The method \"{}()\" overrides a method from native class \"{}\". This won't be called by the engine and may not work as expected.", a(0), a(1)),
        "GET_NODE_DEFAULT_WITHOUT_ONREADY" => format!("The default value uses \"{}\" which won't return nodes in the scene tree before \"_ready()\" is called. Use the \"@onready\" annotation to solve this.", a(0)),
        "ONREADY_WITH_EXPORT" => "\"@onready\" will set the default value after \"@export\" takes effect and will override it.".into(),
        "ONREADY_WITH_CAST" => format!("\"as\" will silently return \"null\" if the type of \"{}\" is wrong. Prefer assigning the node directly to an explicitly typed variable to get an error in such cases.", a(0)),
        _ => format!("<{code}>"),
    }
}

pub const CODES: &[&str] = &[
    "UNASSIGNED_VARIABLE",
    "UNASSIGNED_VARIABLE_OP_ASSIGN",
    "UNUSED_VARIABLE",
    "UNUSED_LOCAL_CONSTANT",
    "UNUSED_PRIVATE_CLASS_VARIABLE",
    "UNUSED_PARAMETER",
    "UNUSED_SIGNAL",
    "SHADOWED_VARIABLE",
    "SHADOWED_VARIABLE_BASE_CLASS",
    "SHADOWED_GLOBAL_IDENTIFIER",
    "UNREACHABLE_CODE",
    "UNREACHABLE_PATTERN",
    "STANDALONE_EXPRESSION",
    "STANDALONE_TERNARY",
    "INCOMPATIBLE_TERNARY",
    "UNTYPED_DECLARATION",
    "INFERRED_DECLARATION",
    "UNSAFE_PROPERTY_ACCESS",
    "UNSAFE_METHOD_ACCESS",
    "UNSAFE_CAST",
    "UNSAFE_CALL_ARGUMENT",
    "UNSAFE_VOID_RETURN",
    "RETURN_VALUE_DISCARDED",
    "STATIC_CALLED_ON_INSTANCE",
    "MISSING_TOOL",
    "REDUNDANT_STATIC_UNLOAD",
    "REDUNDANT_AWAIT",
    "MISSING_AWAIT",
    "ASSERT_ALWAYS_TRUE",
    "ASSERT_ALWAYS_FALSE",
    "INTEGER_DIVISION",
    "NARROWING_CONVERSION",
    "INT_AS_ENUM_WITHOUT_CAST",
    "INT_AS_ENUM_WITHOUT_MATCH",
    "ENUM_VARIABLE_WITHOUT_DEFAULT",
    "EMPTY_FILE",
    "DEPRECATED_KEYWORD",
    "CONFUSABLE_IDENTIFIER",
    "CONFUSABLE_LOCAL_DECLARATION",
    "CONFUSABLE_LOCAL_USAGE",
    "CONFUSABLE_CAPTURE_REASSIGNMENT",
    "CONFUSABLE_TEMPORARY_MODIFICATION",
    "INFERENCE_ON_VARIANT",
    "NATIVE_METHOD_OVERRIDE",
    "GET_NODE_DEFAULT_WITHOUT_ONREADY",
    "ONREADY_WITH_EXPORT",
    // Godot 4.8.
    "ONREADY_WITH_CAST",
];

pub fn is_code(code: &str) -> bool {
    CODES.contains(&code)
}

/// How a project treats a warning: `debug/gdscript/warnings/<name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ignore,
    Warn,
    Error,
}

/// The level of a warning in a project that doesn't set it
/// (`default_warning_levels` in `gdscript_warning.h`).
pub fn default_level(code: &str) -> Level {
    match code {
        "UNTYPED_DECLARATION"
        | "INFERRED_DECLARATION"
        | "UNSAFE_PROPERTY_ACCESS"
        | "UNSAFE_METHOD_ACCESS"
        | "UNSAFE_CAST"
        | "UNSAFE_CALL_ARGUMENT"
        | "RETURN_VALUE_DISCARDED"
        | "MISSING_AWAIT" => Level::Ignore,
        "INFERENCE_ON_VARIANT"
        | "NATIVE_METHOD_OVERRIDE"
        | "GET_NODE_DEFAULT_WITHOUT_ONREADY"
        | "ONREADY_WITH_EXPORT" => Level::Error,
        _ => Level::Warn,
    }
}

/// What Godot appends to a warning it reports as an error.
pub const TREATED_AS_ERROR: &str = " (Warning treated as error.)";

/// A project's warning settings, as `GDScriptParser::update_project_settings`
/// reads them from `project.godot`.
#[derive(Debug, Clone)]
pub struct Settings {
    /// `debug/gdscript/warnings/enable`.
    pub enabled: bool,
    /// The levels the project sets, by code.
    levels: std::collections::HashMap<&'static str, Level>,
    /// `debug/gdscript/warnings/directory_rules`: folder (with a trailing
    /// slash) and whether its scripts are excluded, deepest folders first.
    directory_rules: Vec<(String, bool)>,
}

impl Default for Settings {
    /// A project that sets nothing.
    fn default() -> Self {
        Settings {
            enabled: true,
            levels: Default::default(),
            directory_rules: vec![("res://addons/".into(), true)],
        }
    }
}

impl Settings {
    /// The settings of the `project.godot` in `root`, or the defaults.
    pub fn read(root: &std::path::Path) -> Settings {
        std::fs::read_to_string(root.join("project.godot"))
            .map(|text| Settings::parse(&text))
            .unwrap_or_default()
    }

    /// The settings of a `project.godot`'s text.
    pub fn parse(project_godot: &str) -> Settings {
        let mut settings = Settings::default();
        let mut rules: Option<Vec<(String, bool)>> = None;
        let mut exclude_addons: Option<bool> = None;
        let mut in_debug = false;
        let mut lines = project_godot.lines();
        while let Some(line) = lines.next() {
            let line = line.trim();
            if line.starts_with('[') {
                in_debug = line == "[debug]";
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let Some(name) = key.trim().strip_prefix("gdscript/warnings/") else {
                continue;
            };
            if !in_debug {
                continue;
            }
            let mut value = value.trim().to_string();
            // A dictionary may span lines.
            if value.starts_with('{') {
                while !value.contains('}') {
                    let Some(next) = lines.next() else { break };
                    value.push_str(next.trim());
                }
            }
            match name {
                "enable" => settings.enabled = value != "false",
                "exclude_addons" => exclude_addons = Some(value != "false"),
                "directory_rules" => rules = Some(parse_rules(&value)),
                _ => {
                    let code = name.to_ascii_uppercase();
                    // Godot reads the level as an int: `false` (Godot 3's
                    // style) is 0, `true` is 1.
                    let level = match value.as_str() {
                        "false" => Ok(0),
                        "true" => Ok(1),
                        _ => value.parse::<u8>(),
                    };
                    let (Some(code), Ok(level)) = (CODES.iter().find(|c| **c == code), level)
                    else {
                        continue;
                    };
                    let level = match level {
                        0 => Level::Ignore,
                        1 => Level::Warn,
                        _ => Level::Error,
                    };
                    settings.levels.insert(code, level);
                }
            }
        }
        let mut rules = rules.unwrap_or_else(|| settings.directory_rules.clone());
        // Godot 4.5's setting, which 4.6 turns into a rule.
        if let Some(exclude) = exclude_addons {
            rules.retain(|(dir, _)| dir != "res://addons/");
            rules.push(("res://addons/".into(), exclude));
        }
        // Deepest first; a stable sort keeps the file's order otherwise.
        rules.sort_by_key(|(dir, _)| std::cmp::Reverse(dir.matches('/').count()));
        settings.directory_rules = rules;
        settings
    }

    /// The level of a warning.
    pub fn level(&self, code: &str) -> Level {
        self.levels
            .get(code)
            .copied()
            .unwrap_or_else(|| default_level(code))
    }

    /// Whether the script at a `res://` path reports no warning at all.
    pub fn ignores_script(&self, path: &str) -> bool {
        if !self.enabled {
            return true;
        }
        self.directory_rules
            .iter()
            .find(|(dir, _)| path.starts_with(dir.as_str()))
            .is_some_and(|(_, exclude)| *exclude)
    }
}

/// `{ "res://addons": 0, "res://addons/mine": 1 }`: 0 excludes, 1 includes.
fn parse_rules(value: &str) -> Vec<(String, bool)> {
    let inner = value.trim().trim_start_matches('{').trim_end_matches('}');
    inner
        .split(',')
        .filter_map(|pair| {
            let (dir, decision) = pair.rsplit_once(':')?;
            let mut dir = dir.trim().trim_matches('"').to_string();
            if !dir.starts_with("res://") {
                return None;
            }
            if !dir.ends_with('/') {
                dir.push('/');
            }
            match decision.trim() {
                "0" => Some((dir, true)),
                "1" => Some((dir, false)),
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_godot() {
        let s = Settings::default();
        assert_eq!(s.level("UNUSED_VARIABLE"), Level::Warn);
        assert_eq!(s.level("UNTYPED_DECLARATION"), Level::Ignore);
        assert_eq!(s.level("ONREADY_WITH_EXPORT"), Level::Error);
        assert!(s.ignores_script("res://addons/a/b.gd"));
        assert!(!s.ignores_script("res://player.gd"));
    }

    #[test]
    fn reads_project_godot() {
        let s = Settings::parse(
            "[application]\n\nconfig/name=\"x\"\n\n[debug]\n\ngdscript/warnings/unused_variable=2\ngdscript/warnings/untyped_declaration=1\ngdscript/warnings/integer_division=0\ngdscript/warnings/directory_rules={\n\"res://addons\": 0,\n\"res://addons/mine\": 1\n}\n",
        );
        assert_eq!(s.level("UNUSED_VARIABLE"), Level::Error);
        assert_eq!(s.level("UNTYPED_DECLARATION"), Level::Warn);
        assert_eq!(s.level("INTEGER_DIVISION"), Level::Ignore);
        assert!(s.ignores_script("res://addons/other/a.gd"));
        assert!(!s.ignores_script("res://addons/mine/a.gd"));
    }

    #[test]
    fn reads_godot_4_5_exclude_addons_and_enable() {
        let s = Settings::parse("[debug]\ngdscript/warnings/exclude_addons=false\n");
        assert!(!s.ignores_script("res://addons/a.gd"));
        let s = Settings::parse(
            "[debug]\ngdscript/warnings/shadowed_variable=false\ngdscript/warnings/untyped_declaration=true\n",
        );
        assert_eq!(s.level("SHADOWED_VARIABLE"), Level::Ignore);
        assert_eq!(s.level("UNTYPED_DECLARATION"), Level::Warn);
        let s = Settings::parse("[debug]\ngdscript/warnings/enable=false\n");
        assert!(s.ignores_script("res://player.gd"));
    }
}
