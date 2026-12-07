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
];

pub fn is_code(code: &str) -> bool {
    CODES.contains(&code)
}
