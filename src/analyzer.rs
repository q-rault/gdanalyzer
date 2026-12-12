//! Port of `gdscript_analyzer.cpp` (Godot 4.7.2): a first slice.
//!
//! What this slice covers, function by function after Godot's: declared and
//! inferred types of variables, constants and parameters
//! (`resolve_assignable`), type specifiers with built-in and native types
//! (`resolve_datatype`), identifiers (`reduce_identifier`), literals, arrays,
//! dictionaries, binary/unary/ternary operators with constant folding,
//! assignments, type tests, and the warnings that go with them (unused,
//! shadowing, integer division, narrowing...).
//!
//! What it doesn't cover yet gets an *unknown* type (`DataType::unknown`):
//! script classes, enums, most calls, subscripts, casts, preloads, awaits...
//! Every check that involves an unknown type is skipped, so the port stays
//! silent where it isn't sure instead of reporting a false error.

use crate::ast::*;
use crate::engine::{Engine, GodotVersion, engine, engine_for};
use crate::project::Project;
use crate::script::ParsedScript;
use crate::types::{DataType, TypeKind, TypeSource, VariantType};
use crate::variant::Variant;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::OnceLock;

static GLOBAL_CLASSES: OnceLock<HashSet<String>> = OnceLock::new();

/// The `class_name`s of the project (Godot's `ScriptServer` global classes).
/// Set once, before analyzing.
pub fn set_global_classes(names: HashSet<String>) {
    let _ = GLOBAL_CLASSES.set(names);
}

fn global_classes() -> &'static HashSet<String> {
    GLOBAL_CLASSES.get_or_init(HashSet::new)
}

/// The utility functions Godot evaluates on constant arguments while
/// analyzing (`Variant::UTILITY_FUNC_TYPE_MATH`, the same in 4.6 to 4.8).
const MATH_UTILITIES: [&str; 78] = [
    "abs",
    "absf",
    "absi",
    "acos",
    "acosh",
    "angle_difference",
    "asin",
    "asinh",
    "atan",
    "atan2",
    "atanh",
    "bezier_derivative",
    "bezier_interpolate",
    "ceil",
    "ceilf",
    "ceili",
    "clamp",
    "clampf",
    "clampi",
    "cos",
    "cosh",
    "cubic_interpolate",
    "cubic_interpolate_angle",
    "cubic_interpolate_angle_in_time",
    "cubic_interpolate_in_time",
    "db_to_linear",
    "deg_to_rad",
    "ease",
    "exp",
    "floor",
    "floorf",
    "floori",
    "fmod",
    "fposmod",
    "inverse_lerp",
    "is_equal_approx",
    "is_finite",
    "is_inf",
    "is_nan",
    "is_zero_approx",
    "lerp",
    "lerp_angle",
    "lerpf",
    "linear_to_db",
    "log",
    "max",
    "maxf",
    "maxi",
    "min",
    "minf",
    "mini",
    "move_toward",
    "nearest_po2",
    "pingpong",
    "posmod",
    "pow",
    "rad_to_deg",
    "remap",
    "rotate_toward",
    "round",
    "roundf",
    "roundi",
    "sign",
    "signf",
    "signi",
    "sin",
    "sinh",
    "smoothstep",
    "snapped",
    "snappedf",
    "snappedi",
    "sqrt",
    "step_decimals",
    "tan",
    "tanh",
    "wrap",
    "wrapf",
    "wrapi",
];

/// GDScript's own utility functions (`GDScriptUtilityFunctions`) and their
/// return types, plus `preload` and `assert` (`get_public_functions`).
const GDSCRIPT_FUNCTIONS: &[(&str, &str)] = &[
    ("convert", "Variant"),
    ("type_exists", "bool"),
    ("char", "String"),
    ("ord", "int"),
    ("range", "Array"),
    ("load", "Resource"),
    ("inst_to_dict", "Dictionary"),
    ("dict_to_inst", "Object"),
    ("Color8", "Color"),
    ("print_debug", "void"),
    ("print_stack", "void"),
    ("get_stack", "Array"),
    ("len", "int"),
    ("is_instance_of", "bool"),
];

/// The packed array types (`is_typed_container_type`).
fn is_packed_array(t: VariantType) -> bool {
    is_type_shared(t)
        && !matches!(
            t,
            VariantType::Object | VariantType::Dictionary | VariantType::Array
        )
}

/// `Color::html_is_valid`: `#` (optional) and 3, 4, 6 or 8 hex digits.
fn html_is_valid(code: &str) -> bool {
    let digits = code.strip_prefix('#').unwrap_or(code);
    matches!(digits.chars().count(), 3 | 4 | 6 | 8) && digits.chars().all(|c| c.is_ascii_hexdigit())
}

/// `Color::find_named_color` finds it: the name without spaces, `-`, `_`,
/// `'` and `.`, in any case.
fn is_named_color(code: &str) -> bool {
    const NAMES: &str = "ALICEBLUE ANTIQUEWHITE AQUA AQUAMARINE AZURE BEIGE BISQUE BLACK \
        BLANCHEDALMOND BLUE BLUEVIOLET BROWN BURLYWOOD CADETBLUE CHARTREUSE CHOCOLATE CORAL \
        CORNFLOWERBLUE CORNSILK CRIMSON CYAN DARKBLUE DARKCYAN DARKGOLDENROD DARKGRAY DARKGREEN \
        DARKKHAKI DARKMAGENTA DARKOLIVEGREEN DARKORANGE DARKORCHID DARKRED DARKSALMON \
        DARKSEAGREEN DARKSLATEBLUE DARKSLATEGRAY DARKTURQUOISE DARKVIOLET DEEPPINK DEEPSKYBLUE \
        DIMGRAY DODGERBLUE FIREBRICK FLORALWHITE FORESTGREEN FUCHSIA GAINSBORO GHOSTWHITE GOLD \
        GOLDENROD GRAY GREEN GREENYELLOW HONEYDEW HOTPINK INDIANRED INDIGO IVORY KHAKI LAVENDER \
        LAVENDERBLUSH LAWNGREEN LEMONCHIFFON LIGHTBLUE LIGHTCORAL LIGHTCYAN LIGHTGOLDENROD \
        LIGHTGRAY LIGHTGREEN LIGHTPINK LIGHTSALMON LIGHTSEAGREEN LIGHTSKYBLUE LIGHTSLATEGRAY \
        LIGHTSTEELBLUE LIGHTYELLOW LIME LIMEGREEN LINEN MAGENTA MAROON MEDIUMAQUAMARINE \
        MEDIUMBLUE MEDIUMORCHID MEDIUMPURPLE MEDIUMSEAGREEN MEDIUMSLATEBLUE MEDIUMSPRINGGREEN \
        MEDIUMTURQUOISE MEDIUMVIOLETRED MIDNIGHTBLUE MINTCREAM MISTYROSE MOCCASIN NAVAJOWHITE \
        NAVYBLUE OLDLACE OLIVE OLIVEDRAB ORANGE ORANGERED ORCHID PALEGOLDENROD PALEGREEN \
        PALETURQUOISE PALEVIOLETRED PAPAYAWHIP PEACHPUFF PERU PINK PLUM POWDERBLUE PURPLE \
        REBECCAPURPLE RED ROSYBROWN ROYALBLUE SADDLEBROWN SALMON SANDYBROWN SEAGREEN SEASHELL \
        SIENNA SILVER SKYBLUE SLATEBLUE SLATEGRAY SNOW SPRINGGREEN STEELBLUE TAN TEAL THISTLE \
        TOMATO TRANSPARENT TURQUOISE VIOLET WEBGRAY WEBGREEN WEBMAROON WEBPURPLE WHEAT WHITE \
        WHITESMOKE YELLOW YELLOWGREEN";
    let name: String = code
        .chars()
        .filter(|c| !" -_'.".contains(*c))
        .collect::<String>()
        .to_uppercase();
    !name.is_empty() && NAMES.split_whitespace().any(|n| n == name)
}

/// `Variant::is_type_shared`: values passed by reference.
fn is_type_shared(t: VariantType) -> bool {
    use VariantType::*;
    matches!(
        t,
        Object
            | Dictionary
            | Array
            | PackedByteArray
            | PackedInt32Array
            | PackedInt64Array
            | PackedFloat32Array
            | PackedFloat64Array
            | PackedStringArray
            | PackedVector2Array
            | PackedVector3Array
            | PackedColorArray
            | PackedVector4Array
    )
}

fn gdscript_function(name: &str) -> Option<&'static str> {
    GDSCRIPT_FUNCTIONS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, r)| *r)
}

/// A class of this script (`script` is `None`) or of another script of the
/// project, already analyzed.
#[derive(Clone)]
struct ClassRef {
    script: Option<Rc<ParsedScript>>,
    id: NodeId,
}

impl ClassRef {
    fn same(&self, other: &ClassRef) -> bool {
        self.id == other.id
            && match (&self.script, &other.script) {
                (None, None) => true,
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                _ => false,
            }
    }
}

/// One step of `get_class_node_current_scope_classes`: a class, or a base
/// the port can't follow (its members are unknown).
#[derive(Clone)]
enum Scope {
    Class(ClassRef),
    Unknown,
}

/// A function's signature (`get_function_signature`).
#[derive(Clone)]
struct Sig {
    ret: DataType,
    params: Vec<DataType>,
    defaults: usize,
    vararg: bool,
    is_static: bool,
    is_virtual: bool,
    is_abstract: bool,
    is_coroutine: bool,
}

/// The name of unnamed enums, in their types (`UNNAMED_ENUM`).
const UNNAMED_ENUM: &str = "<anonymous enum>";

enum SigLookup {
    Found(Box<Sig>),
    NotFound,
    /// Maybe in a base the port can't follow.
    Unknown,
    /// An error was pushed.
    Error,
}

/// What `reduce_identifier_from_base` finds for a name.
#[derive(Clone)]
enum Lookup {
    Found(Box<Hit>),
    NotFound,
    /// It may be a member of a base the port can't follow.
    Unknown,
}

#[derive(Clone)]
struct Hit {
    kind: HitKind,
    datatype: DataType,
    /// The value of a constant, when known.
    value: Option<Variant>,
    is_static: bool,
    /// The member's node, when it is a member of this script.
    local_node: Option<NodeId>,
    /// For a constant holding a script (`preload("a.gd")`), the script's
    /// meta type, whatever the constant's declared type.
    script_value: Option<DataType>,
    /// A constant whose value is `null` in Godot though its type isn't
    /// `Nil` (`ParsedScript::nil_values`).
    nil_value: bool,
    /// For a member of another script: that script and the member's node.
    external: Option<(Rc<ParsedScript>, NodeId)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HitKind {
    Member(MemberKind),
    /// The class the identifier names itself.
    OwnClass,
    NativeProperty,
    NativeMethod,
    NativeSignal,
    NativeConstant,
}

pub struct Analyzer<'a> {
    pub p: &'a mut ParsedScript,
    e: &'static Engine,
    /// The Godot version the script is checked for.
    version: GodotVersion,
    project: Option<&'a Project>,
    current_class: Option<NodeId>,
    current_function: Option<NodeId>,
    static_context: bool,
    /// Classes whose inheritance is being resolved, or was.
    inheritance_resolving: HashSet<NodeId>,
    inheritance_resolved: HashSet<NodeId>,
    resolving: HashSet<NodeId>,
    /// Members of other scripts that could not be resolved because of a
    /// cycle through this one (`check_external_wait`): reported once.
    external_failed: HashSet<(String, String)>,
    resolved: HashSet<NodeId>,
    owner_class: HashMap<NodeId, NodeId>,
    /// Constant expressions whose value the port doesn't hold, only the
    /// type (`Color.RED`): constant for checks, never folded.
    opaque_constants: HashSet<NodeId>,
    /// A class's inheritance failed with an error: Godot analyzes no further.
    inheritance_failed: bool,
    /// Identifiers reported as not declared.
    undeclared: HashSet<NodeId>,
    /// The type Godot gives a function without a return type once its body
    /// is resolved (`decide_suite_type`), for this script's functions.
    inferred_returns: HashMap<NodeId, DataType>,
    /// The identifier being looked up, where Godot reports a cyclic
    /// reference (`resolve_class_member`'s `p_source`).
    member_source: Option<NodeId>,
    /// Members resolved from a lambda's body, which Godot resolves after
    /// the member holding the lambda: no cyclic reference through it.
    from_lambda_body: bool,
    /// Class members being resolved, with the error count when each began.
    member_stack: Vec<(NodeId, usize)>,
    /// Members of other scripts resolved so far: Godot shares their parser
    /// for the whole analysis, so it resolves each once.
    external_resolved: HashSet<(String, NodeId)>,
    /// Classes of other scripts whose interface, or body, was resolved as
    /// the base of a class here.
    external_interfaces: HashSet<(String, NodeId)>,
    external_bodies: HashSet<(String, NodeId)>,
    /// How many lambda bodies are being resolved.
    lambda_body_depth: usize,
    /// The enum values whose custom value is being reduced.
    resolving_enum_values: HashSet<(NodeId, i32)>,
    /// The enum whose values are being resolved (`current_enum`).
    current_enum: Option<NodeId>,
    /// The index of the value `resolve_enum` is resolving.
    current_enum_index: usize,
    /// Identifiers that name a constant the port knows is one: an enum, an
    /// enum value, or a constant with a known type (not a class or script).
    enum_refs: HashSet<NodeId>,
}

fn op_name(op: BinaryOp) -> &'static str {
    use BinaryOp::*;
    match op {
        Addition => "+",
        Subtraction => "-",
        Multiplication => "*",
        Division => "/",
        Modulo => "%",
        Power => "**",
        BitLeftShift => "<<",
        BitRightShift => ">>",
        BitAnd => "&",
        BitOr => "|",
        BitXor => "^",
        LogicAnd => "and",
        LogicOr => "or",
        ContentTest => "in",
        CompEqual => "==",
        CompNotEqual => "!=",
        CompLess => "<",
        CompLessEqual => "<=",
        CompGreater => ">",
        CompGreaterEqual => ">=",
    }
}

fn unary_name(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::Positive => "unary+",
        UnaryOp::Negative => "unary-",
        UnaryOp::Complement => "~",
        UnaryOp::LogicNot => "not",
    }
}

fn assign_op(op: AssignOp) -> Option<BinaryOp> {
    use AssignOp as A;
    use BinaryOp as B;
    Some(match op {
        A::None => return None,
        A::Addition => B::Addition,
        A::Subtraction => B::Subtraction,
        A::Multiplication => B::Multiplication,
        A::Division => B::Division,
        A::Modulo => B::Modulo,
        A::Power => B::Power,
        A::BitShiftLeft => B::BitLeftShift,
        A::BitShiftRight => B::BitRightShift,
        A::BitAnd => B::BitAnd,
        A::BitOr => B::BitOr,
        A::BitXor => B::BitXor,
    })
}

fn variant_type_of(v: &Variant) -> VariantType {
    match v {
        Variant::Nil => VariantType::Nil,
        Variant::Bool(_) => VariantType::Bool,
        Variant::Int(_) => VariantType::Int,
        Variant::Float(_) => VariantType::Float,
        Variant::String(_) => VariantType::String,
        Variant::StringName(_) => VariantType::StringName,
        Variant::NodePath(_) => VariantType::NodePath,
        Variant::Array(_) => VariantType::Array,
        Variant::NullObject => VariantType::Object,
    }
}

/// `type_from_variant` for the values the port can hold.
fn type_from_variant(v: &Variant) -> DataType {
    if *v == Variant::NullObject {
        // No class to type it with: unset.
        return DataType::default();
    }
    let mut t = DataType::builtin(variant_type_of(v), TypeSource::AnnotatedExplicit);
    t.is_constant = true;
    t
}

/// `Variant::can_convert_strict`.
fn can_convert_strict(from: VariantType, to: VariantType) -> bool {
    use VariantType::*;
    if from == to || to == Nil {
        return true;
    }
    if from == Nil {
        return to == Object;
    }
    let packed = [
        PackedByteArray,
        PackedInt32Array,
        PackedInt64Array,
        PackedFloat32Array,
        PackedFloat64Array,
        PackedStringArray,
        PackedVector2Array,
        PackedVector3Array,
        PackedColorArray,
        PackedVector4Array,
    ];
    let valid: &[VariantType] = match to {
        Bool => &[Int, Float],
        Int => &[Bool, Float],
        Float => &[Bool, Int],
        String => &[NodePath, StringName],
        Vector2 => &[Vector2i],
        Vector2i => &[Vector2],
        Rect2 => &[Rect2i],
        Rect2i => &[Rect2],
        Vector3 => &[Vector3i],
        Vector3i => &[Vector3],
        Vector4 => &[Vector4i],
        Vector4i => &[Vector4],
        Transform2D => &[Transform3D],
        Quaternion => &[Basis],
        Basis => &[Quaternion],
        Transform3D => &[Transform2D, Quaternion, Basis, Projection],
        Projection => &[Transform3D],
        Color => &[String, Int],
        Rid => &[Object],
        StringName => &[String],
        NodePath => &[String],
        Array => return packed.contains(&from),
        t if packed.contains(&t) => &[Array],
        _ => &[],
    };
    valid.contains(&from)
}

/// `Variant::can_convert`: the conversions of casts.
fn can_convert(from: VariantType, to: VariantType) -> bool {
    use VariantType::*;
    match to {
        _ if from == Nil => to == Object || to == Nil,
        Bool | Int | Float if from == String => true,
        String => from != Object,
        _ => can_convert_strict(from, to),
    }
}

/// Godot 4.6's evaluation of an operation on a null object (a failed
/// `preload`), where it differs from the operator table: comparing with
/// `null` or an object, and looking for a property in it.
enum NullObjectEval {
    Value(Variant),
    Message(&'static str),
}

fn null_object_evaluation(op: BinaryOp, a: &Variant, b: &Variant) -> Option<NullObjectEval> {
    if *a != Variant::NullObject && *b != Variant::NullObject {
        return None;
    }
    let nullish = |v: &Variant| matches!(v, Variant::Nil | Variant::NullObject);
    match op {
        BinaryOp::CompEqual if nullish(a) && nullish(b) => {
            Some(NullObjectEval::Value(Variant::Bool(true)))
        }
        BinaryOp::CompNotEqual if nullish(a) && nullish(b) => {
            Some(NullObjectEval::Value(Variant::Bool(false)))
        }
        // `OperatorEvaluatorObjectHasPropertyString`.
        BinaryOp::ContentTest
            if *b == Variant::NullObject
                && matches!(a, Variant::String(_) | Variant::StringName(_)) =>
        {
            Some(NullObjectEval::Message("Invalid base object for 'in'"))
        }
        _ => None,
    }
}

/// The result of constant folding: a value, an invalid operation, or an
/// operation the port can't evaluate yet.
enum Eval {
    Value(Variant),
    Invalid,
    Unsupported,
}

fn num(v: &Variant) -> Option<f64> {
    match v {
        Variant::Int(i) => Some(*i as f64),
        Variant::Float(f) => Some(*f),
        Variant::Bool(b) => Some(*b as i64 as f64),
        _ => None,
    }
}

/// `Variant::evaluate` for the values a literal can hold.
fn evaluate(e: &Engine, op: &str, a: &Variant, b: Option<&Variant>) -> Eval {
    use Variant as V;
    let at = variant_type_of(a).name();
    let bt = b.map(|b| variant_type_of(b).name()).unwrap_or("");
    if op != "and" && op != "or" && e.operator_return(op, at, bt).is_none() {
        return Eval::Invalid;
    }
    let Some(b) = b else {
        return match (op, a) {
            ("not", _) => Eval::Value(V::Bool(!a.booleanize())),
            ("unary-", V::Int(i)) => Eval::Value(V::Int(i.wrapping_neg())),
            ("unary-", V::Float(f)) => Eval::Value(V::Float(-f)),
            ("unary+", V::Int(_) | V::Float(_)) => Eval::Value(a.clone()),
            ("~", V::Int(i)) => Eval::Value(V::Int(!i)),
            _ => Eval::Unsupported,
        };
    };
    match op {
        "and" => return Eval::Value(V::Bool(a.booleanize() && b.booleanize())),
        "or" => return Eval::Value(V::Bool(a.booleanize() || b.booleanize())),
        "xor" => return Eval::Value(V::Bool(a.booleanize() != b.booleanize())),
        _ => {}
    }
    if let (V::Int(x), V::Int(y)) = (a, b) {
        let (x, y) = (*x, *y);
        let r = match op {
            "+" => V::Int(x.wrapping_add(y)),
            "-" => V::Int(x.wrapping_sub(y)),
            "*" => V::Int(x.wrapping_mul(y)),
            "/" if y != 0 => V::Int(x.wrapping_div(y)),
            "%" if y != 0 => V::Int(x.wrapping_rem(y)),
            "**" if y >= 0 => V::Int(x.wrapping_pow(y.min(u32::MAX as i64) as u32)),
            "<<" if (0..64).contains(&y) => V::Int(x.wrapping_shl(y as u32)),
            ">>" if (0..64).contains(&y) => V::Int(x.wrapping_shr(y as u32)),
            "&" => V::Int(x & y),
            "|" => V::Int(x | y),
            "^" => V::Int(x ^ y),
            "==" => V::Bool(x == y),
            "!=" => V::Bool(x != y),
            "<" => V::Bool(x < y),
            "<=" => V::Bool(x <= y),
            ">" => V::Bool(x > y),
            ">=" => V::Bool(x >= y),
            _ => return Eval::Unsupported,
        };
        return Eval::Value(r);
    }
    if matches!(a, V::Int(_) | V::Float(_)) && matches!(b, V::Int(_) | V::Float(_)) {
        let (x, y) = (num(a).unwrap(), num(b).unwrap());
        let r = match op {
            "+" => V::Float(x + y),
            "-" => V::Float(x - y),
            "*" => V::Float(x * y),
            "/" => V::Float(x / y),
            "**" => V::Float(x.powf(y)),
            "==" => V::Bool(x == y),
            "!=" => V::Bool(x != y),
            "<" => V::Bool(x < y),
            "<=" => V::Bool(x <= y),
            ">" => V::Bool(x > y),
            ">=" => V::Bool(x >= y),
            _ => return Eval::Unsupported,
        };
        return Eval::Value(r);
    }
    if let (V::Bool(x), V::Bool(y)) = (a, b) {
        return match op {
            "==" => Eval::Value(V::Bool(x == y)),
            "!=" => Eval::Value(V::Bool(x != y)),
            _ => Eval::Unsupported,
        };
    }
    match op {
        "==" | "!=" => {
            let same = match (a, b) {
                (V::Nil, V::Nil) => Some(true),
                (V::Nil, _) | (_, V::Nil) => Some(false),
                (V::String(x) | V::StringName(x), V::String(y) | V::StringName(y)) => Some(x == y),
                _ => None,
            };
            match same {
                Some(s) => Eval::Value(V::Bool(if op == "==" { s } else { !s })),
                None => Eval::Unsupported,
            }
        }
        "+" => match (a, b) {
            (V::String(x), V::String(y)) => Eval::Value(V::String(format!("{x}{y}"))),
            _ => Eval::Unsupported,
        },
        _ => Eval::Unsupported,
    }
}

impl<'a> Analyzer<'a> {
    /// An analyzer for a script alone: the project's `class_name`s are
    /// names only (see [`set_global_classes`]), with unknown types.
    pub fn new(p: &'a mut ParsedScript) -> Self {
        Analyzer {
            p,
            e: engine(),
            version: GodotVersion::LATEST,
            project: None,
            current_class: None,
            current_function: None,
            static_context: false,
            inheritance_resolving: HashSet::new(),
            inheritance_resolved: HashSet::new(),
            resolving: HashSet::new(),
            external_failed: HashSet::new(),
            resolved: HashSet::new(),
            owner_class: HashMap::new(),
            opaque_constants: HashSet::new(),
            inheritance_failed: false,
            undeclared: HashSet::new(),
            inferred_returns: HashMap::new(),
            member_source: None,
            from_lambda_body: false,
            lambda_body_depth: 0,
            member_stack: Vec::new(),
            external_resolved: HashSet::new(),
            external_interfaces: HashSet::new(),
            external_bodies: HashSet::new(),
            resolving_enum_values: HashSet::new(),
            current_enum: None,
            current_enum_index: 0,
            enum_refs: HashSet::new(),
        }
    }

    /// An analyzer for a script of a project: script classes are types,
    /// and the scripts it extends or preloads are analyzed through
    /// `project` (see [`Project::analyzed`]).
    /// An analyzer for a script of `project`, with the engine API of the
    /// project's Godot version.
    pub fn with_project(p: &'a mut ParsedScript, project: &'a Project) -> Self {
        let mut a = Analyzer::new(p);
        a.project = Some(project);
        a.version = project.godot_version();
        a.e = engine_for(a.version);
        a
    }

    pub fn analyze(&mut self) {
        let Some(head) = self.p.head else { return };
        if self.counts_usages() {
            self.forget_parser_usages();
        }
        self.collect_owners(head);
        self.resolve_class_inheritance_recursive(head);
        if self.inheritance_failed {
            // `analyze` stops when `resolve_inheritance` fails.
            return;
        }
        self.resolve_class(head);
        if self.rules().linter_pass && self.p.errors.is_empty() {
            self.lint();
        }
    }

    /// Godot 4.8's `GDScriptLinter`, which runs once the script is analyzed
    /// without errors: `CONFUSABLE_IDENTIFIER` on declared names, and
    /// `ONREADY_WITH_CAST`.
    fn lint(&mut self) {
        let declared: Vec<NodeId> = self
            .p
            .tree
            .nodes
            .iter()
            .flat_map(|n| match &n.kind {
                Kind::Class(c) => c.identifier.into_iter().collect(),
                Kind::Variable { a, .. } | Kind::Constant(a) | Kind::Parameter(a) => {
                    vec![a.identifier]
                }
                Kind::Function(f) => f.identifier.into_iter().collect(),
                Kind::Signal { identifier, .. } => vec![*identifier],
                Kind::For { variable, .. } => variable.iter().copied().collect(),
                Kind::Enum { identifier, values } => identifier
                    .iter()
                    .copied()
                    .chain(values.iter().map(|v| v.identifier))
                    .collect(),
                Kind::Pattern {
                    kind: PatternKind::Bind,
                    node,
                    ..
                } => node.iter().copied().collect(),
                _ => vec![],
            })
            .collect();
        for identifier in declared {
            let name = self.name(identifier);
            if self.node(identifier).start_line != -1 && crate::confusable::spoof_check(&name) {
                self.warn(identifier, "CONFUSABLE_IDENTIFIER", vec![name]);
            }
        }
        let casts: Vec<(NodeId, String)> = self
            .p
            .tree
            .nodes
            .iter()
            .filter_map(|n| match &n.kind {
                Kind::Variable {
                    a, onready: true, ..
                } => a.initializer,
                _ => None,
            })
            .filter_map(|init| match &self.node(init).kind {
                Kind::Cast {
                    operand: Some(op), ..
                } => match &self.node(*op).kind {
                    Kind::GetNode {
                        full_path,
                        use_dollar,
                    } => Some((
                        init,
                        format!("{}{full_path}", if *use_dollar { "$" } else { "%" }),
                    )),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        for (cast, path) in casts {
            self.warn(cast, "ONREADY_WITH_CAST", vec![path]);
        }
    }

    // ---- helpers ----

    /// Godot 4.8 counts the uses of locals while analyzing (in
    /// `reduce_identifier`), not while parsing: `obj.name` is not a use of
    /// a local `name`, and the warnings come at the end of the block.
    /// What this Godot version does differently: see [`crate::rules`].
    fn rules(&self) -> crate::rules::Rules {
        self.version.rules()
    }

    fn counts_usages(&self) -> bool {
        self.rules().counts_usages_in_analyzer
    }

    /// Clears the uses the lowering counted, as Godot 4.7's parser did.
    fn forget_parser_usages(&mut self) {
        let locals: Vec<NodeId> = self
            .p
            .tree
            .nodes
            .iter()
            .filter_map(|n| match &n.kind {
                Kind::Suite(s) => Some(s.locals.iter().map(|l| l.node).collect::<Vec<_>>()),
                _ => None,
            })
            .flatten()
            .collect();
        for node in locals {
            self.set_usages(node, 0);
        }
    }

    fn set_usages(&mut self, node: NodeId, value: i32) {
        match &mut self.p.tree[node].kind {
            Kind::Variable { a, .. } => a.usages = value,
            Kind::Constant(a) | Kind::Parameter(a) => a.usages = value,
            Kind::Identifier { usages, .. } => *usages = value,
            _ => {}
        }
    }

    fn add_usage(&mut self, node: NodeId, delta: i32) {
        match &mut self.p.tree[node].kind {
            Kind::Variable { a, .. } => a.usages += delta,
            Kind::Constant(a) | Kind::Parameter(a) => a.usages += delta,
            Kind::Identifier { usages, .. } => *usages += delta,
            _ => {}
        }
    }

    fn usages(&self, node: NodeId) -> i32 {
        match &self.node(node).kind {
            Kind::Variable { a, .. } => a.usages,
            Kind::Constant(a) | Kind::Parameter(a) => a.usages,
            Kind::Identifier { usages, .. } => *usages,
            _ => 1,
        }
    }

    fn node(&self, id: NodeId) -> &Node {
        &self.p.tree[id]
    }

    fn dt(&self, id: NodeId) -> DataType {
        self.p.tree[id].datatype.clone()
    }

    fn set_dt(&mut self, id: NodeId, t: DataType) {
        self.p.tree[id].datatype = t;
    }

    fn push_error(&mut self, msg: impl Into<String>, origin: NodeId) {
        self.p.push_error_at(msg, origin);
    }

    fn warn(&mut self, origin: NodeId, code: &'static str, symbols: Vec<String>) {
        if code == "CONFUSABLE_TEMPORARY_MODIFICATION"
            && !self.rules().confusable_temporary_modification
        {
            return;
        }
        self.p.push_warning(origin, code, symbols);
    }

    fn name(&self, identifier: NodeId) -> String {
        self.p.tree.name_of(identifier)
    }

    fn assignable(&self, id: NodeId) -> Option<Assignable> {
        match &self.node(id).kind {
            Kind::Variable { a, .. } | Kind::Constant(a) | Kind::Parameter(a) => Some(a.clone()),
            _ => None,
        }
    }

    /// `SuiteNode::has_local`/`get_local`: the suite or its parents.
    fn find_local(&self, suite: NodeId, name: &str) -> Option<Local> {
        let mut s = Some(suite);
        while let Some(id) = s {
            let Kind::Suite(data) = &self.node(id).kind else {
                return None;
            };
            if let Some(i) = data.locals_indices.get(name) {
                return Some(data.locals[*i].clone());
            }
            s = data.parent_block;
        }
        None
    }

    fn collect_owners(&mut self, class: NodeId) {
        let members = self.p.tree.class(class).members.clone();
        for m in members {
            self.owner_class.insert(m.node, class);
            if m.kind == MemberKind::Class {
                self.collect_owners(m.node);
            }
        }
    }

    // ---- script classes ----

    fn is_global_class(&self, name: &str) -> bool {
        match self.project {
            Some(p) => p.class_path(name).is_some(),
            None => global_classes().contains(name),
        }
    }

    fn is_autoload(&self, name: &str) -> bool {
        self.project.is_some_and(|p| p.is_autoload(name))
    }

    /// The script an autoload enabled as a global is, when it is a script.
    /// A scene autoload is typed by its root's script only once the
    /// autoload exists, in the editor, so it stays unknown here.
    fn singleton_script(&self, name: &str) -> Option<String> {
        let path = self.project?.singleton_path(name)?;
        path.ends_with(".gd").then(|| path.to_string())
    }

    /// The meta type of the head class of the script at `path`
    /// (`get_depended_parser_for` then `head->get_datatype()`): this script's
    /// own head, or another analyzed script's. Unknown when the script can't
    /// be read or is being analyzed (a dependency cycle).
    fn script_head_type(&mut self, path: &str) -> DataType {
        if path == self.p.script_path {
            let head = self.p.head();
            self.resolve_class_inheritance(head);
            return self.dt(head);
        }
        let Some(script) = self.project.and_then(|p| p.analyzed(path)) else {
            return DataType::unknown();
        };
        match script.head {
            Some(h) if script.tree[h].datatype.kind == TypeKind::Class => {
                script.tree[h].datatype.clone()
            }
            _ => DataType::unknown(),
        }
    }

    /// The meta type of a global class (`make_global_class_meta_type`).
    fn global_class_meta_type(&mut self, name: &str) -> DataType {
        match self.project.and_then(|p| p.class_path(name)) {
            Some(path) => {
                let path = path.to_string();
                self.script_head_type(&path)
            }
            None => DataType::unknown(),
        }
    }

    /// The class a `CLASS` type refers to.
    fn class_ref(&self, t: &DataType) -> Option<ClassRef> {
        if t.kind != TypeKind::Class || t.unknown {
            return None;
        }
        let id = t.class_type?;
        if t.script_path == self.p.script_path {
            return Some(ClassRef { script: None, id });
        }
        let script = self.project?.analyzed(&t.script_path)?;
        Some(ClassRef {
            script: Some(script),
            id,
        })
    }

    fn tree_of<'b>(&'b self, c: &'b ClassRef) -> &'b Tree {
        match &c.script {
            Some(s) => &s.tree,
            None => &self.p.tree,
        }
    }

    fn class_data_of<'b>(&'b self, c: &'b ClassRef) -> &'b ClassData {
        self.tree_of(c).class(c.id)
    }

    /// The meta type of a class of this script, once its inheritance is
    /// resolved.
    fn class_meta_type(&mut self, class: NodeId) -> DataType {
        self.resolve_class_inheritance(class);
        self.dt(class)
    }

    /// `type_from_metatype`.
    fn type_from_metatype(t: &DataType) -> DataType {
        let mut r = t.clone();
        r.is_meta_type = false;
        r.is_pseudo_type = false;
        if t.kind == TypeKind::Enum {
            r.builtin_type = VariantType::Int;
        } else {
            r.is_constant = false;
        }
        r
    }

    fn resolve_class_inheritance_recursive(&mut self, class: NodeId) {
        let failed_before = std::mem::take(&mut self.inheritance_failed);
        self.resolve_class_inheritance(class);
        let failed = self.inheritance_failed;
        self.inheritance_failed |= failed_before;
        if failed {
            // Godot returns before the inner classes.
            return;
        }
        let members = self.p.tree.class(class).members.clone();
        for m in members {
            if m.kind == MemberKind::Class {
                self.resolve_class_inheritance_recursive(m.node);
            }
        }
    }

    /// `resolve_class_inheritance`: the class's base type, and its own meta
    /// type. A base the port can't follow is an unknown type.
    fn resolve_class_inheritance(&mut self, class: NodeId) {
        if self.inheritance_resolved.contains(&class) {
            return;
        }
        if !self.inheritance_resolving.insert(class) {
            // Cyclic inheritance through the classes of this script: Godot
            // reports it; stay silent.
            return;
        }
        let prev_class = self.current_class.replace(class);
        let (fqcn, class_name, extends_used, extends, extends_path) = {
            let c = self.p.tree.class(class);
            (
                c.fqcn.clone(),
                c.identifier.map(|i| self.name(i)).unwrap_or_default(),
                c.extends_used,
                c.extends.clone(),
                c.extends_path.clone(),
            )
        };
        if let Some(identifier) = self.p.tree.class(class).identifier {
            if VariantType::from_name(&class_name).is_some_and(|t| t != VariantType::Nil) {
                self.push_error(
                    format!("Class \"{class_name}\" hides a built-in type."),
                    identifier,
                );
            } else if self.e.class_exists(&class_name) {
                self.push_error(
                    format!("Class \"{class_name}\" hides a native class."),
                    identifier,
                );
            }
        }
        let mut class_type = DataType {
            kind: TypeKind::Class,
            is_constant: true,
            is_meta_type: true,
            type_source: TypeSource::AnnotatedExplicit,
            class_type: Some(class),
            script_path: self.p.script_path.clone(),
            builtin_type: VariantType::Object,
            class_fqcn: fqcn,
            class_name,
            ..Default::default()
        };
        self.set_dt(class, class_type.clone());

        let base = if !extends_used {
            DataType::native("RefCounted", TypeSource::AnnotatedInferred)
        } else {
            let errors = self.p.errors.len();
            let base = self.resolve_extends(class, &extends, &extends_path);
            self.inheritance_failed |= self.p.errors.len() > errors;
            base
        };
        if base.kind == TypeKind::Class
            && let Some(base_ref) = self.class_ref(&base)
            && self.inherits_from(&base_ref, class)
        {
            self.push_error("Cyclic inheritance.", class);
            self.inheritance_failed = true;
            self.p.tree.class_mut(class).base_type = DataType::unknown();
        } else {
            class_type.native_type = if base.unknown {
                String::new()
            } else {
                base.native_type.clone()
            };
            class_type.unknown = false;
            self.p.tree.class_mut(class).base_type = base;
            self.set_dt(class, class_type);
        }
        // Class annotations (`@abstract`), applied once the base is known.
        if Some(class) != self.p.head {
            for ann in self.node(class).annotations.clone() {
                self.p.apply_annotation(ann, Some(class));
            }
        }
        self.current_class = prev_class;
        self.inheritance_resolving.remove(&class);
        self.inheritance_resolved.insert(class);
    }

    /// Whether a class (or one of its bases) is `class` of this script.
    fn inherits_from(&self, start: &ClassRef, class: NodeId) -> bool {
        let mut c = Some(start.clone());
        let mut steps = 0;
        while let Some(cur) = c {
            if cur.script.is_none() && cur.id == class {
                return true;
            }
            steps += 1;
            if steps > 64 {
                return false;
            }
            let base = self.class_data_of(&cur).base_type.clone();
            c = self.class_ref(&base);
        }
        false
    }

    /// The base type named by `extends`.
    fn resolve_extends(
        &mut self,
        class: NodeId,
        extends: &[NodeId],
        extends_path: &str,
    ) -> DataType {
        let mut base;
        let mut index = 0;
        if !extends_path.is_empty() {
            let path = crate::project::resolve_path(&self.p.script_path, extends_path);
            base = self.script_head_type(&path);
            if base.unknown
                && self
                    .project
                    .is_some_and(|p| p.is_on_disk() && !p.exists(&path))
            {
                self.push_error(
                    format!("Could not resolve super class path \"{path}\"."),
                    class,
                );
                return DataType::unknown();
            }
            self.warn_missing_tool(class, &path);
        } else {
            let Some(&id) = extends.first() else {
                return DataType::unknown();
            };
            index = 1;
            let name = self.name(id);
            if self.is_global_class(&name) {
                base = self.global_class_meta_type(&name);
                if let Some(path) = self.project.and_then(|p| p.class_path(&name)) {
                    let path = path.to_string();
                    self.warn_missing_tool(class, &path);
                }
            } else if self.is_autoload(&name) {
                let singleton = self.project.and_then(|p| p.singleton_path(&name));
                base = match singleton.map(str::to_string) {
                    Some(path) if path.ends_with(".gd") => self.script_head_type(&path),
                    Some(_) => {
                        self.push_error(format!("Singleton {name} is not a GDScript."), id);
                        DataType::unknown()
                    }
                    None => DataType::unknown(),
                };
            } else if self.e.class_exists(&name) {
                if self.e.singletons.contains(&name) {
                    self.push_error(
                        format!(
                            "Cannot inherit native class \"{name}\" because it is an engine singleton."
                        ),
                        id,
                    );
                    return DataType::unknown();
                }
                base = DataType::native(&name, TypeSource::AnnotatedExplicit);
            } else {
                // Other classes of the script in scope.
                let found = self.lookup_scope_type_from(
                    ClassRef {
                        script: None,
                        id: class,
                    },
                    &name,
                    self.rules().extends_skips_own_class,
                );
                match found {
                    Lookup::Found(hit) => match hit.kind {
                        HitKind::Member(MemberKind::Class) | HitKind::OwnClass => {
                            base = hit.datatype
                        }
                        HitKind::Member(MemberKind::Constant) => {
                            if hit.datatype.unknown {
                                return DataType::unknown();
                            }
                            if !matches!(hit.datatype.kind, TypeKind::Class | TypeKind::Script) {
                                self.push_error(
                                    format!(
                                        "Constant \"{name}\" is not a preloaded script or class."
                                    ),
                                    id,
                                );
                                return DataType::unknown();
                            }
                            base = hit.datatype;
                        }
                        HitKind::Member(k) => {
                            self.push_error(
                                format!(
                                    "Cannot use {} \"{name}\" in extends chain.",
                                    crate::script::member_type_name(k)
                                ),
                                id,
                            );
                            return DataType::unknown();
                        }
                        _ => return DataType::unknown(),
                    },
                    Lookup::Unknown => return DataType::unknown(),
                    Lookup::NotFound => {
                        if self.project.is_none() {
                            // Maybe a script class the port doesn't know.
                            return DataType::unknown();
                        }
                        self.push_error(format!("Could not find base class \"{name}\"."), id);
                        return DataType::unknown();
                    }
                }
            }
        }
        if index == 1
            && extends_path.is_empty()
            && self.is_class_itself(&base, class)
            && let Some(&id) = extends.first()
        {
            self.push_inherits_itself(id, extends.len() == 1);
            return DataType::unknown();
        }
        for (i, &id) in extends.iter().enumerate().skip(index) {
            if base.unknown {
                return DataType::unknown();
            }
            if base.kind != TypeKind::Class {
                self.push_error(
                    format!(
                        "Cannot get nested types for extension from non-GDScript type \"{base}\"."
                    ),
                    id,
                );
                return DataType::unknown();
            }
            let name = self.name(id);
            match self.lookup_in_class(&base, &name, true) {
                Lookup::Found(hit) => {
                    if hit.datatype.unknown {
                        return DataType::unknown();
                    }
                    if !matches!(hit.datatype.kind, TypeKind::Class | TypeKind::Script) {
                        self.push_error(
                            format!("Identifier \"{name}\" is not a preloaded script or class."),
                            id,
                        );
                        return DataType::unknown();
                    }
                    if self.is_class_itself(&hit.datatype, class) {
                        self.push_inherits_itself(id, i == extends.len() - 1);
                        return DataType::unknown();
                    }
                    base = hit.datatype;
                }
                Lookup::NotFound => {
                    self.push_error(format!("Could not find nested type \"{name}\"."), id);
                    return DataType::unknown();
                }
                Lookup::Unknown => return DataType::unknown(),
            }
        }
        base
    }

    /// Godot 4.8: `extends` names the class itself (`class_type == p_class`).
    fn is_class_itself(&self, t: &DataType, class: NodeId) -> bool {
        self.rules().extends_skips_own_class
            && !t.unknown
            && t.kind == TypeKind::Class
            && t.class_type == Some(class)
            && t.script_path == self.p.script_path
    }

    /// The error of a class whose `extends` names itself: at its end, a
    /// cycle; before, a member of its own.
    fn push_inherits_itself(&mut self, id: NodeId, at_end: bool) {
        let message = if at_end {
            "Cyclic inheritance."
        } else {
            "Classes can not inherit from their own members."
        };
        self.push_error(message, id);
    }

    /// `MISSING_TOOL`: a script that isn't `@tool` extending one that is.
    fn warn_missing_tool(&mut self, class: NodeId, base_path: &str) {
        let head = self.p.head();
        if self.p.tree.class(head).is_tool || base_path == self.p.script_path {
            return;
        }
        let base_is_tool = self
            .project
            .and_then(|p| p.analyzed(base_path))
            .and_then(|s| s.head.map(|h| s.tree.class(h).is_tool))
            .unwrap_or(false);
        if base_is_tool {
            self.warn(class, "MISSING_TOOL", vec![]);
        }
    }

    /// `get_class_node_current_scope_classes`: the class, its bases (and
    /// their outer classes), then its outer classes.
    fn scope_classes(&self, start: ClassRef) -> Vec<Scope> {
        let mut list: Vec<Scope> = Vec::new();
        self.scope_classes_into(start, &mut list);
        list
    }

    fn scope_classes_into(&self, c: ClassRef, list: &mut Vec<Scope>) {
        if list
            .iter()
            .any(|s| matches!(s, Scope::Class(x) if x.same(&c)))
            || list.len() > 256
        {
            return;
        }
        list.push(Scope::Class(c.clone()));
        let data = self.class_data_of(&c);
        let base = data.base_type.clone();
        let outer = data.outer;
        if base.unknown {
            list.push(Scope::Unknown);
        } else if base.kind == TypeKind::Class {
            match self.class_ref(&base) {
                Some(b) => self.scope_classes_into(b, list),
                None => list.push(Scope::Unknown),
            }
        }
        if let Some(o) = outer {
            self.scope_classes_into(
                ClassRef {
                    script: c.script.clone(),
                    id: o,
                },
                list,
            );
        }
    }

    /// The scope lookup of `resolve_datatype` and `resolve_class_inheritance`
    /// for a name that may be a class: a class of the scope with that name,
    /// or a member.
    fn lookup_scope_type(&mut self, start: ClassRef, name: &str, _source: NodeId) -> Lookup {
        self.lookup_scope_type_from(start, name, false)
    }

    /// [`Self::lookup_scope_type`]; with `skip_start`, not in the class
    /// itself (Godot 4.8's `extends`: a class can't inherit from its own
    /// members or itself).
    fn lookup_scope_type_from(&mut self, start: ClassRef, name: &str, skip_start: bool) -> Lookup {
        let first = start.clone();
        for scope in self.scope_classes(start) {
            let Scope::Class(c) = scope else {
                return Lookup::Unknown;
            };
            if skip_start && c.same(&first) {
                continue;
            }
            let data = self.class_data_of(&c);
            let own_name = data
                .identifier
                .map(|i| self.tree_of(&c).name_of(i))
                .unwrap_or_default();
            if own_name == name {
                let dt = self.class_type_of(&c);
                return Lookup::Found(Box::new(Hit {
                    kind: HitKind::OwnClass,
                    datatype: dt,
                    value: None,
                    is_static: true,
                    local_node: c.script.is_none().then_some(c.id),
                    script_value: None,
                    nil_value: false,
                    external: None,
                }));
            }
            if let Some(m) = data.get_member(name).cloned() {
                return Lookup::Found(Box::new(self.member_hit(&c, &m)));
            }
        }
        Lookup::NotFound
    }

    /// The meta type of a class, of this script or another.
    fn class_type_of(&mut self, c: &ClassRef) -> DataType {
        match &c.script {
            None => self.class_meta_type(c.id),
            Some(s) => s.tree[c.id].datatype.clone(),
        }
    }

    /// A member of a class as `reduce_identifier_from_base` sees it: its
    /// type resolved (members of this script are resolved on demand).
    fn member_hit(&mut self, c: &ClassRef, m: &Member) -> Hit {
        let local = c.script.is_none();
        let parent_enum = m.enum_value.as_ref().and_then(|v| v.parent_enum);
        let mut enum_cycle = false;
        if local {
            match m.kind {
                MemberKind::Variable | MemberKind::Constant => self.resolve_member(m.node),
                MemberKind::Function => self.resolve_function_signature(m.node),
                MemberKind::Class => self.resolve_class_inheritance(m.node),
                MemberKind::Enum => {
                    enum_cycle = self.function_cycle(m.node, &m.name, self.member_source);
                    self.resolve_enum(m.node);
                }
                MemberKind::EnumValue => {
                    if let Some(e) = parent_enum {
                        let index = m.enum_value.as_ref().map_or(-1, |v| v.index);
                        enum_cycle = self.resolving_enum_values.contains(&(e, index))
                            && self.function_cycle(e, &m.name, self.member_source);
                        self.resolve_enum(e);
                    }
                }
                _ => {}
            }
        }
        if enum_cycle {
            // A named enum has no type yet; an unnamed enum's value is
            // a constant of a type the port leaves unknown.
            let datatype = if m.kind == MemberKind::Enum {
                DataType {
                    kind: TypeKind::Resolving,
                    ..Default::default()
                }
            } else {
                DataType::unknown()
            };
            return Hit {
                kind: HitKind::Member(m.kind),
                datatype,
                value: None,
                is_static: true,
                local_node: Some(m.node),
                script_value: None,
                nil_value: false,
                external: None,
            };
        }
        let tree = self.tree_of(c);
        let node = &tree[m.node];
        let mut value = None;
        let mut script_value = None;
        let mut nil_value = false;
        let mut is_static = false;
        let datatype = match m.kind {
            MemberKind::Variable => {
                if let Kind::Variable { is_static: s, .. } = node.kind {
                    is_static = s;
                }
                node.datatype.clone()
            }
            MemberKind::Constant => {
                is_static = true;
                let init = match &node.kind {
                    Kind::Constant(a) => a.initializer,
                    _ => None,
                };
                if let Some(i) = init {
                    let nil_values = match &c.script {
                        Some(s) => &s.nil_values,
                        None => &self.p.nil_values,
                    };
                    nil_value = nil_values.contains(&i);
                    if tree[i].is_constant {
                        value = Some(tree[i].reduced_value.clone());
                    } else if nil_value {
                        // `reduce_identifier` takes the initializer's
                        // reduced value, never set: `null`.
                        value = Some(Variant::Nil);
                    }
                    let it = &tree[i].datatype;
                    if it.kind == TypeKind::Class && it.is_meta_type && !it.unknown {
                        script_value = Some(it.clone());
                    }
                }
                node.datatype.clone()
            }
            MemberKind::Function => {
                if let Kind::Function(f) = &node.kind {
                    is_static = f.is_static;
                }
                let mut t = DataType::builtin(VariantType::Callable, TypeSource::AnnotatedExplicit);
                t.is_constant = true;
                t
            }
            MemberKind::Signal => {
                let mut t = DataType::builtin(VariantType::Signal, TypeSource::AnnotatedExplicit);
                t.is_constant = true;
                t
            }
            MemberKind::Class => {
                is_static = true;
                node.datatype.clone()
            }
            MemberKind::Enum => {
                is_static = true;
                node.datatype.clone()
            }
            MemberKind::EnumValue => {
                is_static = true;
                let parent = parent_enum.map(|e| &tree[e]);
                let index = m.enum_value.as_ref().map_or(0, |v| v.index as usize);
                match parent {
                    Some(e) if e.datatype.is_set() && !e.datatype.unknown => {
                        if let Kind::Enum { values, .. } = &e.kind
                            && let Some(v) = values.get(index)
                            && v.resolved
                        {
                            value = Some(Variant::Int(v.value));
                        }
                        Self::type_from_metatype(&e.datatype)
                    }
                    _ => {
                        let mut t = DataType::unknown();
                        t.is_constant = true;
                        t
                    }
                }
            }
            MemberKind::Group => {
                is_static = true;
                let mut t = DataType::unknown();
                t.is_constant = true;
                t
            }
        };
        let datatype = if datatype.is_set() || datatype.unknown || datatype.is_resolving() {
            datatype
        } else {
            DataType::unknown()
        };
        Hit {
            kind: HitKind::Member(m.kind),
            datatype,
            value,
            is_static,
            local_node: local.then_some(m.node),
            script_value,
            nil_value,
            external: c.script.clone().map(|s| (s, m.node)),
        }
    }

    /// `reduce_identifier_from_base` for a class or native base (`base` is
    /// an instance or a meta type). `explicit` is false for a bare
    /// identifier, looked up from the current class.
    fn lookup_in_class(&mut self, base: &DataType, name: &str, explicit: bool) -> Lookup {
        if base.unknown {
            return Lookup::Unknown;
        }
        let is_constructor = base.is_meta_type && name == "new";
        if base.kind == TypeKind::Class {
            let Some(start) = self.class_ref(base) else {
                return Lookup::Unknown;
            };
            let mut is_base = true;
            let member_name = if is_constructor { "_init" } else { name };
            for scope in self.scope_classes(start) {
                let Scope::Class(c) = scope else {
                    return Lookup::Unknown;
                };
                let data = self.class_data_of(&c);
                if !explicit
                    && data
                        .identifier
                        .is_some_and(|i| self.tree_of(&c).name_of(i) == name)
                {
                    let dt = self.class_type_of(&c);
                    return Lookup::Found(Box::new(Hit {
                        kind: HitKind::OwnClass,
                        datatype: dt,
                        value: None,
                        is_static: true,
                        local_node: None,
                        script_value: None,
                        nil_value: false,
                        external: None,
                    }));
                }
                let member = data.get_member(member_name).cloned();
                let base_class_is_class = data.base_type.kind == TypeKind::Class;
                if let Some(m) = member {
                    let found = match m.kind {
                        MemberKind::Constant
                        | MemberKind::EnumValue
                        | MemberKind::Enum
                        | MemberKind::Class => true,
                        MemberKind::Variable => {
                            is_base
                                && (!base.is_meta_type
                                    || matches!(
                                        self.tree_of(&c)[m.node].kind,
                                        Kind::Variable {
                                            is_static: true,
                                            ..
                                        }
                                    ))
                        }
                        MemberKind::Signal => is_base && !base.is_meta_type,
                        MemberKind::Function => {
                            is_base
                                && (!base.is_meta_type
                                    || is_constructor
                                    || self.tree_of(&c).function(m.node).is_static)
                        }
                        MemberKind::Group => false,
                    };
                    if found {
                        return Lookup::Found(Box::new(self.member_hit(&c, &m)));
                    }
                }
                if is_base {
                    is_base = base_class_is_class;
                    if !is_base && explicit {
                        break;
                    }
                }
            }
            if base.native_type.is_empty() {
                return Lookup::Unknown;
            }
        }
        if base.kind == TypeKind::Class || base.kind == TypeKind::Native {
            if is_constructor && self.e.class_exists(&base.native_type) {
                // A native constructor, as Godot finds it: a Callable.
                return Lookup::Found(Box::new(Hit {
                    kind: HitKind::NativeMethod,
                    datatype: DataType::builtin(
                        VariantType::Callable,
                        TypeSource::AnnotatedExplicit,
                    ),
                    value: None,
                    is_static: true,
                    local_node: None,
                    script_value: None,
                    nil_value: false,
                    external: None,
                }));
            }
            return self.lookup_native(&base.native_type, name);
        }
        Lookup::Unknown
    }

    /// The native part of `reduce_identifier_from_base`.
    fn lookup_native(&self, native: &str, name: &str) -> Lookup {
        if !self.e.class_exists(native) {
            return Lookup::Unknown;
        }
        let hit = |kind, datatype| {
            Lookup::Found(Box::new(Hit {
                kind,
                datatype,
                value: None,
                is_static: false,
                local_node: None,
                script_value: None,
                nil_value: false,
                external: None,
            }))
        };
        if let Some(owner) =
            self.native_has(native.to_string(), |i| i.properties.contains_key(name))
        {
            let (ty, read_only) = self.e.classes[&owner].properties[name].clone();
            // `type_from_property` of the getter's return: an enum is typed.
            let mut t = if ty.starts_with("enum::") {
                self.engine_type(&ty)
            } else {
                self.type_from_engine(&ty)
            };
            t.is_read_only = read_only;
            return hit(HitKind::NativeProperty, t);
        }
        if self
            .native_has(native.to_string(), |i| i.methods.contains_key(name))
            .is_some()
        {
            return hit(
                HitKind::NativeMethod,
                DataType::builtin(VariantType::Callable, TypeSource::AnnotatedExplicit),
            );
        }
        if self
            .native_has(native.to_string(), |i| i.signals.contains(name))
            .is_some()
        {
            return hit(
                HitKind::NativeSignal,
                DataType::builtin(VariantType::Signal, TypeSource::AnnotatedExplicit),
            );
        }
        if self
            .native_has(native.to_string(), |i| i.enums.contains(name))
            .is_some()
        {
            return hit(
                HitKind::NativeConstant,
                self.native_enum_type(name, native, true),
            );
        }
        if let Some(owner) = self.native_has(native.to_string(), |i| {
            i.constants.contains_key(name) || i.enum_values.contains(name)
        }) {
            let info = &self.e.classes[&owner];
            let in_enum = info
                .enum_members
                .iter()
                .find_map(|(e, vals)| vals.iter().find(|(n, _)| n == name).map(|(_, v)| (e, *v)));
            let (datatype, value) = match (in_enum, info.constants.get(name)) {
                (Some((e, v)), _) => (self.native_enum_type(e, &owner, false), v),
                (None, Some(&v)) => (
                    DataType::builtin(VariantType::Int, TypeSource::AnnotatedExplicit),
                    v,
                ),
                (None, None) => (DataType::unknown(), 0),
            };
            if datatype.unknown {
                let mut t = DataType::unknown();
                t.is_constant = true;
                return hit(HitKind::NativeConstant, t);
            }
            return Lookup::Found(Box::new(Hit {
                kind: HitKind::NativeConstant,
                datatype,
                value: Some(Variant::Int(value)),
                is_static: false,
                local_node: None,
                script_value: None,
                nil_value: false,
                external: None,
            }));
        }
        Lookup::NotFound
    }

    /// The instance type of the current class (`self`).
    fn current_class_instance_type(&mut self) -> DataType {
        match self.current_class {
            Some(c) => Self::type_from_metatype(&self.class_meta_type(c)),
            None => DataType::unknown(),
        }
    }

    /// A native class's member, walking up its parents.
    fn native_has(
        &self,
        mut class: String,
        f: impl Fn(&crate::engine::NativeClass) -> bool,
    ) -> Option<String> {
        while let Some(info) = self.e.classes.get(&class) {
            if f(info) {
                return Some(class);
            }
            if info.inherits.is_empty() {
                break;
            }
            class = info.inherits.clone();
        }
        None
    }

    /// A type named in the engine data ("int", "Node", "enum::...").
    fn type_from_engine(&self, name: &str) -> DataType {
        if let Some(t) = VariantType::from_name(name) {
            if t == VariantType::Nil {
                return DataType::unknown();
            }
            return DataType::builtin(t, TypeSource::AnnotatedExplicit);
        }
        if name == "Object" || self.e.class_exists(name) {
            return DataType::native(name, TypeSource::AnnotatedExplicit);
        }
        DataType::unknown()
    }

    // ---- classes ----

    fn resolve_class(&mut self, class: NodeId) {
        let prev_class = self.current_class.replace(class);
        let prev_function = self.current_function.take();

        self.resolve_class_inheritance(class);
        self.resolve_external_base(class, false);

        let members = self.p.tree.class(class).members.clone();
        for m in &members {
            if matches!(
                m.kind,
                MemberKind::Function
                    | MemberKind::Variable
                    | MemberKind::Constant
                    | MemberKind::Signal
            ) {
                for ann in self.node(m.node).annotations.clone() {
                    self.p.apply_annotation(ann, Some(m.node));
                }
            }
        }
        for m in &members {
            let origin = match m.kind {
                MemberKind::Variable
                | MemberKind::Constant
                | MemberKind::Signal
                | MemberKind::Enum => Some(m.node),
                // An inner class's type is set when inheritance is resolved,
                // before its member is: Godot's check never runs for it.
                MemberKind::EnumValue => m
                    .enum_value
                    .as_ref()
                    .and_then(|v| v.custom_value.or(v.parent_enum)),
                _ => None,
            };
            if let Some(origin) = origin {
                self.check_class_member_name_conflict(class, &m.name, origin);
            }
        }
        for m in &members {
            match m.kind {
                MemberKind::Variable | MemberKind::Constant => self.resolve_member(m.node),
                MemberKind::Function => self.resolve_function_signature(m.node),
                MemberKind::Signal => self.resolve_signal_parameters(m.node),
                MemberKind::Enum => self.resolve_enum(m.node),
                MemberKind::EnumValue => {
                    if let Some(e) = m.enum_value.as_ref().and_then(|v| v.parent_enum) {
                        self.resolve_enum(e);
                    }
                }
                _ => {}
            }
        }
        // Godot resolves every interface before any body: inner classes'
        // bases included.
        self.resolve_inner_external_bases(class);
        self.resolve_external_base(class, true);
        let body_errors = self.p.errors.len();
        for m in &members {
            match m.kind {
                MemberKind::Function => self.resolve_function_body(m.node),
                MemberKind::Variable => {
                    let (setter, getter, style) = match &self.node(m.node).kind {
                        Kind::Variable {
                            setter,
                            getter,
                            property,
                            ..
                        } => (*setter, *getter, *property),
                        _ => (None, None, PropertyStyle::None),
                    };
                    if style == PropertyStyle::Inline {
                        // Inline accessors take the property's type and get
                        // no signature check.
                        let member_type = self.dt(m.node);
                        for f in [getter, setter].into_iter().flatten() {
                            if !matches!(self.node(f).kind, Kind::Function(_)) {
                                continue;
                            }
                            self.p.tree.function_mut(f).resolved_signature = true;
                            if Some(f) == getter {
                                self.set_dt(f, member_type.clone());
                            } else if let Some(param) =
                                self.p.tree.function(f).parameters.first().copied()
                            {
                                self.set_dt(param, member_type.clone());
                            }
                            self.resolve_function_body(f);
                        }
                    }
                }
                _ => {}
            }
        }
        if self.p.errors.len() > body_errors {
            self.p.failing_bodies.insert(class);
        }
        for m in &members {
            if m.kind == MemberKind::Class {
                self.resolve_class(m.node);
            }
        }
        // Unused variables and signals (`resolve_class_body`).
        for m in &members {
            match &self.node(m.node).kind {
                Kind::Variable {
                    a,
                    property,
                    setter,
                    getter,
                    ..
                } => {
                    let unused = (a.usages == 0 && m.name.starts_with('_')).then_some(a.identifier);
                    let accessors = (*property == PropertyStyle::SetGet
                        && !self.p.has_syntax_errors)
                        .then_some((*setter, *getter));
                    if let Some(id) = unused {
                        self.warn(id, "UNUSED_PRIVATE_CLASS_VARIABLE", vec![m.name.clone()]);
                    }
                    if let Some((setter, getter)) = accessors {
                        self.check_property_accessors(class, m.node, setter, getter);
                    }
                }
                Kind::Signal {
                    identifier, usages, ..
                } if *usages == 0 => {
                    let id = *identifier;
                    self.warn(id, "UNUSED_SIGNAL", vec![m.name.clone()]);
                }
                _ => {}
            }
        }
        self.check_abstract_implementation(class);

        self.current_class = prev_class;
        self.current_function = prev_function;
    }

    /// `resolve_class_body`: the types of the functions a property names
    /// with `set = f, get = g`.
    fn check_property_accessors(
        &mut self,
        class: NodeId,
        variable: NodeId,
        setter: Option<NodeId>,
        getter: Option<NodeId>,
    ) {
        let var_type = self.dt(variable);
        if var_type.unknown || !Self::checkable(&var_type) {
            return;
        }
        let function_named = |this: &Self, id: NodeId| {
            let name = this.name(id);
            let f = this
                .p
                .tree
                .class(class)
                .get_member(&name)
                .filter(|m| m.kind == MemberKind::Function)
                .map(|m| m.node);
            (name, f)
        };
        let mut valid_getter = None;
        if let Some(g) = getter {
            match function_named(self, g) {
                (name, None) => self.push_error(format!("Getter \"{name}\" not found."), variable),
                (name, Some(f)) => {
                    let fd = self.p.tree.function(f);
                    let has_params = !fd.parameters.is_empty();
                    let ret = if fd.return_type.is_some() {
                        let mut t = self.dt(f);
                        t.is_meta_type = false;
                        Some(t)
                    } else if self.rules().untyped_getter_is_hard {
                        // 4.8 takes the type of an untyped getter as a hard
                        // type (`as_hard_type`): an inferred one is Variant.
                        None
                    } else {
                        fd.body.and_then(|b| self.inferred_suite_type(b))
                    };
                    match ret {
                        Some(t) if t.unknown || !Self::checkable(&t) => {}
                        _ if has_params => self.push_error(
                            format!("Function \"{name}\" cannot be used as getter because of its signature."),
                            variable,
                        ),
                        // No return type nor typed return: Variant, accepted.
                        None => valid_getter = Some(DataType::variant()),
                        Some(t) if t.has_no_type() => self.push_error(
                            format!("Function \"{name}\" cannot be used as getter because of its signature."),
                            variable,
                        ),
                        Some(t) if !self.is_type_compatible(&var_type, &t, true) => self.push_error(
                            format!("Function with return type \"{t}\" cannot be used as getter for a property of type \"{var_type}\"."),
                            variable,
                        ),
                        Some(t) => {
                            if var_type.builtin_type == VariantType::Int
                                && t.builtin_type == VariantType::Float
                            {
                                self.warn(variable, "NARROWING_CONVERSION", vec![]);
                            }
                            valid_getter = Some(t);
                        }
                    }
                }
            }
        }
        let mut valid_setter = None;
        if let Some(st) = setter {
            match function_named(self, st) {
                (name, None) => self.push_error(format!("Setter \"{name}\" not found."), variable),
                (name, Some(f)) => {
                    let params = self.p.tree.function(f).parameters.clone();
                    if params.len() != 1 {
                        self.push_error(
                            format!("Function \"{name}\" cannot be used as setter because of its signature."),
                            variable,
                        );
                    } else {
                        let pt = self.dt(params[0]);
                        if pt.unknown || !Self::checkable(&pt) {
                        } else if !self.is_type_compatible(&var_type, &pt, true) {
                            self.push_error(
                                format!("Function with argument type \"{pt}\" cannot be used as setter for a property of type \"{var_type}\"."),
                                variable,
                            );
                        } else {
                            if var_type.builtin_type == VariantType::Float
                                && pt.builtin_type == VariantType::Int
                            {
                                self.warn(variable, "NARROWING_CONVERSION", vec![]);
                            }
                            valid_setter = Some(pt);
                        }
                    }
                }
            }
        }
        if var_type.is_variant()
            && let (Some(g), Some(st)) = (valid_getter, valid_setter)
            && !self.is_type_compatible(&g, &st, true)
        {
            self.push_error(
                format!(
                    "Getter with type \"{g}\" cannot be used along with setter of type \"{st}\"."
                ),
                variable,
            );
        }
    }

    /// The type Godot infers for a function body without a return type
    /// (`decide_suite_type`): that of the last `return`, `if`, `for` or
    /// `while`, an `if` or loop having its block's (checked against Godot
    /// 4.7.2). `None` when it has none; an unknown type when the port can't
    /// tell.
    fn inferred_suite_type(&self, suite: NodeId) -> Option<DataType> {
        let Kind::Suite(data) = &self.node(suite).kind else {
            return Some(DataType::unknown());
        };
        let mut result = None;
        for &stmt in &data.statements {
            result = match &self.node(stmt).kind {
                Kind::Return { value: None, .. } => Some(DataType::builtin(
                    VariantType::Nil,
                    TypeSource::AnnotatedExplicit,
                )),
                Kind::Return { value: Some(v), .. } => {
                    Some(self.dt(*v)).filter(|t| t.is_set() || t.unknown)
                }
                Kind::If { true_block, .. } => true_block.and_then(|b| self.inferred_suite_type(b)),
                Kind::For { loop_body, .. } | Kind::While { loop_body, .. } => {
                    loop_body.and_then(|b| self.inferred_suite_type(b))
                }
                Kind::Match { .. } => Some(DataType::unknown()),
                _ => continue,
            };
        }
        result.map(|mut t| {
            if !t.unknown {
                t.type_source = TypeSource::Inferred;
            }
            t
        })
    }

    /// The end of `resolve_class_interface`: a class that isn't abstract
    /// must not have abstract methods, nor leave one of its abstract bases'
    /// unimplemented.
    fn check_abstract_implementation(&mut self, class: NodeId) {
        if self.p.has_syntax_errors || self.p.tree.class(class).is_abstract {
            return;
        }
        let display_name = |tree: &Tree, c: NodeId| {
            let data = tree.class(c);
            match data.identifier {
                Some(i) => tree.name_of(i).to_string(),
                None => data.fqcn.rsplit('/').next().unwrap_or_default().to_string(),
            }
        };
        let class_name = display_name(&self.p.tree, class);
        let mut implemented: HashSet<String> = HashSet::new();
        let mut current = Some(ClassRef {
            script: None,
            id: class,
        });
        while let Some(c) = current {
            let is_self = c.script.is_none() && c.id == class;
            let tree = self.tree_of(&c);
            let data = tree.class(c.id);
            let class_abstract = data.is_abstract
                || tree[c.id]
                    .annotations
                    .iter()
                    .any(|&a| matches!(&tree[a].kind, Kind::Annotation { name, .. } if name == "@abstract"));
            if !is_self && !class_abstract {
                break;
            }
            for m in &data.members {
                if m.kind != MemberKind::Function {
                    continue;
                }
                let Kind::Function(f) = &tree[m.node].kind else {
                    continue;
                };
                let is_abstract = f.is_abstract
                    || !f.is_static
                        && tree[m.node].annotations.iter().any(|&a| {
                            matches!(&tree[a].kind, Kind::Annotation { name, .. } if name == "@abstract")
                        });
                if !is_abstract {
                    implemented.insert(m.name.clone());
                    continue;
                }
                let msg = if is_self {
                    format!(
                        "Class \"{class_name}\" is not abstract but contains abstract methods. Mark the class as \"@abstract\" or remove \"@abstract\" from all methods in this class."
                    )
                } else if !implemented.contains(&m.name) {
                    let base_name = display_name(tree, c.id);
                    format!(
                        "Class \"{class_name}\" must implement \"{base_name}.{}()\" and other inherited abstract methods or be marked as \"@abstract\".",
                        m.name
                    )
                } else {
                    continue;
                };
                self.push_error(msg, class);
                return;
            }
            let base = data.base_type.clone();
            current = if base.unknown {
                None
            } else {
                self.class_ref(&base)
            };
        }
    }

    /// `make_class_enum_type`, for an enum of a class of this script.
    fn class_enum_type(&self, enum_name: &str, class: NodeId, meta: bool) -> DataType {
        let fqcn = &self.p.tree.class(class).fqcn;
        DataType {
            kind: TypeKind::Enum,
            type_source: TypeSource::AnnotatedExplicit,
            builtin_type: if meta {
                VariantType::Dictionary
            } else {
                VariantType::Int
            },
            enum_type: enum_name.to_string(),
            is_constant: true,
            is_meta_type: meta,
            native_type: if fqcn.is_empty() {
                enum_name.to_string()
            } else {
                format!("{fqcn}.{enum_name}")
            },
            class_type: Some(class),
            script_path: self.p.script_path.clone(),
            ..Default::default()
        }
    }

    /// `resolve_class_member` for an enum (named, or the values of an
    /// unnamed one): its values, and its meta type on the enum node. An
    /// enum with a value the port can't compute is an unknown type.
    fn resolve_enum(&mut self, enum_node: NodeId) {
        if self.resolved.contains(&enum_node) || self.resolving.contains(&enum_node) {
            return;
        }
        let Kind::Enum { identifier, values } = self.node(enum_node).kind.clone() else {
            return;
        };
        self.resolving.insert(enum_node);
        let owner = match identifier {
            Some(_) => self.owner_class.get(&enum_node).copied(),
            None => values
                .first()
                .and_then(|v| self.owner_class.get(&v.identifier).copied()),
        };
        let Some(class) = owner.or(self.current_class) else {
            self.resolving.remove(&enum_node);
            return;
        };
        let prev_class = self.current_class.replace(class);
        let prev_function = self.current_function.take();
        let prev_static = std::mem::replace(&mut self.static_context, false);
        let prev_enum = self.current_enum.replace(enum_node);
        let prev_index = self.current_enum_index;
        let enum_name = match identifier {
            Some(i) => self.name(i),
            None => UNNAMED_ENUM.to_string(),
        };
        let mut enum_type = self.class_enum_type(&enum_name, class, true);
        let mut known = true;
        let mut previous: Option<i64> = None;
        for (j, element) in values.iter().enumerate() {
            self.current_enum_index = j;
            let value = match element.custom_value {
                Some(cv) => {
                    self.resolving_enum_values
                        .insert((enum_node, element.index));
                    self.reduce_expression(cv, false);
                    self.resolving_enum_values
                        .remove(&(enum_node, element.index));
                    let t = self.dt(cv);
                    if !self.node(cv).is_constant {
                        if !t.unknown && !self.enum_refs.contains(&cv) {
                            self.push_error("Enum values must be constant.", cv);
                        }
                        None
                    } else {
                        match self.node(cv).reduced_value {
                            Variant::Int(i) => Some(i),
                            _ => {
                                self.push_error("Enum values must be integers.", cv);
                                None
                            }
                        }
                    }
                }
                None => match (j, previous) {
                    (0, _) => Some(0),
                    (_, Some(p)) => Some(p.wrapping_add(1)),
                    (_, None) => None,
                },
            };
            previous = value;
            match value {
                Some(v) => {
                    if let Kind::Enum { values, .. } = &mut self.p.tree[enum_node].kind {
                        values[j].value = v;
                        values[j].resolved = true;
                    }
                    let name = self.name(element.identifier);
                    enum_type.enum_values.push((name, v));
                }
                None => known = false,
            }
        }
        if !known {
            enum_type = DataType::unknown();
            enum_type.is_constant = true;
        }
        self.set_dt(enum_node, enum_type);
        self.current_enum = prev_enum;
        self.current_enum_index = prev_index;
        self.static_context = prev_static;
        self.current_class = prev_class;
        self.current_function = prev_function;
        self.resolving.remove(&enum_node);
        self.resolved.insert(enum_node);
    }

    /// Resolves a member variable or constant, on first use or in order.
    fn resolve_member(&mut self, node: NodeId) {
        let tracked = self.begin_member_resolution(node, self.resolved.contains(&node));
        self.resolve_member_inner(node);
        if tracked {
            self.end_member_resolution();
        }
    }

    /// Notes the class member `node` reached from the member being resolved,
    /// and starts tracking its own resolution unless it is resolved (or
    /// being resolved) already. Returns whether it started.
    fn begin_member_resolution(&mut self, node: NodeId, resolved: bool) -> bool {
        if !self.owner_class.contains_key(&node) {
            return false;
        }
        if let Some(&(top, _)) = self.member_stack.last()
            && top != node
        {
            self.p
                .member_deps
                .entry(top)
                .or_default()
                .push((None, node));
        }
        if resolved || self.resolving.contains(&node) {
            return false;
        }
        self.member_stack.push((node, self.p.errors.len()));
        true
    }

    fn end_member_resolution(&mut self) {
        if let Some((node, errors)) = self.member_stack.pop()
            && self.p.errors.len() > errors
        {
            self.p.failing_members.insert(node);
        }
    }

    /// `resolve_class_member` on a member of another script, which Godot
    /// resolves in that script's parser, shared for the whole analysis: the
    /// first time, an error there is reported here too.
    fn external_member(
        &mut self,
        script: &Rc<ParsedScript>,
        member: NodeId,
        name: &str,
        source: NodeId,
    ) {
        let path = script.script_path.clone();
        if let Some(&(top, _)) = self.member_stack.last() {
            self.p
                .member_deps
                .entry(top)
                .or_default()
                .push((Some(path.clone()), member));
        }
        if self.external_resolved.contains(&(path.clone(), member)) {
            return;
        }
        let fails = self.member_fails(script, member, &mut HashSet::new());
        self.mark_external_resolved(script, member);
        if fails {
            self.push_error(
                format!("Could not resolve external class member \"{name}\"."),
                source,
            );
        }
    }

    /// `resolve_class_interface`, then `resolve_class_body`, on a base of
    /// `class` in another script: Godot resolves it in that script's shared
    /// parser, and reports here when that pushes errors there.
    fn resolve_external_base(&mut self, class: NodeId, body: bool) {
        let base = self.p.tree.class(class).base_type.clone();
        let Some(ClassRef {
            script: Some(script),
            id,
        }) = self.class_ref(&base)
        else {
            return;
        };
        let fails = if body {
            self.external_body_fails(&script, id)
        } else {
            self.external_interface_fails(&script, id)
        };
        if fails {
            let fqcn = script.tree.class(id).fqcn.clone();
            self.push_error(format!("Could not resolve class \"{fqcn}\"."), class);
        }
    }

    /// `resolve_class_member` on a signal: its parameters' types.
    fn resolve_signal_parameters(&mut self, signal: NodeId) {
        let Kind::Signal { parameters, .. } = &self.node(signal).kind else {
            return;
        };
        for param in parameters.clone() {
            if let Some(spec) = self.assignable(param).and_then(|a| a.datatype_specifier) {
                let t = self.resolve_datatype(spec);
                self.set_dt(param, Self::type_from_metatype(&t));
            } else if let Some(a) = self.assignable(param) {
                let name = self.name(a.identifier);
                self.warn(param, "UNTYPED_DECLARATION", vec!["Parameter".into(), name]);
            }
        }
    }

    fn resolve_inner_external_bases(&mut self, class: NodeId) {
        let members = self.p.tree.class(class).members.clone();
        for m in members {
            if m.kind == MemberKind::Class {
                self.resolve_external_base(m.node, false);
                self.resolve_inner_external_bases(m.node);
            }
        }
    }

    /// Resolves the interface of `class` of `script` (its base's first),
    /// unless done already: whether that pushes errors.
    fn external_interface_fails(&mut self, script: &Rc<ParsedScript>, class: NodeId) -> bool {
        if !self
            .external_interfaces
            .insert((script.script_path.clone(), class))
        {
            return false;
        }
        let data = script.tree.class(class);
        let mut fails = match self.class_ref(&data.base_type) {
            Some(ClassRef {
                script: Some(base_script),
                id,
            }) => self.external_interface_fails(&base_script, id),
            _ => false,
        };
        for m in &data.members {
            if !matches!(
                m.kind,
                MemberKind::Variable | MemberKind::Constant | MemberKind::Function
            ) {
                continue;
            }
            let key = (script.script_path.clone(), m.node);
            if !self.external_resolved.contains(&key)
                && self.member_fails(script, m.node, &mut HashSet::new())
            {
                fails = true;
            }
            self.mark_external_resolved(script, m.node);
        }
        fails
    }

    /// Resolves the function bodies of `class` of `script` (its base's
    /// first), unless done already: whether that pushes errors.
    fn external_body_fails(&mut self, script: &Rc<ParsedScript>, class: NodeId) -> bool {
        if !self
            .external_bodies
            .insert((script.script_path.clone(), class))
        {
            return false;
        }
        let base = script.tree.class(class).base_type.clone();
        let base_fails = match self.class_ref(&base) {
            Some(ClassRef {
                script: Some(base_script),
                id,
            }) => self.external_body_fails(&base_script, id),
            _ => false,
        };
        base_fails || script.failing_bodies.contains(&class)
    }

    /// Whether resolving `member` of `script` from scratch pushes errors.
    fn member_fails(
        &self,
        script: &ParsedScript,
        member: NodeId,
        visited: &mut HashSet<(String, NodeId)>,
    ) -> bool {
        let key = (script.script_path.clone(), member);
        if self.external_resolved.contains(&key) || !visited.insert(key) {
            return false;
        }
        if script.failing_members.contains(&member) {
            return true;
        }
        let Some(deps) = script.member_deps.get(&member) else {
            return false;
        };
        deps.iter().any(|(path, dep)| match path {
            None => self.member_fails(script, *dep, visited),
            Some(path) => self
                .project
                .and_then(|p| p.analyzed(path))
                .is_some_and(|other| self.member_fails(&other, *dep, visited)),
        })
    }

    /// Marks `member` and what its resolution reaches as resolved.
    fn mark_external_resolved(&mut self, script: &ParsedScript, member: NodeId) {
        if !self
            .external_resolved
            .insert((script.script_path.clone(), member))
        {
            return;
        }
        let deps = script.member_deps.get(&member).cloned().unwrap_or_default();
        for (path, dep) in deps {
            match path {
                None => self.mark_external_resolved(script, dep),
                Some(path) => {
                    if let Some(other) = self.project.and_then(|p| p.analyzed(&path)) {
                        self.mark_external_resolved(&other, dep);
                    }
                }
            }
        }
    }

    fn resolve_member_inner(&mut self, node: NodeId) {
        if self.resolved.contains(&node) {
            return;
        }
        if self.resolving.contains(&node) {
            // Cyclic reference: the member's type is not set yet. In a
            // lambda's body, which Godot resolves later, there is none.
            let in_lambda = self.from_lambda_body || self.in_lambda_body();
            if let Some(source) = self.member_source.filter(|_| !in_lambda) {
                let name = self.name(self.assignable(node).unwrap().identifier);
                self.push_error(
                    format!("Could not resolve member \"{name}\": Cyclic reference."),
                    source,
                );
                self.set_dt(
                    node,
                    DataType {
                        kind: TypeKind::Resolving,
                        ..Default::default()
                    },
                );
            } else {
                self.set_dt(node, DataType::unknown());
            }
            return;
        }
        self.resolving.insert(node);
        let prev_source = self.member_source.take();
        let prev_from_lambda = self.from_lambda_body;
        self.from_lambda_body |= self.in_lambda_body();
        let owner = self.owner_class.get(&node).copied();
        let new_class = owner.or(self.current_class);
        let prev_class = std::mem::replace(&mut self.current_class, new_class);
        let prev_function = self.current_function.take();
        let is_static = matches!(
            self.node(node).kind,
            Kind::Variable {
                is_static: true,
                ..
            }
        );
        let prev_static = std::mem::replace(&mut self.static_context, is_static);
        let is_constant = matches!(self.node(node).kind, Kind::Constant(_));
        let identifier = self.assignable(node).unwrap().identifier;
        if is_constant {
            self.resolve_assignable(node, "constant");
            self.is_shadowing(identifier, "constant", false);
        } else {
            self.resolve_assignable(node, "variable");
            self.is_shadowing(identifier, "variable", false);
            if owner.is_some() {
                self.apply_variable_annotations(node);
            }
        }
        self.static_context = prev_static;
        self.current_class = prev_class;
        self.current_function = prev_function;
        self.member_source = prev_source;
        self.from_lambda_body = prev_from_lambda;
        self.resolving.remove(&node);
        self.resolved.insert(node);
    }

    /// Whether the code being analyzed is a lambda's body.
    /// The script still being analyzed (a dependency cycle) that `expr`
    /// names: its preload, a constant holding it, or its `class_name`.
    fn script_in_progress(&self, expr: NodeId, depth: u32) -> Option<String> {
        let project = self.project?;
        let path = match &self.node(expr).kind {
            Kind::Preload { resolved_path, .. } => resolved_path.clone(),
            Kind::Identifier {
                name, source_node, ..
            } => {
                let member = self
                    .p
                    .head
                    .and_then(|head| self.p.tree.class(head).get_member(name));
                if source_node.is_none() && member.is_some_and(|m| m.kind != MemberKind::Constant) {
                    return None;
                }
                let constant = source_node.or(member.map(|m| m.node));
                match constant.and_then(|c| self.assignable(c)) {
                    Some(a) if matches!(self.node(constant?).kind, Kind::Constant(_)) => {
                        return self.script_in_progress(a.initializer?, depth.checked_sub(1)?);
                    }
                    Some(_) => return None,
                    None => project.class_path(name)?.to_string(),
                }
            }
            _ => return None,
        };
        project.is_in_progress(&path).then_some(path)
    }

    /// A member of `path`, a script still being analyzed, is reached: Godot
    /// would resolve it from here, and if it is resolving there, it reports
    /// a cyclic reference in this script. Remember it for the members of
    /// the main class being resolved, so that script can tell
    /// ("Could not resolve external class member", `check_external_wait`).
    fn wait_on_external(&mut self, path: &str, member: &str) {
        if self.in_lambda_body() || self.from_lambda_body || path == self.p.script_path {
            return;
        }
        let Some(head) = self.p.head else { return };
        let names: Vec<String> = self
            .p
            .tree
            .class(head)
            .members
            .iter()
            .filter(|m| self.resolving.contains(&m.node))
            .map(|m| m.name.clone())
            .collect();
        for name in names {
            let waits = self.p.external_waits.entry(name).or_default();
            let wait = (path.to_string(), member.to_string());
            if !waits.contains(&wait) {
                waits.push(wait);
            }
        }
    }

    /// `resolve_class_member` on a member of another script's main class:
    /// if resolving it there reaches a member of this script that is
    /// resolving now, Godot's other analyzer reports a cyclic reference,
    /// and this one that the member could not be resolved (once).
    fn check_external_wait(&mut self, c: &ClassRef, member: &str, source: NodeId) {
        let Some(script) = &c.script else { return };
        if script.head != Some(c.id) {
            return;
        }
        let Some(waits) = script.external_waits.get(member) else {
            return;
        };
        let Some(head) = self.p.head else { return };
        let own = &self.p.script_path;
        let data = self.p.tree.class(head);
        let cyclic = waits.iter().any(|(path, name)| {
            path == own
                && data
                    .get_member(name)
                    .is_some_and(|m| self.resolving.contains(&m.node))
        });
        let key = (script.script_path.clone(), member.to_string());
        if cyclic && self.external_failed.insert(key) {
            self.push_error(
                format!("Could not resolve external class member \"{member}\"."),
                source,
            );
        }
    }

    fn in_lambda_body(&self) -> bool {
        self.lambda_body_depth > 0
    }

    /// `check_class_member_name_conflict`, for the members that are not
    /// functions: a member of a base script, then of the native base, a
    /// native class or a built-in type of the same name.
    fn check_class_member_name_conflict(&mut self, class: NodeId, name: &str, origin: NodeId) {
        if self.p.has_syntax_errors {
            return;
        }
        let mut base = self.p.tree.class(class).base_type.clone();
        while base.kind == TypeKind::Class {
            if base.unknown {
                return;
            }
            let Some(r) = self.class_ref(&base) else {
                return;
            };
            let data = self.class_data_of(&r);
            if let Some(m) = data.get_member(name)
                && matches!(
                    m.kind,
                    MemberKind::Variable
                        | MemberKind::Constant
                        | MemberKind::Enum
                        | MemberKind::EnumValue
                        | MemberKind::Class
                        | MemberKind::Signal
                        | MemberKind::Function
                )
            {
                let parent = match data.identifier {
                    Some(i) => self.tree_of(&r).name_of(i).to_string(),
                    None => data.fqcn.clone(),
                };
                self.push_error(
                    format!("The member \"{name}\" already exists in parent class {parent}."),
                    origin,
                );
                return;
            }
            base = data.base_type.clone();
        }
        if base.unknown || base.kind != TypeKind::Native || base.native_type.is_empty() {
            return;
        }
        let native = base.native_type.clone();
        let in_native = name == "script"
            || self
                .native_has(native.clone(), |i| {
                    i.signals.contains(name)
                        || i.properties.contains_key(name)
                        || i.constants.contains_key(name)
                        || i.enum_values.contains(name)
                })
                .is_some();
        if in_native {
            self.push_error(
                format!("Member \"{name}\" redefined (original in native class '{native}')"),
                origin,
            );
        } else if self.e.class_exists(name) {
            self.push_error(
                format!("The member \"{name}\" shadows a native class."),
                origin,
            );
        } else if VariantType::from_name(name).is_some_and(|t| t != VariantType::Nil) {
            self.push_error(
                format!("The member \"{name}\" cannot have the same name as a builtin type."),
                origin,
            );
        }
    }

    /// The annotations of a class variable, as `resolve_class_member` applies
    /// them once the variable is resolved: `resolve_annotation`, then the
    /// parser's `onready_annotation`, `export_annotations`,
    /// `export_storage_annotation`, `export_custom_annotation` and
    /// `export_tool_button_annotation`; then the `ONREADY_WITH_EXPORT` and
    /// `GET_NODE_DEFAULT_WITHOUT_ONREADY` warnings.
    fn apply_variable_annotations(&mut self, var: NodeId) {
        let Some(class) = self.current_class else {
            return;
        };
        // Recovery from a syntax error may attach an annotation, or a stray
        // `static`, to the wrong variable.
        if self.p.has_syntax_errors {
            return;
        }
        for ann in self.node(var).annotations.clone() {
            let Kind::Annotation { name, arguments } = self.node(ann).kind.clone() else {
                continue;
            };
            if name == "@warning_ignore" || !name.starts_with("@export") && name != "@onready" {
                continue;
            }
            if !self.resolve_annotation(&name, &arguments) {
                continue;
            }
            self.apply_variable_annotation(&name, ann, &arguments, var, class);
        }

        let Kind::Variable {
            exported,
            onready,
            is_static,
            ..
        } = self.node(var).kind
        else {
            return;
        };
        if exported && onready {
            self.warn(var, "ONREADY_WITH_EXPORT", vec![]);
        }
        let Some(mut expr) = self.assignable(var).and_then(|a| a.initializer) else {
            return;
        };
        if is_static || onready {
            return;
        }
        if let Kind::Cast {
            operand: Some(operand),
            ..
        } = self.node(expr).kind
        {
            expr = operand;
        }
        let syntax = match &self.node(expr).kind {
            Kind::GetNode { use_dollar, .. } => Some(if *use_dollar { "$" } else { "%" }),
            Kind::Call {
                callee: Some(callee),
                function_name,
                ..
            } if function_name == "get_node" => match &self.node(*callee).kind {
                Kind::Identifier { .. } => Some("get_node()"),
                Kind::Subscript {
                    base: Some(base),
                    is_attribute: true,
                    ..
                } if matches!(self.node(*base).kind, Kind::SelfNode { .. }) => Some("get_node()"),
                _ => None,
            },
            _ => None,
        };
        if let Some(syntax) = syntax {
            self.warn(var, "GET_NODE_DEFAULT_WITHOUT_ONREADY", vec![syntax.into()]);
        }
    }

    /// `make_array_reduced_value` for an untyped array literal whose
    /// elements are constants (or such arrays).
    fn array_reduced_value(&self, expr: NodeId) -> Option<Variant> {
        if self.node(expr).is_constant {
            return Some(self.node(expr).reduced_value.clone());
        }
        if let Some(Some(v)) = self.null_object_operation(expr) {
            return Some(v);
        }
        let Kind::Array { elements } = &self.node(expr).kind else {
            return None;
        };
        if self.dt(expr).has_container_element_type(0) {
            return None;
        }
        let values = elements
            .iter()
            .map(|e| self.array_reduced_value(*e))
            .collect::<Option<Vec<_>>>()?;
        Some(Variant::Array(values))
    }

    /// `make_call_reduced_value` on a builtin constructor whose arguments
    /// all reduce: a constant Godot builds, though the port doesn't.
    fn reduced_construction(&self, expr: NodeId) -> bool {
        let Kind::Call {
            arguments,
            function_name,
            ..
        } = &self.node(expr).kind
        else {
            return false;
        };
        let t = self.dt(expr);
        t.kind == TypeKind::Builtin
            && !t.unknown
            && t.builtin_type.name() == function_name
            && arguments.iter().all(|&a| {
                self.array_reduced_value(a).is_some()
                    || self.opaque_constants.contains(&a)
                    || self.reduced_construction(a)
            })
    }

    /// Whether Godot 4.6 has `expr` constant when it reduces it: a
    /// constant, or a built-in constructor of such constants (an array
    /// literal is only constant later).
    fn folded_at_once(&self, expr: NodeId) -> bool {
        if self.node(expr).is_constant || self.opaque_constants.contains(&expr) {
            return true;
        }
        let Kind::Call {
            arguments,
            function_name,
            ..
        } = &self.node(expr).kind
        else {
            return false;
        };
        let t = self.dt(expr);
        t.kind == TypeKind::Builtin
            && !t.unknown
            && t.builtin_type.name() == function_name
            && arguments.iter().all(|&a| self.folded_at_once(a))
    }

    /// `make_binary_op_reduced_value` on a constant null object, which only
    /// compares with `null` or an object, or is tested as a boolean: `None` when `expr` isn't such an
    /// operation, `Some(None)` when Godot's evaluation fails.
    fn null_object_operation(&self, expr: NodeId) -> Option<Option<Variant>> {
        let Kind::BinaryOp {
            operation,
            left: Some(l),
            right: Some(r),
        } = self.node(expr).kind
        else {
            return None;
        };
        let lv = self.array_reduced_value(l)?;
        let Some(rv) = self.array_reduced_value(r) else {
            // A constant whose value the port doesn't hold (`Vector2(1, 2)`):
            // its type tells whether it can hold an object.
            let rt = self.dt(r);
            let opaque = self.node(r).is_constant
                || self.opaque_constants.contains(&r)
                || self.reduced_construction(r);
            let container = matches!(
                rt.builtin_type,
                VariantType::Array | VariantType::Dictionary
            );
            return (operation == BinaryOp::ContentTest
                && lv == Variant::NullObject
                && opaque
                && !rt.unknown
                && rt.kind == TypeKind::Builtin
                && !container)
                .then_some(None);
        };
        // Godot 4.6 folds the others at once (`reduce_binary_op`), or never.
        if self.rules().folds_null_object_operations
            || lv != Variant::NullObject && rv != Variant::NullObject
        {
            return None;
        }
        let nullish = |v: &Variant| matches!(v, Variant::Nil | Variant::NullObject);
        Some(match operation {
            BinaryOp::CompEqual if nullish(&lv) && nullish(&rv) => Some(Variant::Bool(true)),
            BinaryOp::CompNotEqual if nullish(&lv) && nullish(&rv) => Some(Variant::Bool(false)),
            BinaryOp::LogicAnd => Some(Variant::Bool(lv.booleanize() && rv.booleanize())),
            BinaryOp::LogicOr => Some(Variant::Bool(lv.booleanize() || rv.booleanize())),
            // An object is only looked for in an array (or a dictionary, whose
            // value the port doesn't hold), and contains nothing.
            BinaryOp::ContentTest => match &rv {
                Variant::Array(items) if lv == Variant::NullObject => {
                    Some(Variant::Bool(items.iter().any(nullish)))
                }
                _ => None,
            },
            _ => None,
        })
    }

    /// `resolve_annotation`, for the constant check only: an argument is
    /// reported as not constant only when it is a variable, the one case
    /// the port is sure of. Returns whether the annotation can be applied.
    fn resolve_annotation(&mut self, name: &str, arguments: &[NodeId]) -> bool {
        for (i, &arg) in arguments.iter().enumerate() {
            self.reduce_expression(arg, false);
            if self.node(arg).is_constant {
                continue;
            }
            let is_variable = self.surely_not_constant(arg);
            if is_variable {
                self.push_error(
                    format!(
                        "Argument {} of annotation \"{name}\" isn't a constant expression.",
                        i + 1
                    ),
                    arg,
                );
            }
            // Not reduced by the port: the annotation is not checked.
            return false;
        }
        true
    }

    /// Whether an expression the port didn't reduce is surely not constant:
    /// it reads a variable, a parameter or an iterator. Other expressions
    /// (calls, built-in constants) may be constant in Godot.
    fn surely_not_constant(&mut self, expr: NodeId) -> bool {
        if self.null_object_operation(expr) == Some(None) {
            return true;
        }
        let children: Vec<NodeId> = match self.node(expr).kind.clone() {
            Kind::Identifier { .. } if self.undeclared.contains(&expr) => return true,
            Kind::Identifier {
                source:
                    IdentifierSource::MemberVariable
                    | IdentifierSource::LocalVariable
                    | IdentifierSource::FunctionParameter
                    | IdentifierSource::LocalIterator
                    | IdentifierSource::LocalBind
                    | IdentifierSource::StaticVariable,
                ..
            } => return true,
            // Members are found at analysis, not at lowering.
            Kind::Identifier {
                name,
                source: IdentifierSource::Undefined,
                ..
            } => {
                let base = self.current_class_instance_type();
                return match self.lookup_in_class(&base, &name, false) {
                    Lookup::Found(hit) => matches!(
                        hit.kind,
                        HitKind::Member(MemberKind::Variable) | HitKind::NativeProperty
                    ),
                    _ => false,
                };
            }
            Kind::BinaryOp { left, right, .. } => {
                let operands: Vec<NodeId> = [left, right].into_iter().flatten().collect();
                // Godot 4.6 doesn't reduce an operation later: one on an
                // array or dictionary literal, not constant until then, stays
                // not constant.
                if !self.rules().reduces_container_operations_later
                    && operands.iter().any(|&o| {
                        matches!(
                            self.node(o).kind,
                            Kind::Array { .. } | Kind::Dictionary { .. }
                        )
                    })
                {
                    return true;
                }
                operands
            }
            // Constant only when its base and its index are.
            Kind::Subscript { base, index, .. } => [base, index].into_iter().flatten().collect(),
            Kind::UnaryOp { operand, .. } => operand.into_iter().collect(),
            Kind::TernaryOp {
                condition,
                true_expr,
                false_expr,
            } => [condition, true_expr, false_expr]
                .into_iter()
                .flatten()
                .collect(),
            _ => return false,
        };
        children.into_iter().any(|c| self.surely_not_constant(c))
    }

    /// `resolve_datatype`, where a type Godot doesn't find (an error was
    /// reported) is Godot's `bad_type`, a weak `Variant`, rather than unknown.
    fn resolve_datatype_or_bad(&mut self, type_node: NodeId) -> DataType {
        let errors = self.p.errors.len();
        let t = self.resolve_datatype(type_node);
        // `Array[Missing]` stays an `Array`: only its element type is lost.
        let is_container = matches!(&self.node(type_node).kind, Kind::Type { container_types, .. } if !container_types.is_empty());
        if t.unknown && !is_container && self.p.errors.len() > errors {
            DataType {
                kind: TypeKind::Variant,
                type_source: TypeSource::Inferred,
                ..Default::default()
            }
        } else {
            t
        }
    }

    /// Whether Godot gives `expr` only a weak `Variant` type, for sure: what
    /// is computed from a name that isn't declared. Each case was checked
    /// against Godot 4.7.2; `is`, `as`, array literals, constructors and
    /// utility functions give a type whatever their operands.
    fn surely_unset(&self, expr: NodeId) -> bool {
        match &self.node(expr).kind {
            Kind::Identifier { .. } => self.undeclared.contains(&expr),
            Kind::BinaryOp { left, right, .. } => [left, right]
                .into_iter()
                .flatten()
                .any(|o| self.surely_unset(*o)),
            Kind::UnaryOp { operand, .. } => operand.is_some_and(|o| self.surely_unset(o)),
            Kind::Subscript { base, .. } => base.is_some_and(|b| self.surely_unset(b)),
            Kind::Call {
                callee: Some(callee),
                ..
            } => matches!(
                &self.node(*callee).kind,
                Kind::Subscript { base: Some(b), is_attribute: true, .. } if self.surely_unset(*b)
            ),
            Kind::TernaryOp {
                true_expr,
                false_expr,
                ..
            } => [true_expr, false_expr]
                .into_iter()
                .flatten()
                .any(|o| self.surely_unset(*o)),
            _ => false,
        }
    }

    fn apply_variable_annotation(
        &mut self,
        name: &str,
        ann: NodeId,
        arguments: &[NodeId],
        var: NodeId,
        class: NodeId,
    ) {
        let Kind::Variable {
            exported,
            onready,
            is_static,
            ..
        } = self.node(var).kind
        else {
            return;
        };
        let class_native = {
            let dt = &self.node(class).datatype;
            (!dt.unknown && !dt.native_type.is_empty()).then(|| dt.native_type.clone())
        };
        let var_type = self.node(var).datatype.clone();
        let set_flag = |this: &mut Self, export: bool| {
            if let Kind::Variable {
                exported, onready, ..
            } = &mut this.p.tree[var].kind
            {
                if export {
                    *exported = true;
                } else {
                    *onready = true;
                }
            }
        };

        if name == "@onready" {
            if let Some(native) = &class_native
                && !self.e.is_parent_class(native, "Node")
            {
                self.push_error(
                    "\"@onready\" can only be used in classes that inherit \"Node\".",
                    ann,
                );
                return;
            }
            if is_static {
                self.push_error(
                    "\"@onready\" annotation cannot be applied to a static variable.",
                    ann,
                );
                return;
            }
            if onready {
                self.push_error(
                    "\"@onready\" annotation can only be used once per variable.",
                    ann,
                );
                return;
            }
            set_flag(self, false);
            return;
        }

        if name == "@export_tool_button" && !self.p.is_tool {
            self.push_error(
                "Tool buttons can only be used in tool scripts (add \"@tool\" to the top of the script).",
                ann,
            );
            return;
        }
        if is_static {
            self.push_error(
                format!("Annotation \"{name}\" cannot be applied to a static variable."),
                ann,
            );
            return;
        }
        if exported {
            self.push_error(
                format!(
                    "Annotation \"{name}\" cannot be used with another \"@export\" annotation."
                ),
                ann,
            );
            return;
        }
        if name == "@export_tool_button" {
            if !var_type.unknown
                && !var_type.is_variant()
                && var_type.is_hard_type()
                && (var_type.kind != TypeKind::Builtin
                    || var_type.builtin_type != VariantType::Callable)
            {
                self.push_error(
                    format!("\"@export_tool_button\" annotation requires a variable of type \"Callable\", but type \"{var_type}\" was given instead."),
                    ann,
                );
                return;
            }
            set_flag(self, true);
            return;
        }
        set_flag(self, true);
        if matches!(name, "@export_storage" | "@export_custom") {
            return;
        }
        let Some(t_type) = export_annotation_type(name) else {
            return;
        };
        // Argument checks (`@export_flags`, `@export_node_path`...) are
        // not ported.
        let _ = arguments;

        // The type checks, on the variable's type (or its initializer's,
        // for a Variant), the element type for arrays.
        let mut export_type = var_type.clone();
        if export_type.is_variant()
            && !export_type.unknown
            && let Some(init) = self.assignable(var).and_then(|a| a.initializer)
        {
            let init_type = self.node(init).datatype.clone();
            if init_type.is_set() {
                export_type = init_type;
                export_type.type_source = TypeSource::Inferred;
            }
        }
        if export_type.unknown {
            return;
        }
        let mut is_dict = false;
        if export_type.kind == TypeKind::Builtin
            && export_type.builtin_type == VariantType::Array
            && export_type.has_container_element_type(0)
        {
            export_type = export_type.get_container_element_type_or_variant(0);
        } else if export_type.kind == TypeKind::Builtin
            && let Some(element) = packed_element_type(export_type.builtin_type)
        {
            let source = var_type.type_source;
            export_type = DataType::builtin(element, source);
        } else if export_type.kind == TypeKind::Builtin
            && export_type.builtin_type == VariantType::Dictionary
            && !export_type.container_element_types.is_empty()
        {
            is_dict = true;
            export_type = export_type.get_container_element_type_or_variant(0);
        }
        if export_type.unknown {
            return;
        }

        let annotation_error = |expected: &[VariantType]| {
            format!(
                "\"{name}\" annotation requires a variable of type {}, but type \"{var_type}\" was given instead.",
                expected_export_types(expected)
            )
        };
        match name {
            "@export_multiline" => {
                if export_type.kind != TypeKind::Builtin
                    || !matches!(
                        export_type.builtin_type,
                        VariantType::String | VariantType::Dictionary
                    )
                {
                    let msg = annotation_error(&[VariantType::String, VariantType::Dictionary]);
                    self.push_error(msg, ann);
                }
            }
            "@export" => {
                // Only the node export check is ported here.
                let is_object = matches!(
                    export_type.kind,
                    TypeKind::Native | TypeKind::Script | TypeKind::Class
                );
                if !is_dict
                    && is_object
                    && !export_type.native_type.is_empty()
                    && !self.e.is_parent_class(&export_type.native_type, "Resource")
                    && self.e.is_parent_class(&export_type.native_type, "Node")
                {
                    let base = self.p.tree.class(class).base_type.clone();
                    if !base.unknown
                        && !base.native_type.is_empty()
                        && !self.e.is_parent_class(&base.native_type, "Node")
                    {
                        self.push_error(
                            format!("Node export is only supported in Node-derived classes, but the current class inherits \"{base}\"."),
                            ann,
                        );
                    }
                }
            }
            "@export_enum" => {
                // Godot 4.8 also takes a StringName.
                let string_name = self.rules().export_enum_takes_string_name;
                let enum_type = match export_type.builtin_type {
                    _ if export_type.kind != TypeKind::Builtin => VariantType::Int,
                    VariantType::String => VariantType::String,
                    VariantType::StringName if string_name => VariantType::StringName,
                    _ => VariantType::Int,
                };
                if !export_type.is_variant()
                    && (export_type.kind != TypeKind::Builtin
                        || export_type.builtin_type != enum_type)
                {
                    let msg = if string_name {
                        annotation_error(&[
                            VariantType::Int,
                            VariantType::String,
                            VariantType::StringName,
                        ])
                    } else {
                        annotation_error(&[VariantType::Int, VariantType::String])
                    };
                    self.push_error(msg, ann);
                }
            }
            _ => {
                if !export_type.is_variant()
                    && (export_type.kind != TypeKind::Builtin || export_type.builtin_type != t_type)
                    && !(t_type == VariantType::Float
                        && export_type.builtin_type == VariantType::Int)
                    && !(t_type == VariantType::Int
                        && export_type.builtin_type == VariantType::Float)
                {
                    let msg = annotation_error(&[t_type]);
                    self.push_error(msg, ann);
                }
            }
        }
    }

    // ---- types ----

    /// `resolve_datatype` for type specifiers, as an instance type (Godot's
    /// callers apply `type_from_metatype`). Returns an unknown type for what
    /// the port can't resolve yet (enums...).
    fn resolve_datatype(&mut self, type_node: NodeId) -> DataType {
        let (chain, containers) = match &self.node(type_node).kind {
            Kind::Type {
                type_chain,
                container_types,
            } => (type_chain.clone(), container_types.clone()),
            _ => return DataType::unknown(),
        };
        if chain.is_empty() {
            // `void`.
            let mut void = DataType::builtin(VariantType::Nil, TypeSource::AnnotatedExplicit);
            void.is_constant = true;
            return void;
        }
        let first = chain[0];
        let name = self.name(first);
        let local = match self.node(first).kind {
            Kind::Identifier { suite: Some(s), .. } => self.find_local(s, &name),
            _ => None,
        };
        let mut local_type = None;
        if let Some(local) = local {
            if local.kind != LocalKind::Constant {
                let what = match local.kind {
                    LocalKind::Parameter => "parameter",
                    LocalKind::Variable => "variable",
                    LocalKind::ForVariable => "for loop iterator",
                    LocalKind::PatternBind => "pattern bind",
                    LocalKind::Constant => "constant",
                };
                self.push_error(
                    format!("Local {what} \"{name}\" cannot be used as a type."),
                    first,
                );
                return DataType::unknown();
            }
            let t = self.dt(local.node);
            if t.unknown {
                return DataType::unknown();
            }
            if !t.is_set() {
                // It may be declared below.
                self.push_error(
                    format!("Local constant \"{name}\" is not resolved at this point."),
                    first,
                );
                return DataType::unknown();
            }
            // A constant holding a script, whatever its declared type.
            let script = self
                .assignable(local.node)
                .and_then(|a| a.initializer)
                .map(|i| self.dt(i))
                .filter(|i| i.unknown || (i.is_meta_type && i.kind == TypeKind::Class));
            if let Some(i) = script {
                if i.unknown {
                    return DataType::unknown();
                }
                local_type = Some(i);
            } else if !t.is_meta_type {
                self.push_error(
                    format!("Local constant \"{name}\" is not a valid type."),
                    first,
                );
                return DataType::unknown();
            } else {
                local_type = Some(t);
            }
        } else if !matches!(
            self.node(first).kind,
            Kind::Identifier {
                source: IdentifierSource::Undefined,
                ..
            }
        ) {
            return DataType::unknown();
        }
        let mut result = if let Some(t) = local_type {
            t
        } else if name == "Variant" {
            if chain.len() > 2 {
                self.push_error(
                    "Variant only contains enum types, which do not have nested types.",
                    chain[2],
                );
                return DataType::unknown();
            }
            if chain.len() == 2 {
                // A nested global enum (`Variant.Type`).
                let enum_name = self.name(chain[1]);
                let qualified = format!("Variant.{enum_name}");
                if self.e.global_enums.contains(&qualified) {
                    return self.enum_specifier_type(self.engine_enum_type(&qualified, true));
                }
                self.push_error(
                    format!("Name \"{enum_name}\" is not a nested type of \"Variant\"."),
                    chain[1],
                );
                return DataType::unknown();
            }
            DataType {
                kind: TypeKind::Variant,
                type_source: TypeSource::AnnotatedExplicit,
                ..Default::default()
            }
        } else if name == "void" {
            DataType::builtin(VariantType::Nil, TypeSource::AnnotatedExplicit)
        } else if let Some(t) = VariantType::from_name(&name) {
            if chain.len() > 2 {
                self.push_error(
                    "Built-in types only contain enum types, which do not have nested types.",
                    chain[2],
                );
                return DataType::unknown();
            }
            if chain.len() == 2 {
                let enum_name = self.name(chain[1]);
                let has_enum = self
                    .e
                    .builtins
                    .get(t.name())
                    .is_some_and(|b| b.enums.contains(&enum_name));
                if has_enum {
                    let e = self.engine_enum_type(&format!("{}.{enum_name}", t.name()), true);
                    return self.enum_specifier_type(e);
                }
                self.push_error(
                    format!("Name \"{enum_name}\" is not a nested type of \"{name}\"."),
                    chain[1],
                );
                return DataType::unknown();
            }
            DataType::builtin(t, TypeSource::AnnotatedExplicit)
        } else if name == "Object" || self.e.class_exists(&name) {
            DataType::native(&name, TypeSource::AnnotatedExplicit)
        } else if self.is_global_class(&name) {
            self.global_class_meta_type(&name)
        } else if self.is_autoload(&name) {
            match self.singleton_script(&name) {
                Some(path) => self.script_head_type(&path),
                None => return DataType::unknown(),
            }
        } else if self.native_enum_in_current_class(&name) {
            let native = self.dt(self.current_class.unwrap()).native_type;
            self.native_enum_type(&name, &native, true)
        } else if self.e.global_enums.contains(&name) {
            if chain.len() > 1 {
                self.push_error("Enums cannot contain nested types.", chain[1]);
                return DataType::unknown();
            }
            self.engine_enum_type(&name, true)
        } else {
            let Some(current) = self.current_class else {
                return DataType::unknown();
            };
            match self.lookup_scope_type(
                ClassRef {
                    script: None,
                    id: current,
                },
                &name,
                type_node,
            ) {
                Lookup::Found(hit) => match hit.kind {
                    HitKind::OwnClass | HitKind::Member(MemberKind::Class) => hit.datatype,
                    HitKind::Member(MemberKind::Enum) => hit.datatype,
                    HitKind::Member(MemberKind::Constant) if hit.datatype.is_meta_type => {
                        hit.datatype
                    }
                    HitKind::Member(MemberKind::Constant) if hit.script_value.is_some() => {
                        hit.script_value.unwrap()
                    }
                    HitKind::Member(MemberKind::Constant) if hit.datatype.unknown => {
                        return DataType::unknown();
                    }
                    HitKind::Member(k) => {
                        if hit.datatype.unknown && k == MemberKind::Constant {
                            return DataType::unknown();
                        }
                        let message = if self.rules().member_as_type_names_its_kind {
                            format!(
                                "\"{name}\" is a {}, so it can't be used as a type.",
                                crate::script::member_type_name(k)
                            )
                        } else {
                            format!(
                                "\"{name}\" is a {} but does not contain a type.",
                                crate::script::member_type_name(k)
                            )
                        };
                        self.push_error(message, type_node);
                        return DataType::unknown();
                    }
                    _ => return DataType::unknown(),
                },
                Lookup::Unknown => return DataType::unknown(),
                Lookup::NotFound => {
                    self.push_error(
                        format!("Could not find type \"{name}\" in the current scope."),
                        type_node,
                    );
                    return DataType::unknown();
                }
            }
        };
        if result.unknown {
            return DataType::unknown();
        }
        if chain.len() > 1 {
            match result.kind {
                TypeKind::Class => {
                    for &link in &chain[1..] {
                        let link_name = self.name(link);
                        let base = result.clone();
                        match self.lookup_in_class(&base, &link_name, true) {
                            Lookup::Found(hit) => {
                                // 4.8 also wants a constant: a variable
                                // holding a script is not a type.
                                let variable = self.rules().script_variable_is_not_a_type
                                    && hit.kind == HitKind::Member(MemberKind::Variable);
                                if hit.datatype.unknown && !variable {
                                    return DataType::unknown();
                                }
                                if !hit.datatype.is_meta_type || variable {
                                    self.push_error(
                                        format!(
                                            "Member \"{link_name}\" under base \"{base}\" is not a valid type."
                                        ),
                                        chain[1],
                                    );
                                    return DataType::unknown();
                                }
                                result = hit.datatype;
                            }
                            Lookup::NotFound => {
                                self.push_error(
                                    format!(
                                        "Could not find type \"{link_name}\" under base \"{base}\"."
                                    ),
                                    chain[1],
                                );
                                return DataType::unknown();
                            }
                            Lookup::Unknown => return DataType::unknown(),
                        }
                    }
                }
                TypeKind::Native => {
                    let link_name = self.name(chain[1]);
                    if self
                        .native_has(result.native_type.clone(), |i| i.enums.contains(&link_name))
                        .is_some()
                    {
                        if chain.len() > 2 {
                            self.push_error("Enums cannot contain nested types.", chain[2]);
                            return DataType::unknown();
                        }
                        let e = self.native_enum_type(&link_name, &result.native_type, true);
                        return self.enum_specifier_type(e);
                    }
                    self.push_error(
                        format!("Could not find type \"{link_name}\" in \"{name}\"."),
                        chain[1],
                    );
                    return DataType::unknown();
                }
                _ => return DataType::unknown(),
            }
        }
        if result.kind == TypeKind::Class || (result.kind == TypeKind::Enum && result.is_meta_type)
        {
            result = Self::type_from_metatype(&result);
            result.type_source = TypeSource::AnnotatedExplicit;
        }
        if !containers.is_empty() {
            if result.kind != TypeKind::Builtin {
                return DataType::unknown();
            }
            for (i, c) in containers.iter().enumerate() {
                let errors = self.p.errors.len();
                let mut t = self.resolve_datatype(*c);
                if t.unknown {
                    if self.p.errors.len() > errors {
                        // A type not found is a Variant (`bad_type`): no
                        // element type, the error being reported.
                        continue;
                    }
                    return DataType::unknown();
                }
                if t.kind == TypeKind::Variant {
                    continue;
                }
                // Enum element types are values, not constants.
                t.is_constant = false;
                result.set_container_element_type(i, t);
            }
            if !matches!(
                result.builtin_type,
                VariantType::Array | VariantType::Dictionary
            ) {
                return DataType::unknown();
            }
        }
        result
    }

    /// An engine enum named as a type: the type of its values.
    fn enum_specifier_type(&self, meta: DataType) -> DataType {
        if meta.unknown {
            return meta;
        }
        let mut t = Self::type_from_metatype(&meta);
        t.type_source = TypeSource::AnnotatedExplicit;
        t
    }

    /// `ClassDB::has_enum(current_class->base_type.native_type, name)`.
    fn native_enum_in_current_class(&self, name: &str) -> bool {
        let Some(c) = self.current_class else {
            return false;
        };
        let native = self.dt(c).native_type;
        !native.is_empty()
            && self
                .native_has(native, |i| i.enums.contains(name))
                .is_some()
    }

    /// Whether `class`'s chain of script classes reaches `target` (by fully
    /// qualified name). `None` when a base can't be followed.
    fn class_chain_contains(&self, source: &DataType, target: &DataType) -> Option<bool> {
        let mut t = source.clone();
        for _ in 0..64 {
            if t.unknown {
                return None;
            }
            if t.kind != TypeKind::Class {
                return Some(false);
            }
            if (t.class_type == target.class_type && t.script_path == target.script_path)
                || (!t.class_fqcn.is_empty() && t.class_fqcn == target.class_fqcn)
            {
                return Some(true);
            }
            let c = self.class_ref(&t)?;
            t = self.class_data_of(&c).base_type.clone();
        }
        None
    }

    /// `is_type_compatible` with a source node: warns about integers used
    /// as enum values.
    fn is_type_compatible_at(
        &mut self,
        target: &DataType,
        source: &DataType,
        implicit: bool,
        source_node: NodeId,
    ) -> bool {
        if target.kind == TypeKind::Enum
            && !target.unknown
            && source.kind == TypeKind::Builtin
            && source.builtin_type == VariantType::Int
        {
            self.warn(source_node, "INT_AS_ENUM_WITHOUT_CAST", vec![]);
        }
        self.is_type_compatible(target, source, implicit)
    }

    fn is_type_compatible(&self, target: &DataType, source: &DataType, implicit: bool) -> bool {
        if target.kind == TypeKind::Variant || source.kind == TypeKind::Variant {
            return true;
        }
        if target.kind == TypeKind::Builtin {
            let mut valid =
                source.kind == TypeKind::Builtin && target.builtin_type == source.builtin_type;
            if !valid && implicit {
                valid = can_convert_strict(source.builtin_type, target.builtin_type);
            }
            if !valid
                && target.builtin_type == VariantType::Int
                && source.kind == TypeKind::Enum
                && !source.is_meta_type
            {
                // Enum values are also integers.
                valid = true;
            }
            if valid
                && target.builtin_type == VariantType::Array
                && source.builtin_type == VariantType::Array
                && target.has_container_element_type(0)
                && source.has_container_element_type(0)
            {
                valid =
                    target.container_element_types[0].same_as(&source.container_element_types[0]);
            }
            if valid
                && target.builtin_type == VariantType::Dictionary
                && source.builtin_type == VariantType::Dictionary
            {
                for i in 0..2 {
                    if valid
                        && target.has_container_element_type(i)
                        && source.has_container_element_type(i)
                    {
                        valid = target.container_element_types[i]
                            .same_as(&source.container_element_types[i]);
                    }
                }
            }
            return valid;
        }
        if target.kind == TypeKind::Enum {
            if target.unknown || source.unknown {
                return true;
            }
            if source.kind == TypeKind::Builtin && source.builtin_type == VariantType::Int {
                return true;
            }
            return source.kind == TypeKind::Enum && source.native_type == target.native_type;
        }
        if source.kind == TypeKind::Builtin && source.builtin_type == VariantType::Nil {
            return true;
        }
        if target.unknown || source.unknown {
            return true;
        }
        // `check_type_compatibility` for objects.
        let src_native = match source.kind {
            TypeKind::Native => {
                if target.kind != TypeKind::Native {
                    return false;
                }
                if source.is_meta_type {
                    "GDScriptNativeClass".to_string()
                } else {
                    source.native_type.clone()
                }
            }
            TypeKind::Class => {
                if source.is_meta_type {
                    "GDScript".to_string()
                } else {
                    source.native_type.clone()
                }
            }
            TypeKind::Builtin => {
                return target.kind != TypeKind::Native && target.kind != TypeKind::Class;
            }
            _ => return true,
        };
        match target.kind {
            TypeKind::Native => {
                if src_native.is_empty() {
                    return true; // A base the port can't follow.
                }
                let target_native = if target.is_meta_type {
                    "GDScriptNativeClass"
                } else {
                    target.native_type.as_str()
                };
                self.e.is_parent_class(&src_native, target_native)
            }
            TypeKind::Class => {
                if target.is_meta_type {
                    return self.e.is_parent_class(&src_native, "GDScript");
                }
                if source.kind != TypeKind::Class || source.is_meta_type {
                    return false;
                }
                self.class_chain_contains(source, target).unwrap_or(true)
            }
            _ => true,
        }
    }

    /// Whether a compatibility check can be trusted for these types.
    fn checkable(t: &DataType) -> bool {
        !t.unknown
            && matches!(
                t.kind,
                TypeKind::Builtin
                    | TypeKind::Native
                    | TypeKind::Variant
                    | TypeKind::Class
                    | TypeKind::Enum
            )
            && t.container_element_types.iter().all(Self::checkable)
    }

    /// An object type (native or script class): operators on objects aren't
    /// in the engine data.
    fn is_object(t: &DataType) -> bool {
        matches!(
            t.kind,
            TypeKind::Native | TypeKind::Class | TypeKind::Script
        )
    }

    fn get_operation_type(&self, op: &str, a: &DataType, b: Option<&DataType>) -> (DataType, bool) {
        if op == "and" || op == "or" {
            return (
                DataType::builtin(VariantType::Bool, TypeSource::AnnotatedInferred),
                true,
            );
        }
        let nil = DataType::builtin(VariantType::Nil, TypeSource::AnnotatedInferred);
        let b_type = b.unwrap_or(&nil);
        let hard = a.is_hard_type() && b_type.is_hard_type();
        if op == "+"
            && a.builtin_type == VariantType::Array
            && b_type.builtin_type == VariantType::Array
            && a.has_container_element_type(0)
            && b_type.has_container_element_type(0)
            && a.container_element_types[0].same_as(&b_type.container_element_types[0])
        {
            let mut r = a.clone();
            r.type_source = if hard {
                TypeSource::AnnotatedInferred
            } else {
                TypeSource::Inferred
            };
            return (r, true);
        }
        let an = a.builtin_type.name();
        let bn = if b.is_some() {
            b_type.builtin_type.name()
        } else {
            ""
        };
        match self.e.operator_return(op, an, bn) {
            Some(ret) => {
                let t = if ret == "Variant" {
                    VariantType::Nil
                } else {
                    VariantType::from_name(ret).unwrap_or(VariantType::Object)
                };
                let mut r = DataType::builtin(
                    t,
                    if hard {
                        TypeSource::AnnotatedInferred
                    } else {
                        TypeSource::Inferred
                    },
                );
                if ret == "Variant" {
                    r = DataType {
                        kind: TypeKind::Variant,
                        ..Default::default()
                    };
                }
                (r, true)
            }
            None => (
                DataType {
                    kind: TypeKind::Variant,
                    ..Default::default()
                },
                !hard,
            ),
        }
    }

    // ---- declarations ----

    /// `resolve_assignable`.
    fn resolve_assignable(&mut self, node: NodeId, kind: &str) {
        let a = self.assignable(node).unwrap();
        let is_constant = matches!(self.node(node).kind, Kind::Constant(_));
        let mut ty = DataType {
            kind: TypeKind::Variant,
            ..Default::default()
        };

        if let Kind::Identifier {
            suite: Some(s),
            name,
            ..
        } = &self.node(a.identifier).kind
        {
            let name = name.clone();
            if let Some(parent) = self.p.tree.suite(*s).parent_block
                && let Some(local) = self.find_local(parent, &name)
            {
                let kind_name = match local.kind {
                    LocalKind::Constant => "constant",
                    LocalKind::Variable => "variable",
                    LocalKind::Parameter => "parameter",
                    LocalKind::ForVariable => "for loop iterator",
                    LocalKind::PatternBind => "pattern bind",
                };
                self.warn(
                    a.identifier,
                    "CONFUSABLE_LOCAL_DECLARATION",
                    vec![kind_name.to_string(), name],
                );
            }
        }

        let mut specified = DataType::default();
        let has_specified = a.datatype_specifier.is_some();
        if let Some(spec) = a.datatype_specifier {
            specified = self.resolve_datatype_or_bad(spec);
            ty = specified.clone();
        }
        let name = self.name(a.identifier);

        if let Some(init) = a.initializer {
            self.reduce_expression(init, false);
            let init_kind_is_container = matches!(
                self.node(init).kind,
                Kind::Array { .. } | Kind::Dictionary { .. }
            );
            if has_specified
                && !specified.container_element_types.is_empty()
                && init_kind_is_container
            {
                self.update_literal_element_types(init, &specified);
            }
            if is_constant
                && !self.node(init).is_constant
                && let Some(v) = self.array_reduced_value(init)
            {
                // `make_expression_reduced_value`, for untyped arrays.
                self.p.tree[init].is_constant = true;
                self.p.tree[init].reduced_value = v;
            }
            let init_constant =
                self.node(init).is_constant || self.opaque_constants.contains(&init);
            if is_constant && !init_constant && self.surely_not_constant(init) {
                self.p.nil_values.insert(init);
                self.push_error(
                    format!("Assigned value for {kind} \"{name}\" isn't a constant expression."),
                    init,
                );
            }
            if has_specified && init_constant && Self::checkable(&specified) {
                self.update_const_expression_builtin_type(init, &specified, "assign");
            }
            let mut init_type = self.dt(init);
            if init_type.unknown && !is_constant && self.surely_unset(init) {
                // Godot gives it a weak `Variant`: `:=` fails, and the
                // variable becomes a `Variant`.
                init_type = DataType {
                    kind: TypeKind::Variant,
                    type_source: TypeSource::Undetected,
                    ..Default::default()
                };
            }
            if init_type.unknown {
                if !has_specified {
                    ty = DataType::unknown();
                }
            } else {
                if a.infer_datatype {
                    if !init_type.is_set() || init_type.has_no_type() || !init_type.is_hard_type() {
                        self.push_error(
                            format!("Cannot infer the type of \"{name}\" {kind} because the value doesn't have a set type."),
                            init,
                        );
                    } else if init_type.kind == TypeKind::Builtin
                        && init_type.builtin_type == VariantType::Nil
                        && !is_constant
                    {
                        self.push_error(format!("Cannot infer the type of \"{name}\" {kind} because the value is \"null\"."), init);
                    }
                    if init_type.is_hard_type() && init_type.is_variant() {
                        self.warn(node, "INFERENCE_ON_VARIANT", vec![kind.to_string()]);
                    }
                } else if !init_type.is_set() {
                    self.push_error(
                        format!("Could not resolve type for {kind} \"{name}\"."),
                        init,
                    );
                }
                if !has_specified {
                    ty = init_type.clone();
                    if !ty.is_set()
                        || (ty.is_hard_type()
                            && ty.kind == TypeKind::Builtin
                            && ty.builtin_type == VariantType::Nil
                            && !is_constant)
                    {
                        ty.kind = TypeKind::Variant;
                    }
                    ty.type_source = if a.infer_datatype || is_constant {
                        TypeSource::AnnotatedInferred
                    } else {
                        TypeSource::Inferred
                    };
                } else if !specified.is_variant()
                    && Self::checkable(&specified)
                    && Self::checkable(&init_type)
                {
                    if init_type.is_variant() || !init_type.is_hard_type() {
                        // Unsafe but allowed.
                        if !init_type.is_variant()
                            && !self.is_type_compatible(&specified, &init_type, true)
                        {
                            self.downgrade_node_type_source(init);
                        }
                    } else if !self.is_type_compatible_at(&specified, &init_type, true, init) {
                        if !is_constant && self.is_type_compatible(&init_type, &specified, false) {
                            // Downcast: allowed.
                        } else {
                            self.push_error(
                                format!(
                                    "Cannot assign a value of type {} to {kind} \"{name}\" with specified type {}.",
                                    init_type,
                                    specified
                                ),
                                init,
                            );
                        }
                    } else if (specified.has_container_element_type(0)
                        && !init_type.has_container_element_type(0))
                        || (specified.has_container_element_type(1)
                            && !init_type.has_container_element_type(1))
                    {
                    } else if specified.builtin_type == VariantType::Int
                        && init_type.builtin_type == VariantType::Float
                    {
                        self.warn(init, "NARROWING_CONVERSION", vec![]);
                    }
                }
            }
        }
        let is_parameter = matches!(self.node(node).kind, Kind::Parameter { .. });
        if has_specified
            && !is_parameter
            && specified.kind == TypeKind::Enum
            && a.initializer.is_none()
            && !specified.enum_values.iter().any(|(_, v)| *v == 0)
        {
            self.warn(node, "ENUM_VARIABLE_WITHOUT_DEFAULT", vec![name.clone()]);
        }
        if !has_specified {
            let declaration = if is_constant {
                "Constant"
            } else if is_parameter {
                "Parameter"
            } else {
                "Variable"
            };
            if a.infer_datatype || is_constant {
                // No warning on a type import (`const Enemy = preload(...)`),
                // whose type can't be written; unknown when the value's type is.
                let import = match a
                    .initializer
                    .filter(|_| is_constant)
                    .map(|i| (i, self.dt(i)))
                {
                    // An operation or a literal is never a type.
                    Some((i, t)) if t.unknown => (matches!(
                        self.node(i).kind,
                        Kind::UnaryOp { .. }
                            | Kind::BinaryOp { .. }
                            | Kind::Literal { .. }
                            | Kind::TypeTest { .. }
                            | Kind::Array { .. }
                            | Kind::Dictionary { .. }
                    ) || self.preloads_a_resource(i))
                    .then_some(false),
                    Some((_, t)) => Some(t.is_meta_type),
                    None => Some(false),
                };
                if import == Some(false) {
                    self.warn(
                        node,
                        "INFERRED_DECLARATION",
                        vec![declaration.into(), name.clone()],
                    );
                }
            } else {
                self.warn(
                    node,
                    "UNTYPED_DECLARATION",
                    vec![declaration.into(), name.clone()],
                );
            }
        }
        ty.is_constant = is_constant;
        ty.is_read_only = false;
        self.set_dt(node, ty);
    }

    /// `update_const_expression_builtin_type`, for built-in and enum types.
    /// A match pattern's expression must be constant, an identifier or an
    /// attribute access. Reported only when the port is sure it isn't
    /// constant.
    fn check_pattern_expression(&mut self, expr: NodeId) {
        if self.p.has_syntax_errors
            || self.node(expr).is_constant
            || self.opaque_constants.contains(&expr)
            || self.dt(expr).unknown
        {
            return;
        }
        const MSG: &str = "Expression in match pattern must be a constant expression, an identifier, or an attribute access (\"A.B\").";
        let mut e = expr;
        while let Kind::Subscript {
            base,
            index,
            is_attribute,
        } = self.node(e).kind
        {
            if !is_attribute {
                // Godot reports it without a node: at its parser's last
                // token, the end of the file.
                let sure = [base, index]
                    .into_iter()
                    .flatten()
                    .any(|c| self.surely_not_constant(c));
                if sure {
                    let line = self.p.eof_line;
                    self.p.errors.push(crate::script::ParserError {
                        message: MSG.into(),
                        start_line: line,
                        start_column: 1,
                    });
                }
                return;
            }
            let Some(b) = base else {
                return;
            };
            e = b;
        }
        if !matches!(self.node(e).kind, Kind::Identifier { .. }) && self.surely_not_constant(e) {
            self.push_error(MSG, e);
        }
    }

    /// `update_array_literal_element_type` and
    /// `update_dictionary_literal_element_type`: an array or dictionary
    /// literal takes the element types of `container`, its elements are
    /// checked against them.
    fn update_literal_element_types(&mut self, literal: NodeId, container: &DataType) {
        let elements: Vec<(Option<NodeId>, Option<NodeId>)> = match &self.node(literal).kind {
            Kind::Array { elements } if container.has_container_element_type(0) => {
                elements.iter().map(|&e| (Some(e), None)).collect()
            }
            Kind::Dictionary { elements, .. } if !container.container_element_types.is_empty() => {
                elements.clone()
            }
            _ => return,
        };
        let is_dict = matches!(self.node(literal).kind, Kind::Dictionary { .. });
        let mut key = container.get_container_element_type_or_variant(0);
        key.container_element_types.clear();
        let mut value = container.get_container_element_type_or_variant(1);
        value.container_element_types.clear();
        if key.unknown || value.unknown || !Self::checkable(&key) || !Self::checkable(&value) {
            let mut t = container.clone();
            t.unknown = true;
            return self.set_dt(literal, t);
        }
        let container_name = if is_dict {
            format!("Dictionary[{key}, {value}]")
        } else {
            format!("Array[{key}]")
        };
        for (k, v) in elements {
            for (element, expected, what) in [
                (k, &key, if is_dict { "a key" } else { "an element" }),
                (v, &value, "a value"),
            ] {
                let Some(element) = element else {
                    continue;
                };
                if self.node(element).is_constant || self.opaque_constants.contains(&element) {
                    self.update_const_expression_builtin_type(element, expected, "include");
                }
                let actual = self.dt(element);
                if actual.unknown
                    || !Self::checkable(&actual)
                    || actual.has_no_type()
                    || actual.is_variant()
                    || !actual.is_hard_type()
                {
                    continue;
                }
                if !self.is_type_compatible_at(expected, &actual, true, literal)
                    && !self.is_type_compatible(&actual, expected, false)
                {
                    let place = if is_dict { "a dictionary" } else { "an array" };
                    self.push_error(
                        format!("Cannot have {what} of type \"{actual}\" in {place} of type \"{container_name}\"."),
                        element,
                    );
                    return;
                }
            }
        }
        let mut t = self.dt(literal);
        if t.unknown {
            return;
        }
        t.set_container_element_type(0, key);
        if is_dict {
            t.set_container_element_type(1, value);
        }
        self.set_dt(literal, t);
    }

    fn update_const_expression_builtin_type(&mut self, expr: NodeId, ty: &DataType, usage: &str) {
        self.update_const_expression(expr, ty, usage, false);
    }

    fn update_const_expression(&mut self, expr: NodeId, ty: &DataType, usage: &str, is_cast: bool) {
        let expr_type = self.dt(expr);
        if expr_type.unknown || !Self::checkable(&expr_type) || ty.unknown {
            return;
        }
        if expr_type.same_as(ty) {
            return;
        }
        if ty.kind != TypeKind::Builtin && ty.kind != TypeKind::Enum {
            return;
        }
        let is_enum_cast = is_cast
            && ty.kind == TypeKind::Enum
            && !ty.is_meta_type
            && expr_type.builtin_type == VariantType::Int;
        if !is_enum_cast && !self.is_type_compatible_at(ty, &expr_type, true, expr) {
            self.push_error(
                format!(
                    "Cannot {usage} a value of type \"{}\" as \"{}\".",
                    expr_type, ty
                ),
                expr,
            );
            return;
        }
        if self.opaque_constants.contains(&expr) {
            return;
        }
        let value = self.node(expr).reduced_value.clone();
        let value_type = type_from_variant(&value);
        if expr_type.is_variant()
            && !is_enum_cast
            && value != Variant::NullObject
            && !self.is_type_compatible_at(ty, &value_type, true, expr)
        {
            self.push_error(
                format!("Cannot {usage} a value of type \"{value_type}\" as \"{ty}\"."),
                expr,
            );
            return;
        }
        if ty.kind == TypeKind::Enum
            && let Variant::Int(i) = value
            && !ty.enum_values.iter().any(|(_, v)| *v == i)
        {
            self.warn(
                expr,
                "INT_AS_ENUM_WITHOUT_MATCH",
                vec![usage.to_string(), i.to_string(), ty.to_string()],
            );
        }
        if value == Variant::NullObject {
            // `Variant::construct` of a builtin type from an object fails.
            self.push_error(
                format!("Failed to convert a value of type \"{value_type}\" to \"{ty}\"."),
                expr,
            );
            return;
        }
        if value_type.builtin_type == ty.builtin_type {
            self.set_dt(expr, ty.clone());
            return;
        }
        let converted = match (&value, ty.builtin_type) {
            (Variant::Int(i), VariantType::Float) => Some(Variant::Float(*i as f64)),
            (Variant::Float(f), VariantType::Int) => Some(Variant::Int(*f as i64)),
            (Variant::Bool(b), VariantType::Int) => Some(Variant::Int(*b as i64)),
            (Variant::Bool(b), VariantType::Float) => Some(Variant::Float(*b as i64 as f64)),
            (Variant::Int(i), VariantType::Bool) => Some(Variant::Bool(*i != 0)),
            (Variant::Float(f), VariantType::Bool) => Some(Variant::Bool(*f != 0.0)),
            (Variant::String(s), VariantType::StringName) => Some(Variant::StringName(s.clone())),
            (Variant::String(s), VariantType::NodePath) => Some(Variant::NodePath(s.clone())),
            (Variant::StringName(s) | Variant::NodePath(s), VariantType::String) => {
                Some(Variant::String(s.clone()))
            }
            _ => None,
        };
        if ty.builtin_type == VariantType::Int && value_type.builtin_type == VariantType::Float {
            self.warn(expr, "NARROWING_CONVERSION", vec![]);
        }
        match converted {
            Some(v) => self.p.tree[expr].reduced_value = v,
            None => self.p.tree[expr].is_constant = false,
        }
        self.set_dt(expr, ty.clone());
    }

    /// `is_shadowing`.
    fn is_shadowing(&mut self, identifier: NodeId, context: &str, in_local_scope: bool) {
        let name = self.name(identifier);
        let global = if gdscript_function(&name).is_some()
            || name == "preload"
            || name == "assert"
            || self.e.utility_functions.contains_key(&name)
        {
            Some("built-in function".to_string())
        } else if self.e.class_exists(&name) {
            Some("native class".to_string())
        } else if self.is_global_class(&name) {
            match self.project.and_then(|p| p.class_path(&name)) {
                Some(path) => Some(format!(
                    "global class defined in \"{}\"",
                    path.rsplit('/').next().unwrap_or(path)
                )),
                // The file the class is in isn't known here.
                None => return,
            }
        } else if VariantType::from_name(&name).is_some() || name == "Object" {
            Some("built-in type".to_string())
        } else {
            None
        };
        if let Some(what) = global {
            self.warn(
                identifier,
                "SHADOWED_GLOBAL_IDENTIFIER",
                vec![context.to_string(), name, what],
            );
            return;
        }
        let Some(class) = self.current_class else {
            return;
        };
        if in_local_scope {
            let data = self.p.tree.class(class);
            if let Some(m) = data.get_member(&name) {
                let type_name = match m.kind {
                    MemberKind::Class => "class",
                    MemberKind::Constant => "constant",
                    MemberKind::Function => "function",
                    MemberKind::Signal => "signal",
                    MemberKind::Variable => "variable",
                    MemberKind::Enum => "enum",
                    MemberKind::EnumValue => "enum value",
                    MemberKind::Group => "group",
                };
                let line = match &m.enum_value {
                    Some(ev) => ev.line,
                    None => self.node(m.node).start_line,
                };
                self.warn(
                    identifier,
                    "SHADOWED_VARIABLE",
                    vec![
                        context.to_string(),
                        name,
                        type_name.to_string(),
                        line.to_string(),
                    ],
                );
                return;
            }
        }
        if in_local_scope {
            // Members of the script bases.
            let mut base = self.p.tree.class(class).base_type.clone();
            for _ in 0..64 {
                let Some(c) = self.class_ref(&base) else {
                    break;
                };
                let data = self.class_data_of(&c);
                if let Some(m) = data.get_member(&name) {
                    let tree = self.tree_of(&c);
                    let line = match &m.enum_value {
                        Some(ev) => ev.line,
                        None => tree[m.node].start_line,
                    };
                    let class_name = match data.identifier {
                        Some(i) if data.outer.is_none() => tree.name_of(i),
                        _ => data.fqcn.clone(),
                    };
                    let what = crate::script::member_type_name(m.kind).to_string();
                    self.warn(
                        identifier,
                        "SHADOWED_VARIABLE_BASE_CLASS",
                        vec![
                            context.to_string(),
                            name,
                            what,
                            line.to_string(),
                            class_name,
                        ],
                    );
                    return;
                }
                base = data.base_type.clone();
            }
        }
        let mut native = self.dt(class).native_type;
        if !native.is_empty() {
            while let Some(info) = self.e.classes.get(&native) {
                let what = if info.methods.contains_key(&name) {
                    "method"
                } else if info.signals.contains(&name) {
                    "signal"
                } else if info.properties.contains_key(&name) {
                    "property"
                } else if info.constants.contains_key(&name) {
                    "constant"
                } else if info.enums.contains(&name) {
                    "enum"
                } else {
                    ""
                };
                if !what.is_empty() {
                    self.warn(
                        identifier,
                        "SHADOWED_VARIABLE_BASE_CLASS",
                        vec![context.to_string(), name, what.to_string(), native.clone()],
                    );
                    return;
                }
                if info.inherits.is_empty() {
                    break;
                }
                native = info.inherits.clone();
            }
        }
    }

    // ---- functions and statements ----

    fn function_visible_name(&self, f: NodeId) -> String {
        let fd = self.p.tree.function(f);
        match fd.identifier {
            Some(id) => self.name(id),
            None => {
                if fd.source_lambda.is_some() {
                    "<anonymous lambda>".into()
                } else {
                    "<unknown function>".into()
                }
            }
        }
    }

    /// A function whose signature is being resolved (or an enum), reached
    /// again: a cyclic reference, reported at `source` as Godot does.
    fn function_cycle(&mut self, f: NodeId, name: &str, source: impl Into<Option<NodeId>>) -> bool {
        let Some(source) = source.into() else {
            return false;
        };
        if !self.resolving.contains(&f) || self.from_lambda_body || self.in_lambda_body() {
            return false;
        }
        self.push_error(
            format!("Could not resolve member \"{name}\": Cyclic reference."),
            source,
        );
        true
    }

    fn resolve_function_signature(&mut self, f: NodeId) {
        let resolved = self.p.tree.function(f).resolved_signature;
        let tracked = self.begin_member_resolution(f, resolved);
        self.resolve_function_signature_inner(f);
        if tracked {
            self.end_member_resolution();
        }
    }

    fn resolve_function_signature_inner(&mut self, f: NodeId) {
        if self.p.tree.function(f).resolved_signature {
            return;
        }
        self.p.tree.function_mut(f).resolved_signature = true;
        self.resolving.insert(f);
        // Resolved on first use too: in its own class's scope.
        let owner = self.owner_class.get(&f).copied();
        let new_class = owner.or(self.current_class);
        let prev_class = std::mem::replace(&mut self.current_class, new_class);
        let prev_function = self.current_function.replace(f);
        if self.p.tree.function(f).source_lambda.is_some() {
            // A lambda is static when its context is.
            self.p.tree.function_mut(f).is_static = self.static_context;
        }
        let prev_static =
            std::mem::replace(&mut self.static_context, self.p.tree.function(f).is_static);
        let fd = self.p.tree.function(f).clone();
        let visible = self.function_visible_name(f);
        let params: Vec<NodeId> = fd
            .parameters
            .iter()
            .copied()
            .chain(fd.rest_parameter)
            .collect();
        for param in params {
            self.resolve_assignable(param, "parameter");
            let a = self.assignable(param).unwrap();
            let pname = self.name(a.identifier);
            if !self.counts_usages() && a.usages == 0 && !pname.starts_with('_') && !fd.is_abstract
            {
                self.warn(
                    a.identifier,
                    "UNUSED_PARAMETER",
                    vec![visible.clone(), pname],
                );
            }
            self.is_shadowing(a.identifier, "function parameter", true);
        }
        // Before 4.8, Godot also warns here about an untyped rest parameter;
        // 4.8 warns only in `resolve_parameter`.
        if let Some(rest) = fd.rest_parameter
            && self.rules().warns_untyped_rest_with_function
            && self
                .assignable(rest)
                .is_some_and(|a| a.datatype_specifier.is_none())
        {
            let a = self.assignable(rest).unwrap();
            let rest_name = self.name(a.identifier);
            self.warn(
                rest,
                "UNTYPED_DECLARATION",
                vec!["Parameter".into(), rest_name],
            );
        }
        if let Some(rest) = fd.rest_parameter
            && let Some(spec) = self.assignable(rest).and_then(|a| a.datatype_specifier)
        {
            let t = self.dt(rest);
            if t.unknown {
            } else if t.kind != TypeKind::Builtin || t.builtin_type != VariantType::Array {
                self.push_error(
                    format!("The rest parameter type must be \"Array\", but \"{t}\" is specified."),
                    spec,
                );
            } else if t.has_container_element_type(0)
                && !t.get_container_element_type_or_variant(0).is_variant()
            {
                self.push_error(
                    "Typed arrays are currently not supported for the rest parameter.",
                    spec,
                );
            }
        }
        let is_lambda = fd.source_lambda.is_some();
        let function_name = fd.identifier.map(|i| self.name(i)).unwrap_or_default();
        let ret = if !is_lambda && (function_name == "_init" || function_name == "_static_init") {
            if let Some(t) = fd.return_type {
                let declared = self.resolve_datatype(t);
                if !declared.unknown
                    && (declared.kind != TypeKind::Builtin
                        || declared.builtin_type != VariantType::Nil)
                {
                    let what = if function_name == "_init" {
                        "Constructor"
                    } else {
                        "Static constructor"
                    };
                    self.push_error(format!("{what} cannot have an explicit return type."), t);
                }
            }
            if function_name == "_init" {
                // The class's instance type in Godot: not ported.
                DataType::unknown()
            } else {
                DataType::builtin(VariantType::Nil, TypeSource::Undetected)
            }
        } else {
            match fd.return_type {
                Some(t) => self.resolve_datatype_or_bad(t),
                None => DataType {
                    kind: TypeKind::Variant,
                    ..Default::default()
                },
            }
        };
        self.set_dt(f, ret);
        let is_constructor = function_name == "_init" || function_name == "_static_init";
        if !is_lambda && !is_constructor && !self.p.has_syntax_errors && !fd.broken_signature {
            self.check_parent_signature(f, &fd, &function_name);
        }
        if fd.return_type.is_none() {
            self.warn(
                f,
                "UNTYPED_DECLARATION",
                vec!["Function".into(), visible.clone()],
            );
        }
        self.resolving.remove(&f);
        self.current_function = prev_function;
        self.current_class = prev_class;
        self.static_context = prev_static;
    }

    /// The part of `resolve_function_signature` that checks a method
    /// against the one it overrides, which gives an untyped method its
    /// return type; then `NATIVE_METHOD_OVERRIDE`.
    fn check_parent_signature(&mut self, f: NodeId, fd: &FunctionData, name: &str) {
        let Some(class) = self.current_class else {
            return;
        };
        let mut base = self.p.tree.class(class).base_type.clone();
        if base.unknown || !base.is_set() {
            return;
        }
        base.is_meta_type = false;
        let parent = if name == "_get_property_list"
            && self.script_chain_function(&base, name) == Some(false)
        {
            // Object's virtual, left out of the extension API.
            let mut ret = DataType::builtin(VariantType::Array, TypeSource::AnnotatedExplicit);
            ret.set_container_element_type(
                0,
                DataType::builtin(VariantType::Dictionary, TypeSource::AnnotatedExplicit),
            );
            Sig {
                ret,
                params: vec![],
                defaults: 0,
                vararg: false,
                is_static: false,
                is_virtual: true,
                is_abstract: false,
                is_coroutine: false,
            }
        } else {
            match self.get_function_signature(f, false, &base, name) {
                SigLookup::Found(sig) => *sig,
                _ => return,
            }
        };
        if parent.ret.unknown
            || parent.ret.is_resolving()
            || parent.params.iter().any(|p| p.unknown)
        {
            return;
        }
        let mut valid = fd.is_static == parent.is_static;
        if fd.return_type.is_none() {
            let t = if name == "_get_property_list" && parent.is_virtual {
                DataType::builtin(VariantType::Array, TypeSource::AnnotatedInferred)
            } else {
                parent.ret.clone()
            };
            self.set_dt(f, t);
        } else {
            let ret = self.dt(f);
            if ret.unknown {
                return;
            }
            if ret.is_variant() {
                valid = valid && parent.ret.is_variant();
            } else if ret.kind == TypeKind::Builtin && ret.builtin_type == VariantType::Nil {
                if parent.ret.is_hard_type()
                    && !(parent.ret.kind == TypeKind::Builtin
                        && parent.ret.builtin_type == VariantType::Nil)
                {
                    valid = false;
                }
            } else {
                valid = valid && self.is_type_compatible(&parent.ret, &ret, false);
            }
        }
        let current_defaults = fd
            .parameters
            .iter()
            .filter(
                |&&p| matches!(&self.node(p).kind, Kind::Parameter(a) if a.initializer.is_some()),
            )
            .count();
        let parent_min = parent.params.len() - parent.defaults.min(parent.params.len());
        let parent_max = if parent.vararg {
            usize::MAX
        } else {
            parent.params.len()
        };
        let current_min = fd.parameters.len() - current_defaults;
        let current_max = if fd.rest_parameter.is_some() {
            usize::MAX
        } else {
            fd.parameters.len()
        };
        valid = valid && current_min <= parent_min && parent_max <= current_max;
        if valid {
            for (i, parent_param) in parent.params.iter().enumerate() {
                let Some(&param) = fd.parameters.get(i) else {
                    break;
                };
                let current = self.node(param).datatype.clone();
                if current.unknown {
                    return;
                }
                if parent_param.is_variant() && parent_param.is_hard_type() {
                    valid = valid && current.is_variant();
                } else {
                    valid = valid && self.is_type_compatible(&current, parent_param, false);
                }
            }
        }
        if !valid {
            let mut signature = format!("{name}(");
            for (j, p) in parent.params.iter().enumerate() {
                if j > 0 {
                    signature += ", ";
                }
                let t = p.to_string();
                signature += if t == "null" { "Variant" } else { &t };
                if j >= parent.params.len() - parent.defaults.min(parent.params.len()) {
                    signature += " = <default>";
                }
            }
            if parent.vararg {
                if !parent.params.is_empty() {
                    signature += ", ";
                }
                signature += "...";
            }
            let ret = parent.ret.to_string_strict();
            signature += ") -> ";
            signature += if ret == "null" { "void" } else { &ret };
            self.push_error(
                format!(
                    "The function signature doesn't match the parent. Parent signature is \"{signature}\"."
                ),
                f,
            );
        }
        // A native method that isn't virtual (it has a method bind).
        if self.script_chain_function(&base, name) == Some(false)
            && !parent.is_virtual
            && let Some(owner) = self.native_has(base.native_type.clone(), |i| {
                i.methods.get(name).is_some_and(|m| !m.flag)
            })
        {
            self.warn(f, "NATIVE_METHOD_OVERRIDE", vec![name.to_string(), owner]);
        }
    }

    /// Whether a script class of `base`'s chain has the function `name`;
    /// `None` when the chain can't be followed.
    fn script_chain_function(&self, base: &DataType, name: &str) -> Option<bool> {
        let mut t = base.clone();
        while t.kind == TypeKind::Class {
            if t.unknown {
                return None;
            }
            let c = self.class_ref(&t)?;
            let data = self.class_data_of(&c);
            if data.get_member(name).is_some() {
                return Some(true);
            }
            t = data.base_type.clone();
        }
        if t.unknown {
            return None;
        }
        Some(false)
    }

    fn resolve_function_body(&mut self, f: NodeId) {
        if self.p.tree.function(f).resolved_body {
            return;
        }
        self.p.tree.function_mut(f).resolved_body = true;
        let fd = self.p.tree.function(f);
        let body = fd.body;
        let empty = body.is_none_or(|b| self.p.tree.suite(b).statements.is_empty());
        let (is_lambda, is_abstract) = (fd.source_lambda.is_some(), fd.is_abstract);
        if !self.p.has_syntax_errors {
            if empty {
                if is_lambda {
                    self.push_error("A lambda function must have a \":\" followed by a body.", f);
                } else if !is_abstract {
                    self.push_error("A function must either have a \":\" followed by a body, or be marked as \"@abstract\".", f);
                }
            } else if is_abstract && let Some(b) = body {
                self.push_error("An abstract function cannot have a body.", b);
            }
        }
        if empty || is_abstract {
            return;
        }
        let Some(body) = body else {
            return;
        };
        let prev_function = self.current_function.replace(f);
        let prev_static =
            std::mem::replace(&mut self.static_context, self.p.tree.function(f).is_static);
        let is_lambda = self.p.tree.function(f).source_lambda.is_some();
        self.lambda_body_depth += is_lambda as usize;
        self.resolve_suite(body);
        self.lambda_body_depth -= is_lambda as usize;
        if self.counts_usages() {
            let fd = self.p.tree.function(f).clone();
            let visible = self.function_visible_name(f);
            for param in fd.parameters.iter().copied().chain(fd.rest_parameter) {
                let Some(a) = self.assignable(param) else {
                    continue;
                };
                let (identifier, usages) = (a.identifier, a.usages);
                let name = self.name(identifier);
                if usages == 0 && !name.starts_with('_') {
                    self.warn(identifier, "UNUSED_PARAMETER", vec![visible.clone(), name]);
                }
            }
        }
        let t = self.dt(f);
        if !t.unknown && !t.is_hard_type() && self.p.tree.function(f).source_lambda.is_none() {
            // The type of the body, for calls to this function from here on.
            if let Some(body_type) = self.inferred_suite_type(body) {
                self.inferred_returns.insert(f, body_type);
            }
        }
        let fd = self.p.tree.function(f);
        let is_init = fd.source_lambda.is_none()
            && fd
                .identifier
                .is_some_and(|i| self.p.tree.name_of(i) == "_init");
        if !t.unknown
            && t.is_hard_type()
            && (t.kind != TypeKind::Builtin || t.builtin_type != VariantType::Nil)
            && !self.p.tree.suite(body).has_return
            && !is_init
            && !fd.is_abstract
            && !fd.body_may_be_cut
        {
            self.push_error("Not all code paths return a value.", f);
        }
        self.current_function = prev_function;
        self.static_context = prev_static;
    }

    /// The first half of `resolve_for`: the list, and the iterator's type.
    fn resolve_for_list(&mut self, list: Option<NodeId>) -> DataType {
        let Some(l) = list else {
            return DataType::unknown();
        };
        self.reduce_expression(l, false);
        let variant = DataType {
            kind: TypeKind::Variant,
            ..Default::default()
        };
        if let Kind::Call {
            callee: Some(callee),
            ..
        } = self.node(l).kind
            && let Kind::Identifier { name, .. } = &self.node(callee).kind
            && name == "range"
        {
            return DataType::builtin(VariantType::Int, TypeSource::AnnotatedInferred);
        }
        let list_type = self.dt(l);
        if list_type.unknown || !Self::checkable(&list_type) {
            return DataType::unknown();
        }
        let with_source = |mut t: DataType| {
            t.type_source = list_type.type_source;
            t
        };
        if list_type.is_variant() {
            return variant;
        }
        if list_type.has_container_element_type(0) {
            let t = list_type.get_container_element_type_or_variant(0);
            return if t.unknown { t } else { with_source(t) };
        }
        if list_type.kind == TypeKind::Builtin
            && let Some(element) = packed_element_type(list_type.builtin_type)
        {
            return with_source(DataType::builtin(element, TypeSource::Undetected));
        }
        use VariantType as V;
        match list_type.builtin_type {
            V::Int | V::Float | V::String
                if list_type.kind != TypeKind::Enum || list_type.builtin_type == V::Int =>
            {
                with_source(DataType::builtin(
                    list_type.builtin_type,
                    TypeSource::Undetected,
                ))
            }
            V::Vector2i | V::Vector3i => {
                with_source(DataType::builtin(V::Int, TypeSource::Undetected))
            }
            V::Vector2 | V::Vector3 => {
                with_source(DataType::builtin(V::Float, TypeSource::Undetected))
            }
            V::Object => {
                match self.get_function_signature(l, false, &list_type, "_iter_get") {
                    SigLookup::Found(sig) if !sig.ret.unknown => with_source(sig.ret),
                    SigLookup::NotFound if list_type.is_hard_type() => {
                        // Native classes' `_iter_get` is not in the
                        // extension API: stay silent.
                        DataType::unknown()
                    }
                    _ => DataType::unknown(),
                }
            }
            V::Array | V::Dictionary => variant,
            _ if !list_type.is_hard_type() => variant,
            _ => {
                self.push_error(
                    format!("Unable to iterate on value of type \"{list_type}\"."),
                    l,
                );
                DataType::unknown()
            }
        }
    }

    /// The second half of `resolve_for`: an iterator with a specified type.
    fn check_for_variable(
        &mut self,
        list: Option<NodeId>,
        variable_type: &DataType,
        specified: &DataType,
        spec: NodeId,
    ) -> DataType {
        if specified.unknown || specified.is_variant() {
            return specified.clone();
        }
        if !variable_type.unknown
            && Self::checkable(variable_type)
            && !variable_type.is_variant()
            && variable_type.is_hard_type()
            && !self.is_type_compatible_at(specified, variable_type, true, spec)
            && !self.is_type_compatible(variable_type, specified, false)
        {
            let list_type = list.map(|l| self.dt(l)).unwrap_or_else(DataType::unknown);
            self.push_error(
                format!("Unable to iterate on value of type \"{list_type}\" with variable of type \"{specified}\"."),
                spec,
            );
        }
        if let Some(l) = list {
            match self.node(l).kind {
                Kind::Array { .. } => {
                    let mut container =
                        DataType::builtin(VariantType::Array, TypeSource::AnnotatedExplicit);
                    container.set_container_element_type(0, specified.clone());
                    self.update_literal_element_types(l, &container);
                }
                Kind::Dictionary { .. } => {
                    let mut container =
                        DataType::builtin(VariantType::Dictionary, TypeSource::AnnotatedExplicit);
                    container.set_container_element_type(0, specified.clone());
                    container.set_container_element_type(
                        1,
                        DataType {
                            kind: TypeKind::Variant,
                            type_source: TypeSource::AnnotatedExplicit,
                            ..Default::default()
                        },
                    );
                    self.update_literal_element_types(l, &container);
                }
                _ => {}
            }
        }
        specified.clone()
    }

    fn resolve_suite(&mut self, suite: NodeId) {
        let statements = match &self.node(suite).kind {
            Kind::Suite(s) => s.statements.clone(),
            _ => return,
        };
        for stmt in statements {
            self.resolve_node(stmt);
        }
        if self.counts_usages() {
            let locals = self.p.tree.suite(suite).locals.clone();
            for local in locals {
                let code = match local.kind {
                    LocalKind::Variable => "UNUSED_VARIABLE",
                    LocalKind::Constant => "UNUSED_LOCAL_CONSTANT",
                    _ => continue,
                };
                if self.usages(local.node) == 0 && !local.name.starts_with('_') {
                    self.warn(local.node, code, vec![local.name.clone()]);
                }
            }
        }
    }

    fn resolve_node(&mut self, stmt: NodeId) {
        let kind = self.node(stmt).kind.clone();
        match kind {
            Kind::Variable { a, .. } => {
                self.resolve_assignable(stmt, "variable");
                let name = self.name(a.identifier);
                let usages = self.assignable(stmt).unwrap().usages;
                if !self.counts_usages() && usages == 0 && !name.starts_with('_') {
                    self.warn(stmt, "UNUSED_VARIABLE", vec![name]);
                }
                self.is_shadowing(a.identifier, "variable", true);
            }
            Kind::Constant(a) => {
                self.resolve_assignable(stmt, "constant");
                let name = self.name(a.identifier);
                let usages = self.assignable(stmt).unwrap().usages;
                if !self.counts_usages() && usages == 0 && !name.starts_with('_') {
                    self.warn(stmt, "UNUSED_LOCAL_CONSTANT", vec![name]);
                }
                self.is_shadowing(a.identifier, "constant", true);
            }
            Kind::If {
                condition,
                true_block,
                false_block,
            } => {
                if let Some(c) = condition {
                    self.reduce_expression(c, false);
                }
                for b in [true_block, false_block].into_iter().flatten() {
                    self.resolve_suite(b);
                }
            }
            Kind::For {
                variable,
                datatype_specifier,
                list,
                loop_body,
            } => {
                let variable_type = self.resolve_for_list(list);
                if let Some(v) = variable {
                    let mut t = variable_type.clone();
                    if let Some(spec) = datatype_specifier {
                        let specified = self.resolve_datatype_or_bad(spec);
                        t = self.check_for_variable(list, &variable_type, &specified, spec);
                    } else if !variable_type.unknown {
                        let code = if variable_type.is_hard_type() {
                            "INFERRED_DECLARATION"
                        } else {
                            "UNTYPED_DECLARATION"
                        };
                        let name = self.name(v);
                        self.warn(v, code, vec!["\"for\" iterator variable".into(), name]);
                    }
                    self.set_dt(v, t);
                    self.is_shadowing(v, "\"for\" iterator variable", true);
                } else if let Some(spec) = datatype_specifier {
                    self.resolve_datatype(spec);
                }
                if let Some(b) = loop_body {
                    self.resolve_suite(b);
                }
            }
            Kind::While {
                condition,
                loop_body,
            } => {
                if let Some(c) = condition {
                    self.reduce_expression(c, false);
                }
                if let Some(b) = loop_body {
                    self.resolve_suite(b);
                }
            }
            Kind::Match { test, branches } => {
                if let Some(t) = test {
                    self.reduce_expression(t, false);
                }
                let test_type = test.map(|t| self.dt(t)).unwrap_or_else(DataType::unknown);
                for b in branches {
                    let Kind::MatchBranch {
                        patterns,
                        block,
                        guard_body,
                        ..
                    } = self.node(b).kind.clone()
                    else {
                        continue;
                    };
                    for &p in &patterns {
                        self.resolve_match_pattern(p, &test_type);
                    }
                    if let Some(g) = guard_body {
                        self.resolve_suite(g);
                    }
                    if let Some(bl) = block {
                        self.resolve_suite(bl);
                    }
                    // Godot 4.8 warns about unused binds once the branch is
                    // analyzed, and only in a branch with one pattern.
                    if self.counts_usages()
                        && let [p] = patterns[..]
                        && let Kind::Pattern { binds, .. } = self.node(p).kind.clone()
                    {
                        for (name, id) in binds {
                            if self.usages(id) == 0 && !name.starts_with('_') {
                                self.warn(id, "UNUSED_VARIABLE", vec![name]);
                            }
                        }
                    }
                }
            }
            Kind::Return { value, .. } => self.resolve_return(stmt, value),
            Kind::Assert { condition, message } => {
                if let Some(c) = condition {
                    self.reduce_expression(c, false);
                }
                if let Some(m) = message {
                    self.reduce_expression(m, false);
                }
                if let Some(c) = condition
                    && self.node(c).is_constant
                    && !self.dt(c).unknown
                {
                    let v = self.node(c).reduced_value.clone();
                    if v.booleanize() {
                        self.warn(c, "ASSERT_ALWAYS_TRUE", vec![]);
                    } else if !matches!(
                        &self.node(c).kind,
                        Kind::Literal {
                            value: Variant::Bool(_)
                        }
                    ) {
                        self.warn(c, "ASSERT_ALWAYS_FALSE", vec![]);
                    }
                }
            }
            Kind::Pass | Kind::Break | Kind::Continue | Kind::Breakpoint => {}
            Kind::Suite(_) => self.resolve_suite(stmt),
            _ => {
                if self.node(stmt).is_expression() {
                    self.reduce_expression(stmt, true);
                }
            }
        }
    }

    /// `reduce_cast`.
    fn reduce_cast(&mut self, expr: NodeId, operand: Option<NodeId>, cast_type: Option<NodeId>) {
        if let Some(o) = operand {
            self.reduce_expression(o, false);
        }
        let Some(t) = cast_type else {
            return self.set_dt(expr, DataType::unknown());
        };
        let ct = self.resolve_datatype(t);
        self.set_dt(expr, ct.clone());
        let Some(o) = operand else {
            return;
        };
        if ct.unknown || !Self::checkable(&ct) {
            return;
        }
        if self.node(o).is_constant {
            self.update_const_expression(o, &ct, "cast", true);
            if ct.is_variant() || self.dt(o).same_as(&ct) {
                self.p.tree[expr].is_constant = true;
                self.p.tree[expr].reduced_value = self.node(o).reduced_value.clone();
            }
        }
        if matches!(
            self.node(o).kind,
            Kind::Array { .. } | Kind::Dictionary { .. }
        ) {
            self.update_literal_element_types(o, &ct);
        }
        if ct.is_variant() {
            return;
        }
        let ot = self.dt(o);
        if ot.unknown || !Self::checkable(&ot) {
            return;
        }
        if ot.is_variant() || !ot.is_hard_type() {
            self.warn(expr, "UNSAFE_CAST", vec![ct.to_string()]);
            return;
        }
        let valid = if (ot.builtin_type == VariantType::Int && ct.kind == TypeKind::Enum)
            || (ot.kind == TypeKind::Enum && ct.builtin_type == VariantType::Int)
        {
            true
        } else if ot.kind == TypeKind::Builtin && ct.kind == TypeKind::Builtin {
            can_convert(ot.builtin_type, ct.builtin_type)
        } else if ot.kind != TypeKind::Builtin && ct.kind != TypeKind::Builtin {
            self.is_type_compatible(&ct, &ot, false) || self.is_type_compatible(&ot, &ct, false)
        } else {
            false
        };
        if !valid {
            self.push_error(
                format!("Invalid cast. Cannot convert from \"{ot}\" to \"{ct}\"."),
                t,
            );
        }
    }

    /// `resolve_return`.
    fn resolve_return(&mut self, stmt: NodeId, value: Option<NodeId>) {
        let expected = self.current_function.map(|f| self.dt(f));
        let is_void_function = expected.as_ref().is_some_and(|t| {
            t.is_hard_type() && t.kind == TypeKind::Builtin && t.builtin_type == VariantType::Nil
        });
        let void = || {
            let mut t = DataType::builtin(VariantType::Nil, TypeSource::AnnotatedExplicit);
            t.is_constant = true;
            t
        };
        let result = match value {
            None => void(),
            Some(v) => {
                let call_name = match &self.node(v).kind {
                    Kind::Call { function_name, .. } => Some(function_name.clone()),
                    _ => None,
                };
                // A call returned from a void function is reduced as a root
                // expression, which allows `void` calls.
                self.reduce_expression(v, is_void_function && call_name.is_some());
                if is_void_function {
                    let return_type = self.dt(v);
                    match call_name {
                        Some(called) => {
                            if !return_type.unknown && !return_type.is_hard_type() {
                                let function_name = self
                                    .current_function
                                    .and_then(|f| self.p.tree.function(f).identifier)
                                    .map(|i| self.name(i))
                                    .unwrap_or_else(|| "<anonymous function>".to_string());
                                self.warn(stmt, "UNSAFE_VOID_RETURN", vec![function_name, called]);
                            }
                        }
                        // An erroneous expression may be a call cut off by a
                        // syntax error.
                        None if matches!(self.node(v).kind, Kind::Error { .. }) => {}
                        None => self.push_error("A void function cannot return a value.", stmt),
                    }
                    void()
                } else {
                    if let Some(e) = &expected
                        && !e.unknown
                        && matches!(
                            self.node(v).kind,
                            Kind::Array { .. } | Kind::Dictionary { .. }
                        )
                    {
                        let e = e.clone();
                        self.update_literal_element_types(v, &e);
                    }
                    if let Some(e) = &expected
                        && e.is_hard_type()
                        && self.node(v).is_constant
                        && Self::checkable(e)
                    {
                        let e = e.clone();
                        self.update_const_expression_builtin_type(v, &e, "return");
                    }
                    self.dt(v)
                }
            }
        };
        let Some(expected) = expected else {
            return;
        };
        if expected.is_variant()
            || !expected.is_hard_type()
            || expected.unknown
            || result.unknown
            || !Self::checkable(&expected)
            || !Self::checkable(&result)
        {
            return;
        }
        if result.is_variant() || !result.is_hard_type() {
            // Unsafe; only for its warning.
            self.is_type_compatible_at(&expected, &result, true, stmt);
        } else if !self.is_type_compatible_at(&expected, &result, true, stmt) {
            if !self.is_type_compatible(&result, &expected, false) {
                self.push_error(
                    format!(
                        "Cannot return value of type \"{result}\" because the function return type is \"{expected}\"."
                    ),
                    stmt,
                );
            }
        } else if expected.builtin_type == VariantType::Int
            && result.builtin_type == VariantType::Float
        {
            self.warn(stmt, "NARROWING_CONVERSION", vec![]);
        }
    }

    fn resolve_match_pattern(&mut self, pattern: NodeId, test_type: &DataType) {
        let Kind::Pattern {
            kind,
            node,
            array,
            dictionary,
            binds: _,
        } = self.node(pattern).kind.clone()
        else {
            return;
        };
        match kind {
            PatternKind::Literal => {
                if let Some(n) = node {
                    self.reduce_expression(n, false);
                }
            }
            PatternKind::Expression => {
                if let Some(n) = node {
                    self.reduce_expression(n, false);
                    self.check_pattern_expression(n);
                }
            }
            PatternKind::Bind => {
                if let Some(id) = node {
                    let mut t = if test_type.unknown {
                        DataType::unknown()
                    } else {
                        test_type.clone()
                    };
                    t.unknown = true; // Bind types aren't ported yet.
                    self.set_dt(id, t);
                    self.is_shadowing(id, "pattern bind", true);
                    let (name, usages) = match &self.node(id).kind {
                        Kind::Identifier { name, usages, .. } => (name.clone(), *usages),
                        _ => (String::new(), 1),
                    };
                    if !self.counts_usages() && usages == 0 && !name.starts_with('_') {
                        self.warn(id, "UNUSED_VARIABLE", vec![name]);
                    }
                }
            }
            PatternKind::Array => {
                for p in array {
                    self.resolve_match_pattern(p, &DataType::unknown());
                }
            }
            PatternKind::Dictionary => {
                for (k, v) in dictionary {
                    if let Some(k) = k {
                        self.reduce_expression(k, false);
                    }
                    if let Some(v) = v {
                        self.resolve_match_pattern(v, &DataType::unknown());
                    }
                }
            }
            PatternKind::Rest | PatternKind::Wildcard => {}
        }
    }

    // ---- expressions ----

    fn reduce_expression(&mut self, expr: NodeId, is_root: bool) {
        self.reduce_expression_ex(expr, is_root, false);
    }

    fn reduce_expression_ex(&mut self, expr: NodeId, is_root: bool, can_be_builtin: bool) {
        if self.node(expr).reduced {
            return;
        }
        self.p.tree[expr].reduced = true;
        let kind = self.node(expr).kind.clone();
        match kind {
            Kind::Literal { value } => {
                self.p.tree[expr].reduced_value = value.clone();
                self.p.tree[expr].is_constant = true;
                self.set_dt(expr, type_from_variant(&value));
            }
            Kind::Identifier { .. } => self.reduce_identifier(expr, can_be_builtin),
            Kind::BinaryOp {
                operation,
                left,
                right,
            } => self.reduce_binary_op(expr, operation, left, right),
            Kind::UnaryOp { operation, operand } => self.reduce_unary_op(expr, operation, operand),
            Kind::TernaryOp {
                condition,
                true_expr,
                false_expr,
            } => self.reduce_ternary_op(expr, condition, true_expr, false_expr, is_root),
            Kind::Array { elements } => {
                for &e in &elements {
                    self.reduce_expression(e, false);
                }
                let mut t = DataType::builtin(VariantType::Array, TypeSource::AnnotatedExplicit);
                t.is_constant = true;
                self.set_dt(expr, t);
            }
            Kind::Dictionary {
                elements,
                lua_style,
            } => self.reduce_dictionary(expr, elements, lua_style),
            Kind::Assignment {
                operation,
                assignee,
                assigned_value,
                ..
            } => self.reduce_assignment(expr, operation, assignee, assigned_value),
            Kind::TypeTest { operand, test_type } => {
                self.reduce_type_test(expr, operand, test_type)
            }
            Kind::Call {
                callee,
                arguments,
                function_name,
                is_super,
                ..
            } => self.reduce_call(
                expr,
                callee,
                arguments,
                function_name,
                is_super,
                is_root,
                false,
            ),
            Kind::Subscript {
                base,
                index,
                is_attribute,
            } => {
                self.reduce_subscript(expr, base, index, is_attribute, can_be_builtin);
                self.warn_confusable_temporary_modification(expr, expr, false);
            }
            Kind::Lambda { function, .. } => {
                self.resolve_function_signature(function);
                self.resolve_function_body(function);
                self.set_dt(
                    expr,
                    DataType::builtin(VariantType::Callable, TypeSource::AnnotatedExplicit),
                );
            }
            Kind::Await { to_await } => {
                if let Some(t) = to_await {
                    match self.node(t).kind.clone() {
                        Kind::Call {
                            callee,
                            arguments,
                            function_name,
                            is_super,
                            ..
                        } if !self.node(t).reduced => {
                            self.p.tree[t].reduced = true;
                            self.reduce_call(
                                t,
                                callee,
                                arguments,
                                function_name,
                                is_super,
                                false,
                                true,
                            );
                        }
                        _ => self.reduce_expression(t, false),
                    }
                }
                let Some(t) = to_await else {
                    return self.set_dt(expr, DataType::unknown());
                };
                let to_await_type = self.dt(t);
                if to_await_type.unknown || !Self::checkable(&to_await_type) {
                    return self.set_dt(expr, DataType::unknown());
                }
                let mut await_type = to_await_type.clone();
                if await_type.is_hard_type()
                    && await_type.kind == TypeKind::Builtin
                    && await_type.builtin_type == VariantType::Signal
                {
                    // The result of waiting for a signal can't be inferred.
                    await_type.kind = TypeKind::Variant;
                    await_type.type_source = TypeSource::Undetected;
                } else if self.node(t).is_constant {
                    self.p.tree[expr].is_constant = true;
                    self.p.tree[expr].reduced_value = self.node(t).reduced_value.clone();
                }
                await_type.is_coroutine = false;
                if !to_await_type.is_coroutine
                    && !to_await_type.is_variant()
                    && to_await_type.builtin_type != VariantType::Signal
                {
                    self.warn(expr, "REDUNDANT_AWAIT", vec![]);
                }
                self.set_dt(expr, await_type);
            }
            Kind::Cast { operand, cast_type } => self.reduce_cast(expr, operand, cast_type),
            Kind::Preload { path, .. } => self.reduce_preload(expr, path),
            Kind::SelfNode { .. } => {
                let t = self.current_class_instance_type();
                self.set_dt(expr, t);
            }
            Kind::GetNode { use_dollar, .. } => {
                // `reduce_get_node`: a `Node`, once the class is known to
                // be a node.
                let c = if use_dollar { '$' } else { '%' };
                let base = self
                    .current_class
                    .map(|class| self.p.tree.class(class).base_type.clone());
                let mut t = DataType::unknown();
                if let Some(base) = base
                    && !base.unknown
                    && !base.native_type.is_empty()
                    && !self.p.has_syntax_errors
                {
                    if !self.e.is_parent_class(&base.native_type, "Node") {
                        self.push_error(format!("Cannot use shorthand \"get_node()\" notation (\"{c}\") on a class that isn't a node."), expr);
                    } else if self.static_context {
                        self.push_error(format!("Cannot use shorthand \"get_node()\" notation (\"{c}\") in a static function."), expr);
                    } else {
                        t = DataType::native("Node", TypeSource::AnnotatedExplicit);
                    }
                }
                self.set_dt(expr, t)
            }
            _ => self.set_dt(expr, DataType::unknown()),
        }
    }

    /// `reduce_preload`: a preloaded script is its class's meta type; other
    /// resources aren't typed yet.
    fn reduce_preload(&mut self, expr: NodeId, path: Option<NodeId>) {
        self.set_dt(expr, DataType::unknown());
        let Some(p) = path else { return };
        self.reduce_expression(p, false);
        let Some(value) = self
            .node(p)
            .is_constant
            .then(|| self.node(p).reduced_value.as_str().map(str::to_string))
            .flatten()
        else {
            return;
        };
        let resolved = crate::project::resolve_path(&self.p.script_path, &value);
        if let Kind::Preload { resolved_path, .. } = &mut self.p.tree[expr].kind {
            *resolved_path = resolved.clone();
        }
        // `ResourceLoader::exists`, known only for a project on disk.
        if resolved.starts_with("res://")
            && self
                .project
                .is_some_and(|project| project.is_on_disk() && !project.exists(&resolved))
        {
            self.push_error(format!("Preload file \"{resolved}\" does not exist."), p);
            // Godot goes on with no resource: a null object, constant, whose
            // type `type_from_variant` leaves unset, so a weak Variant once
            // `reduce_expression` ends.
            self.p.tree[expr].is_constant = true;
            self.p.tree[expr].reduced_value = Variant::NullObject;
            self.set_dt(
                expr,
                DataType {
                    kind: TypeKind::Variant,
                    ..Default::default()
                },
            );
            return;
        }
        if resolved.ends_with(".gd") && (self.project.is_some() || resolved == self.p.script_path) {
            let t = self.script_head_type(&resolved);
            self.set_dt(expr, t);
        } else if let Some(resource) = self.project.and_then(|p| p.resource_type(&resolved)) {
            // `type_from_variant` on the loaded resource.
            let t = match resource {
                crate::project::ResourceType::Native(class) if self.e.class_exists(&class) => {
                    let mut t = DataType::native(&class, TypeSource::AnnotatedExplicit);
                    t.is_constant = true;
                    t
                }
                crate::project::ResourceType::Script(path) => {
                    let head = self.script_head_type(&path);
                    if head.unknown {
                        return;
                    }
                    let mut t = Self::type_from_metatype(&head);
                    t.is_constant = true;
                    t
                }
                _ => return,
            };
            self.set_dt(expr, t);
        }
    }

    fn reduce_identifier(&mut self, id: NodeId, can_be_builtin: bool) {
        let (name, source, source_node) = match &self.node(id).kind {
            Kind::Identifier {
                name,
                source,
                source_node,
                ..
            } => (name.clone(), *source, *source_node),
            _ => return,
        };
        match source {
            IdentifierSource::FunctionParameter
            | IdentifierSource::LocalVariable
            | IdentifierSource::LocalConstant => {
                let Some(src) = source_node else {
                    return self.set_dt(id, DataType::unknown());
                };
                if self.counts_usages() {
                    self.add_usage(src, 1);
                }
                let t = self.dt(src);
                self.set_dt(id, t.clone());
                if source == IdentifierSource::LocalConstant {
                    if !t.unknown {
                        self.enum_refs.insert(id);
                    }
                    let init = self.assignable(src).and_then(|a| a.initializer);
                    match init {
                        Some(i) if self.node(i).is_constant => {
                            self.p.tree[id].is_constant = true;
                            self.p.tree[id].reduced_value = self.node(i).reduced_value.clone();
                        }
                        // A preloaded script: a type, without a value here.
                        Some(i)
                            if t.is_meta_type
                                && t.kind == TypeKind::Class
                                && matches!(self.node(i).kind, Kind::Preload { .. }) => {}
                        _ => {
                            let mut t = t;
                            t.unknown = true;
                            self.set_dt(id, t);
                        }
                    }
                }
                if source == IdentifierSource::LocalVariable {
                    let assignments = match &self.node(src).kind {
                        Kind::Variable { assignments, .. } => *assignments,
                        _ => 1,
                    };
                    let t = self.dt(id);
                    if assignments == 0
                        && !t.unknown
                        && !(t.is_hard_type() && t.kind == TypeKind::Builtin)
                    {
                        self.warn(id, "UNASSIGNED_VARIABLE", vec![name]);
                    }
                }
                return;
            }
            IdentifierSource::LocalIterator => {
                if self.counts_usages()
                    && let Some(v) = source_node
                {
                    self.add_usage(v, 1);
                }
                // The iterator's type, set by `resolve_for`.
                let t = match source_node {
                    Some(v) => self.dt(v),
                    None => DataType::unknown(),
                };
                let t = if t.is_set() || t.unknown {
                    t
                } else {
                    DataType::unknown()
                };
                self.set_dt(id, t);
                return;
            }
            IdentifierSource::LocalBind => {
                if self.counts_usages()
                    && let Some(b) = source_node
                {
                    self.add_usage(b, 1);
                }
                self.set_dt(id, DataType::unknown());
                return;
            }
            _ => {}
        }

        if let Kind::Identifier { suite: Some(s), .. } = self.node(id).kind
            && self.find_local(s, &name).is_some()
        {
            self.warn(id, "CONFUSABLE_LOCAL_USAGE", vec![name.clone()]);
        }

        // Inside an enum, its other values.
        if let Some(e) = self.current_enum
            && let Kind::Enum { values, .. } = &self.node(e).kind
            && let Some(element) = values
                .iter()
                .find(|v| self.p.tree.name_of(v.identifier) == name)
                .cloned()
        {
            // `current_enum` is only set while `resolve_enum` resolves it,
            // with its class as the current class.
            let enum_name = match &self.node(e).kind {
                Kind::Enum {
                    identifier: Some(i),
                    ..
                } => self.name(*i),
                _ => UNNAMED_ENUM.to_string(),
            };
            let t = match self.current_class {
                Some(class) => self.class_enum_type(&enum_name, class, false),
                None => DataType::unknown(),
            };
            self.set_dt(id, t);
            if element.resolved {
                self.p.tree[id].is_constant = true;
                self.p.tree[id].reduced_value = Variant::Int(element.value);
            } else if (element.index as usize) < self.current_enum_index {
                // Declared before, with a value the port can't compute.
                self.set_dt(id, DataType::unknown());
            } else {
                self.push_error(
                    "Cannot use another enum element before it was declared.",
                    id,
                );
            }
            return;
        }

        // Members of the current class and its bases, then outer classes.
        if self.reduce_identifier_from_classes(id, &name) {
            return;
        }

        if let Some(builtin) = VariantType::from_name(&name) {
            if can_be_builtin {
                // `make_builtin_meta_type`.
                let mut t = DataType::builtin(builtin, TypeSource::AnnotatedExplicit);
                t.is_meta_type = true;
                t.is_constant = true;
                self.set_dt(id, t);
            } else {
                self.push_error("Builtin type cannot be used as a name on its own.", id);
                self.set_dt(id, DataType::unknown());
            }
            return;
        }
        if self.e.class_exists(&name) {
            // `make_native_meta_type`.
            let mut t = DataType::native(&name, TypeSource::AnnotatedExplicit);
            t.is_constant = true;
            t.is_meta_type = true;
            self.set_dt(id, t);
            return;
        }
        if self.is_global_class(&name) {
            let t = self.global_class_meta_type(&name);
            self.set_dt(id, t);
            return;
        }
        if self.is_autoload(&name) {
            // At least a Node in Godot; typed here only when it is a script.
            let t = match self.singleton_script(&name) {
                Some(path) => {
                    let head = self.script_head_type(&path);
                    if head.unknown
                        && self
                            .project
                            .is_some_and(|p| p.is_on_disk() && !p.exists(&path))
                    {
                        // No script to type it from: "at least a Node".
                        let mut t = DataType::native("Node", TypeSource::AnnotatedExplicit);
                        t.is_constant = true;
                        t
                    } else if head.unknown {
                        head
                    } else {
                        let mut t = Self::type_from_metatype(&head);
                        t.is_constant = true;
                        t
                    }
                }
                None => DataType::unknown(),
            };
            self.set_dt(id, t);
            return;
        }
        if let Some((enum_name, value)) = self.e.global_enum_values.get(&name).cloned() {
            let t = self.engine_enum_type(&enum_name, false);
            if !t.unknown {
                self.p.tree[id].is_constant = true;
                self.p.tree[id].reduced_value = Variant::Int(value);
                self.enum_refs.insert(id);
            }
            self.set_dt(id, t);
            return;
        }
        let float_constant = match name.as_str() {
            "PI" => Some(std::f64::consts::PI),
            "TAU" => Some(std::f64::consts::TAU),
            "INF" => Some(f64::INFINITY),
            "NAN" => Some(f64::NAN),
            _ => None,
        };
        if let Some(v) = float_constant {
            self.p.tree[id].is_constant = true;
            self.p.tree[id].reduced_value = Variant::Float(v);
            self.set_dt(id, type_from_variant(&Variant::Float(v)));
            return;
        }
        if self.e.global_enums.contains(&name) {
            self.set_dt(id, self.engine_enum_type(&name, true));
            if !can_be_builtin {
                self.push_error(
                    format!("Global enum \"{name}\" cannot be used on its own."),
                    id,
                );
            }
            return;
        }
        if self.e.utility_functions.contains_key(&name) || gdscript_function(&name).is_some() {
            self.set_dt(
                id,
                DataType::builtin(VariantType::Callable, TypeSource::AnnotatedExplicit),
            );
            return;
        }
        if can_be_builtin && name == "Variant" {
            // For nested enums (`Variant.Type`).
            self.set_dt(
                id,
                DataType {
                    kind: TypeKind::Variant,
                    type_source: TypeSource::AnnotatedExplicit,
                    is_meta_type: true,
                    is_pseudo_type: true,
                    ..Default::default()
                },
            );
            return;
        }
        self.push_error(
            format!("Identifier \"{name}\" not declared in the current scope."),
            id,
        );
        self.undeclared.insert(id);
        self.set_dt(id, DataType::unknown());
    }

    /// `reduce_identifier_from_base` from the current class: its members,
    /// its bases' and its outer classes'. Returns whether the name was found
    /// (or may be a member of a base the port can't follow).
    fn reduce_identifier_from_classes(&mut self, id: NodeId, name: &str) -> bool {
        let base = self.current_class_instance_type();
        if base.unknown && self.current_class.is_none() {
            return false;
        }
        let prev_source = self.member_source.replace(id);
        let lookup = self.lookup_in_class(&base, name, false);
        self.member_source = prev_source;
        let hit = match lookup {
            Lookup::Found(hit) => hit,
            Lookup::NotFound => return false,
            Lookup::Unknown => {
                self.set_dt(id, DataType::unknown());
                return true;
            }
        };
        if let Some((script, member)) = &hit.external {
            self.external_member(script, *member, name, id);
        }
        self.apply_hit(id, &hit);
        // Instance members from a static context.
        let source_type = match hit.kind {
            HitKind::Member(MemberKind::Variable) | HitKind::NativeProperty if !hit.is_static => {
                Some("non-static variable")
            }
            HitKind::Member(MemberKind::Function) if !hit.is_static => Some("non-static function"),
            HitKind::Member(MemberKind::Signal) => Some("signal"),
            _ => None,
        };
        if self.static_context
            && let Some(source_type) = source_type
        {
            let msg = match self.static_function_name() {
                Some(f) => format!(
                    "Cannot access {source_type} \"{name}\" from the static function \"{f}()\"."
                ),
                None => format!(
                    "Cannot access {source_type} \"{name}\" from a static variable initializer."
                ),
            };
            self.push_error(msg, id);
        }
        true
    }

    /// The function above any lambda, in a static context.
    fn static_function_name(&self) -> Option<String> {
        let mut f = self.current_function?;
        while let Some(lambda) = self.p.tree.function(f).source_lambda {
            match &self.node(lambda).kind {
                Kind::Lambda {
                    parent_function: Some(p),
                    ..
                } => f = *p,
                _ => return None,
            }
        }
        Some(self.function_visible_name(f))
    }

    /// Records that `at` names a member of a script class (`MemberRef`).
    fn record_member_ref(
        &mut self,
        at: NodeId,
        script: Option<&ParsedScript>,
        declaration: NodeId,
    ) {
        let script = script.map_or_else(|| self.p.script_path.clone(), |s| s.script_path.clone());
        let r = crate::script::MemberRef {
            at,
            script,
            declaration,
        };
        if !self.p.member_refs.contains(&r) {
            self.p.member_refs.push(r);
        }
    }

    /// Gives an identifier (or attribute) the type of the member it names.
    fn apply_hit(&mut self, id: NodeId, hit: &Hit) {
        if let HitKind::Member(_) = hit.kind {
            match (&hit.external, hit.local_node) {
                (Some((script, node)), _) => {
                    let script = Rc::clone(script);
                    self.record_member_ref(id, Some(&script), *node);
                }
                (None, Some(node)) => self.record_member_ref(id, None, node),
                (None, None) => {}
            }
        }
        let mut t = hit.datatype.clone();
        if t.is_resolving() && !t.unknown {
            // A member in a cyclic reference: no type.
            return self.set_dt(id, t);
        }
        match hit.kind {
            HitKind::Member(MemberKind::Variable) => {
                if let Some(n) = hit.local_node
                    && let Kind::Variable { a, .. } = &mut self.p.tree[n].kind
                {
                    a.usages += 1;
                }
            }
            HitKind::Member(MemberKind::Signal) => {
                if let Some(n) = hit.local_node
                    && let Kind::Signal { usages, .. } = &mut self.p.tree[n].kind
                {
                    *usages += 1;
                }
            }
            HitKind::Member(MemberKind::Constant) => {
                // A constant whose initializer isn't constant holds `null`,
                // whatever its type.
                if !hit.nil_value && (t.unknown || hit.script_value.is_some() || t.is_meta_type) {
                    // A preloaded script: a constant without a value here.
                } else {
                    self.enum_refs.insert(id);
                    match &hit.value {
                        Some(v) => {
                            self.p.tree[id].is_constant = true;
                            self.p.tree[id].reduced_value = v.clone();
                            if hit.nil_value {
                                self.p.nil_values.insert(id);
                                if t.unknown {
                                    // Its failed initializer has no type
                                    // here; Godot's is a Variant.
                                    t = DataType {
                                        kind: TypeKind::Variant,
                                        type_source: TypeSource::Undetected,
                                        is_constant: true,
                                        ..Default::default()
                                    };
                                }
                            }
                        }
                        // A constant whose value the port doesn't hold:
                        // its type, and constant, without the value.
                        None => {
                            self.opaque_constants.insert(id);
                        }
                    }
                }
            }
            HitKind::Member(MemberKind::EnumValue) if !t.unknown && hit.value.is_some() => {
                self.p.tree[id].is_constant = true;
                self.p.tree[id].reduced_value = hit.value.clone().unwrap();
            }
            HitKind::Member(MemberKind::Enum) if !t.unknown => {
                // A constant Dictionary, without its value here.
                self.enum_refs.insert(id);
            }
            HitKind::NativeConstant if !t.unknown => {
                // An engine enum, or an integer constant with its value.
                if let Some(v) = &hit.value {
                    self.p.tree[id].is_constant = true;
                    self.p.tree[id].reduced_value = v.clone();
                }
                self.enum_refs.insert(id);
            }
            HitKind::Member(MemberKind::Enum | MemberKind::EnumValue) | HitKind::NativeConstant => {
                // Constants of a type the port doesn't know.
                t = DataType::unknown();
                t.is_constant = true;
                self.enum_refs.insert(id);
            }
            _ => {}
        }
        self.set_dt(id, t);
    }

    fn reduce_binary_op(
        &mut self,
        expr: NodeId,
        op: BinaryOp,
        left: Option<NodeId>,
        right: Option<NodeId>,
    ) {
        for o in [left, right].into_iter().flatten() {
            self.reduce_expression(o, false);
        }
        let (Some(l), Some(r)) = (left, right) else {
            return self.set_dt(expr, DataType::unknown());
        };
        // Operators see enum values as their built-in type, `int`.
        let as_builtin = |t: DataType| {
            if t.kind == TypeKind::Enum && !t.is_meta_type && !t.unknown {
                DataType::builtin(t.builtin_type, t.type_source)
            } else {
                t
            }
        };
        let (lt, rt) = (as_builtin(self.dt(l)), as_builtin(self.dt(r)));
        // Operators on objects aren't in the engine data: not ported.
        if lt.unknown
            || rt.unknown
            || !Self::checkable(&lt)
            || !Self::checkable(&rt)
            || Self::is_object(&lt)
            || Self::is_object(&rt)
        {
            return self.set_dt(expr, DataType::unknown());
        }
        let name = op_name(op);
        if op == BinaryOp::Division
            && matches!(
                lt.builtin_type,
                VariantType::Int
                    | VariantType::Vector2i
                    | VariantType::Vector3i
                    | VariantType::Vector4i
            )
            && (rt.builtin_type == VariantType::Int || rt.builtin_type == lt.builtin_type)
        {
            self.warn(expr, "INTEGER_DIVISION", vec![]);
        }
        // An object is a shared value: Godot 4.7 and newer don't fold it here.
        let folds_objects = self.rules().folds_null_object_operations;
        // Godot 4.6 evaluates a null object `in` a constant the port doesn't
        // hold (`Vector2(1, 2)`): nothing but a container has it.
        if folds_objects
            && op == BinaryOp::ContentTest
            && self.node(l).is_constant
            && self.node(l).reduced_value == Variant::NullObject
            && self.folded_at_once(r)
            && !self.node(r).is_constant
            && !rt.unknown
            && rt.kind == TypeKind::Builtin
            && !matches!(
                rt.builtin_type,
                VariantType::Array | VariantType::Dictionary
            )
            && !rt.builtin_type.name().starts_with("Packed")
        {
            self.push_error(
                format!(
                    "Invalid operands to operator {name}, Object and {}.",
                    rt.builtin_type.name()
                ),
                expr,
            );
            self.p.tree[expr].is_constant = true;
            self.p.tree[expr].reduced_value = Variant::Nil;
            return self.set_dt(expr, type_from_variant(&Variant::Nil));
        }
        let shared = |v: &Variant| !folds_objects && *v == Variant::NullObject;
        if self.node(l).is_constant
            && self.node(r).is_constant
            && !shared(&self.node(l).reduced_value)
            && !shared(&self.node(r).reduced_value)
        {
            let (lv, rv) = (
                self.node(l).reduced_value.clone(),
                self.node(r).reduced_value.clone(),
            );
            let eval = if folds_objects {
                null_object_evaluation(op, &lv, &rv)
            } else {
                None
            };
            let eval = match eval {
                Some(NullObjectEval::Message(message)) => {
                    // Godot's evaluation fails with a message, which it
                    // reports and keeps as the value.
                    self.push_error(format!("{message} in operator {name}."), expr);
                    let v = Variant::String(message.to_string());
                    self.p.tree[expr].is_constant = true;
                    self.set_dt(expr, type_from_variant(&v));
                    self.p.tree[expr].reduced_value = v;
                    return;
                }
                Some(NullObjectEval::Value(v)) => Eval::Value(v),
                None => evaluate(self.e, name, &lv, Some(&rv)),
            };
            match eval {
                Eval::Value(v) => {
                    self.p.tree[expr].is_constant = true;
                    self.set_dt(expr, type_from_variant(&v));
                    self.p.tree[expr].reduced_value = v;
                }
                Eval::Invalid => {
                    self.push_error(
                        format!(
                            "Invalid operands to operator {name}, {} and {}.",
                            variant_type_of(&lv).name(),
                            variant_type_of(&rv).name()
                        ),
                        expr,
                    );
                    // `type_from_variant` of the failed result: `null`.
                    self.p.tree[expr].is_constant = true;
                    self.p.tree[expr].reduced_value = Variant::Nil;
                    self.set_dt(expr, type_from_variant(&Variant::Nil));
                }
                Eval::Unsupported => self.set_dt(expr, DataType::unknown()),
            }
            return;
        }
        let is_nil =
            |t: &DataType| t.kind == TypeKind::Builtin && t.builtin_type == VariantType::Nil;
        let result = if matches!(op, BinaryOp::CompEqual | BinaryOp::CompNotEqual)
            && (is_nil(&lt) || is_nil(&rt))
        {
            DataType::builtin(VariantType::Bool, TypeSource::AnnotatedExplicit)
        } else if op == BinaryOp::Modulo && lt.builtin_type == VariantType::String {
            DataType::builtin(VariantType::String, lt.type_source)
        } else if lt.is_variant() || rt.is_variant() {
            DataType {
                kind: TypeKind::Variant,
                ..Default::default()
            }
        } else {
            let (t, valid) = self.get_operation_type(name, &lt, Some(&rt));
            if !valid {
                self.push_error(
                    format!(
                        "Invalid operands \"{}\" and \"{}\" for \"{name}\" operator.",
                        lt, rt
                    ),
                    expr,
                );
            }
            t
        };
        self.set_dt(expr, result);
    }

    fn reduce_unary_op(&mut self, expr: NodeId, op: UnaryOp, operand: Option<NodeId>) {
        let Some(o) = operand else {
            return self.set_dt(expr, DataType::unknown());
        };
        self.reduce_expression(o, false);
        let t = self.dt(o);
        if t.unknown || !Self::checkable(&t) || Self::is_object(&t) {
            return self.set_dt(expr, DataType::unknown());
        }
        let name = unary_name(op);
        if self.node(o).is_constant {
            let v = self.node(o).reduced_value.clone();
            match evaluate(self.e, name, &v, None) {
                Eval::Value(r) => {
                    self.p.tree[expr].is_constant = true;
                    self.p.tree[expr].reduced_value = r;
                }
                _ => return self.set_dt(expr, DataType::unknown()),
            }
        }
        let result = if t.is_variant() {
            DataType {
                kind: TypeKind::Variant,
                ..Default::default()
            }
        } else {
            let (r, valid) = self.get_operation_type(name, &t, None);
            if !valid {
                self.push_error(
                    format!(
                        "Invalid operand of type \"{}\" for unary operator \"{name}\".",
                        t
                    ),
                    expr,
                );
            }
            r
        };
        self.set_dt(expr, result);
    }

    fn reduce_ternary_op(
        &mut self,
        expr: NodeId,
        condition: Option<NodeId>,
        true_expr: Option<NodeId>,
        false_expr: Option<NodeId>,
        is_root: bool,
    ) {
        if let Some(c) = condition {
            self.reduce_expression(c, false);
        }
        for e in [true_expr, false_expr].into_iter().flatten() {
            self.reduce_expression(e, is_root);
        }
        let (Some(t), Some(f)) = (true_expr, false_expr) else {
            return self.set_dt(expr, DataType::unknown());
        };
        let (tt, ft) = (self.dt(t), self.dt(f));
        if tt.unknown || ft.unknown || !Self::checkable(&tt) || !Self::checkable(&ft) {
            return self.set_dt(expr, DataType::unknown());
        }
        if let Some(c) = condition
            && self.node(c).is_constant
            && self.node(t).is_constant
            && self.node(f).is_constant
        {
            self.p.tree[expr].is_constant = true;
            let v = if self.node(c).reduced_value.booleanize() {
                self.node(t).reduced_value.clone()
            } else {
                self.node(f).reduced_value.clone()
            };
            self.p.tree[expr].reduced_value = v;
        }
        let mut result;
        if tt.is_variant() || ft.is_variant() {
            result = DataType {
                kind: TypeKind::Variant,
                ..Default::default()
            };
        } else {
            result = tt.clone();
            if !self.is_type_compatible(&tt, &ft, false) {
                result = ft.clone();
                if !self.is_type_compatible(&ft, &tt, false) {
                    result.kind = TypeKind::Variant;
                    self.warn(expr, "INCOMPATIBLE_TERNARY", vec![]);
                }
            }
        }
        result.type_source = if tt.is_hard_type() && ft.is_hard_type() {
            TypeSource::AnnotatedInferred
        } else {
            TypeSource::Inferred
        };
        self.set_dt(expr, result);
    }

    fn reduce_dictionary(
        &mut self,
        expr: NodeId,
        elements: Vec<(Option<NodeId>, Option<NodeId>)>,
        lua_style: bool,
    ) {
        let mut seen: Vec<(Variant, NodeId)> = Vec::new();
        for (k, v) in elements {
            if let (Some(k), false) = (k, lua_style) {
                self.reduce_expression(k, false);
            }
            if let Some(v) = v {
                self.reduce_expression(v, false);
            }
            let (Some(k), Some(v)) = (k, v) else { continue };
            if self.node(k).is_constant && !self.dt(k).unknown
                || (lua_style && self.node(k).is_constant)
            {
                let key = self.node(k).reduced_value.clone();
                if let Some((_, first)) = seen.iter().find(|(s, _)| s.same_key(&key)) {
                    let line = self.node(*first).start_line;
                    self.push_error(
                        format!(
                            "Key \"{}\" was already used in this dictionary (at line {line}).",
                            key.stringify()
                        ),
                        k,
                    );
                } else {
                    seen.push((key, v));
                }
            }
        }
        let mut t = DataType::builtin(VariantType::Dictionary, TypeSource::AnnotatedExplicit);
        t.is_constant = true;
        self.set_dt(expr, t);
    }

    fn reduce_assignment(
        &mut self,
        expr: NodeId,
        operation: AssignOp,
        assignee: Option<NodeId>,
        value: Option<NodeId>,
    ) {
        self.reduce_assignment_inner(expr, operation, assignee, value);
        if let Some(a) = assignee {
            self.warn_confusable_capture_reassignment(expr, a);
            self.warn_confusable_temporary_modification(expr, a, true);
        }
    }

    /// `CONFUSABLE_CAPTURE_REASSIGNMENT`: a lambda assigns to a local it
    /// captured, which is its own copy.
    fn warn_confusable_capture_reassignment(&mut self, expr: NodeId, assignee: NodeId) {
        let Some(f) = self.current_function else {
            return;
        };
        if self.p.tree.function(f).source_lambda.is_none() || self.p.has_syntax_errors {
            return;
        }
        let mut base = assignee;
        let mut is_subscript = false;
        while let Kind::Subscript { base: Some(b), .. } = self.node(base).kind {
            is_subscript = true;
            base = b;
        }
        let Kind::Identifier {
            name,
            source,
            source_function,
            ..
        } = &self.node(base).kind
        else {
            return;
        };
        let captured = matches!(
            source,
            IdentifierSource::FunctionParameter
                | IdentifierSource::LocalVariable
                | IdentifierSource::LocalIterator
                | IdentifierSource::LocalBind
        ) && *source_function != Some(f);
        if !captured {
            return;
        }
        let name = name.clone();
        let need_warn = if is_subscript {
            let t = self.dt(base);
            !t.unknown
                && t.is_hard_type()
                && match t.kind {
                    TypeKind::Builtin => !is_type_shared(t.builtin_type),
                    TypeKind::Enum => true,
                    _ => false,
                }
        } else {
            true
        };
        if need_warn {
            self.warn(expr, "CONFUSABLE_CAPTURE_REASSIGNMENT", vec![name]);
        }
    }

    /// `warn_confusable_temporary_modification`: a packed array held by a
    /// native property is a copy, so changing it in place changes nothing.
    /// `expr` is the assignment (`current` its assignee) or the subscript.
    fn warn_confusable_temporary_modification(
        &mut self,
        expr: NodeId,
        mut current: NodeId,
        is_assignment: bool,
    ) {
        if self.p.has_syntax_errors {
            return;
        }
        while let Kind::Subscript {
            base: Some(base),
            index,
            is_attribute,
        } = self.node(current).kind
        {
            let bt = self.dt(base);
            if !bt.unknown
                && bt.kind == TypeKind::Builtin
                && !bt.is_meta_type
                && is_packed_array(bt.builtin_type)
            {
                let target = match self.node(base).kind {
                    Kind::Identifier { .. } => {
                        Some((base, self.current_class_instance_type(), false))
                    }
                    Kind::Subscript {
                        base: Some(b),
                        index: Some(attr),
                        is_attribute: true,
                    } => Some((attr, self.dt(b), true)),
                    _ => None,
                };
                if let Some((base_id, scope, explicit)) = target {
                    let name = self.name(base_id);
                    let native = scope.native_type.clone();
                    let is_native_property = !scope.unknown
                        && self.e.class_exists(&native)
                        && matches!(
                            self.lookup_in_class(&scope, &name, explicit),
                            Lookup::Found(hit) if hit.kind == HitKind::NativeProperty
                        );
                    if is_native_property {
                        if is_assignment {
                            self.warn(
                                expr,
                                "CONFUSABLE_TEMPORARY_MODIFICATION",
                                vec![native, name],
                            );
                        } else if is_attribute && let Some(m) = index {
                            let member = self.name(m);
                            let non_const = self
                                .e
                                .builtins
                                .get(bt.builtin_type.name())
                                .and_then(|b| b.methods.get(&member))
                                .is_some_and(|m| !m.flag);
                            if non_const {
                                self.warn(
                                    current,
                                    "CONFUSABLE_TEMPORARY_MODIFICATION",
                                    vec![native, name, member],
                                );
                            }
                        }
                    }
                }
            }
            current = base;
        }
    }

    fn reduce_assignment_inner(
        &mut self,
        expr: NodeId,
        operation: AssignOp,
        assignee: Option<NodeId>,
        value: Option<NodeId>,
    ) {
        if let Some(v) = value {
            self.reduce_expression(v, false);
        }
        if let Some(a) = assignee {
            if let Kind::Identifier {
                source: IdentifierSource::LocalVariable,
                source_node: Some(src),
                ..
            } = self.node(a).kind
                && let Kind::Variable { assignments, .. } = &mut self.p.tree[src].kind
            {
                *assignments += 1;
            }
            // Godot 4.8: assigning to a local or a parameter is not a use.
            if self.counts_usages()
                && let Kind::Identifier {
                    source: IdentifierSource::LocalVariable | IdentifierSource::FunctionParameter,
                    source_node: Some(src),
                    ..
                } = self.node(a).kind
            {
                self.add_usage(src, -1);
            }
            self.reduce_expression(a, false);
        }
        let (Some(a), Some(v)) = (assignee, value) else {
            return self.set_dt(expr, DataType::unknown());
        };
        let assignee_type = self.dt(a);
        if assignee_type.is_constant {
            self.push_error("Cannot assign a new value to a constant.", a);
            return self.set_dt(expr, DataType::unknown());
        }
        if let Kind::Subscript { base: Some(b), .. } = self.node(a).kind {
            // A constant base, unless it's a class (static variables).
            let bt = self.dt(b);
            if (self.node(b).is_constant && !bt.unknown) || self.enum_refs.contains(&b) {
                self.push_error("Cannot assign a new value to a constant.", a);
                return self.set_dt(expr, DataType::unknown());
            }
        }
        if assignee_type.is_read_only && !assignee_type.unknown {
            self.push_error("Cannot assign a new value to a read-only property.", a);
            return self.set_dt(expr, DataType::unknown());
        }
        // A value-type member of a read-only property (`body.center.x`).
        let mut sub = Some(a);
        while let Some(s) = sub
            && let Kind::Subscript { base: Some(b), .. } = self.node(s).kind
        {
            let bt = self.dt(b);
            if bt.unknown || !bt.is_hard_type() || !bt.is_read_only {
                break;
            }
            if bt.kind == TypeKind::Builtin
                && !matches!(
                    bt.builtin_type,
                    VariantType::Object | VariantType::Array | VariantType::Dictionary
                )
            {
                self.push_error("Cannot assign a new value to a read-only property.", a);
                return self.set_dt(expr, DataType::unknown());
            }
            sub = Some(b);
        }
        if assignee_type.unknown {
            return self.set_dt(expr, DataType::unknown());
        }
        if !Self::checkable(&assignee_type) {
            return self.set_dt(expr, DataType::unknown());
        }
        if assignee_type.is_hard_type()
            && matches!(
                self.node(v).kind,
                Kind::Array { .. } | Kind::Dictionary { .. }
            )
        {
            self.update_literal_element_types(v, &assignee_type);
        }
        if operation == AssignOp::None && assignee_type.is_hard_type() && self.node(v).is_constant {
            self.update_const_expression_builtin_type(v, &assignee_type, "assign");
        }
        let value_type = self.dt(v);
        if value_type.unknown || !Self::checkable(&value_type) {
            // Godot may downgrade a weak variable given a value the port
            // can't type: its type isn't followed after this.
            if !assignee_type.is_hard_type() && !assignee_type.is_variant() {
                self.set_source_type(a, DataType::unknown());
            }
            return self.set_dt(expr, DataType::unknown());
        }
        let assignee_is_variant = assignee_type.is_variant();
        let assignee_is_hard = assignee_type.is_hard_type();
        let assigned_is_variant = value_type.is_variant();
        let assigned_is_hard = value_type.is_hard_type();
        let mut compatible = true;
        let mut op_type = value_type.clone();
        if let (Some(bop), false) = (assign_op(operation), op_type.is_variant()) {
            let (t, valid) =
                self.get_operation_type(op_name(bop), &assignee_type, Some(&value_type));
            op_type = t;
            compatible = valid;
            if !assignee_is_variant && !compatible && !assigned_is_variant {
                self.push_error(
                    format!(
                        "Invalid operands \"{}\" and \"{}\" for assignment operator.",
                        assignee_type, value_type
                    ),
                    expr,
                );
            }
        }
        self.set_dt(expr, op_type.clone());
        // Godot's `downgrades_assignee` and `downgrades_assigned`: a weak
        // variable given a value of another type becomes a Variant.
        let mut downgrades_assignee = false;
        let mut downgrades_assigned = false;
        if assign_op(operation).is_some()
            && !value_type.is_variant()
            && !assignee_is_variant
            && compatible
            && op_type.type_source == TypeSource::Undetected
            && !assigned_is_variant
        {
            downgrades_assignee = !assignee_is_hard;
            downgrades_assigned = !assigned_is_hard;
        }
        if !assignee_is_variant {
            if assignee_is_hard && !assigned_is_hard {
                downgrades_assigned = downgrades_assigned
                    || (!assigned_is_variant
                        && !self.is_type_compatible(&assignee_type, &op_type, true));
            } else if compatible
                && !assignee_is_hard
                && (op_type.is_variant()
                    || !self.is_type_compatible(&assignee_type, &op_type, false))
            {
                downgrades_assignee = true;
            }
        }
        if downgrades_assignee {
            self.downgrade_node_type_source(a);
        }
        if downgrades_assigned {
            self.downgrade_node_type_source(v);
        }
        if !assignee_is_variant && assignee_is_hard && !assigned_is_hard && !assigned_is_variant {
            // Only for its warning.
            self.is_type_compatible_at(&assignee_type, &op_type, true, v);
        }
        if !assignee_is_variant
            && !(assignee_is_hard && !assigned_is_hard)
            && compatible
            && !op_type.is_variant()
            && !self.is_type_compatible_at(&assignee_type, &op_type, assignee_is_hard, v)
            && assignee_is_hard
            && !self.is_type_compatible(&op_type, &assignee_type, false)
        {
            self.push_error(
                format!(
                    "Value of type \"{}\" cannot be assigned to a variable of type \"{}\".",
                    value_type, assignee_type
                ),
                v,
            );
        }
        if assignee_type.is_hard_type()
            && assignee_type.builtin_type == VariantType::Int
            && value_type.builtin_type == VariantType::Float
        {
            self.warn(v, "NARROWING_CONVERSION", vec![]);
        }
        if let (
            Some(bop),
            Kind::Identifier {
                source: IdentifierSource::LocalVariable,
                source_node: Some(src),
                name,
                ..
            },
        ) = (assign_op(operation), &self.node(a).kind)
            && let Kind::Variable { assignments: 1, .. } = self.node(*src).kind
        {
            let name = name.clone();
            self.warn(
                expr,
                "UNASSIGNED_VARIABLE_OP_ASSIGN",
                vec![name, op_name(bop).to_string()],
            );
        }
    }

    fn reduce_type_test(
        &mut self,
        expr: NodeId,
        operand: Option<NodeId>,
        test_type: Option<NodeId>,
    ) {
        self.set_dt(
            expr,
            DataType::builtin(VariantType::Bool, TypeSource::AnnotatedExplicit),
        );
        let (Some(o), Some(t)) = (operand, test_type) else {
            return;
        };
        self.reduce_expression(o, false);
        let tt = self.resolve_datatype(t);
        let ot = self.dt(o);
        if tt.unknown || ot.unknown || !Self::checkable(&tt) || !Self::checkable(&ot) {
            return;
        }
        if self.node(o).is_constant {
            if !self.is_type_compatible(&tt, &ot, false) {
                self.push_error(
                    format!(
                        "Expression is of type \"{}\" so it can't be of type \"{}\".",
                        ot, tt
                    ),
                    o,
                );
            }
            return;
        }
        if !self.is_type_compatible(&tt, &ot, false) && !self.is_type_compatible(&ot, &tt, false) {
            if ot.is_hard_type() {
                self.push_error(
                    format!(
                        "Expression is of type \"{}\" so it can't be of type \"{}\".",
                        ot, tt
                    ),
                    o,
                );
            } else {
                self.downgrade_node_type_source(o);
            }
        }
    }

    /// Godot's `downgrade_node_type_source`: the variable, parameter or
    /// loop variable an expression names (`x`, `obj.x`) is a Variant from
    /// now on, as its weak type turned out wrong.
    fn downgrade_node_type_source(&mut self, expr: NodeId) {
        // A Variant with no type source, as Godot's default `DataType`.
        let variant = DataType {
            kind: TypeKind::Variant,
            type_source: TypeSource::Undetected,
            ..Default::default()
        };
        self.set_source_type(expr, variant);
    }

    /// Sets the type of the variable, parameter or iterator `expr` reads,
    /// as `downgrade_node_type_source` does.
    fn set_source_type(&mut self, expr: NodeId, datatype: DataType) {
        let identifier = match self.node(expr).kind {
            Kind::Identifier { .. } => expr,
            Kind::Subscript {
                is_attribute: true,
                index: Some(attribute),
                ..
            } => attribute,
            _ => return,
        };
        let source = match self.node(identifier).kind {
            Kind::Identifier {
                source:
                    IdentifierSource::MemberVariable
                    | IdentifierSource::FunctionParameter
                    | IdentifierSource::LocalVariable
                    | IdentifierSource::LocalIterator,
                source_node: Some(source),
                ..
            } => source,
            // A member of this script, by its bare name.
            _ if identifier == expr => match self.member_variable_of(identifier) {
                Some(member) => member,
                None => return,
            },
            _ => return,
        };
        let declared = self.dt(source);
        self.p.declared_types.entry(source).or_insert(declared);
        self.set_dt(source, datatype);
    }

    /// A type named in the extension API, for an argument or a return
    /// value (`type_from_property`): "void" is a hard `null`, "Variant" a
    /// hard Variant, "enum::C.E" an enum, "typedarray::T" a typed array.
    fn engine_type(&self, name: &str) -> DataType {
        let hard = TypeSource::AnnotatedExplicit;
        match name {
            "void" => return DataType::builtin(VariantType::Nil, hard),
            "Variant" => {
                return DataType {
                    kind: TypeKind::Variant,
                    type_source: hard,
                    ..Default::default()
                };
            }
            _ => {}
        }
        if let Some(e) = name.strip_prefix("enum::") {
            return self.engine_enum_type(e, false);
        }
        if name.starts_with("bitfield::") {
            return DataType::builtin(VariantType::Int, hard);
        }
        if let Some(t) = name.strip_prefix("typedarray::") {
            let mut r = DataType::builtin(VariantType::Array, hard);
            let elem = self.engine_type(t);
            if elem.unknown {
                return DataType::unknown();
            }
            r.set_container_element_type(0, elem);
            return r;
        }
        if let Some(kv) = name.strip_prefix("typeddictionary::") {
            let mut r = DataType::builtin(VariantType::Dictionary, hard);
            let mut parts = kv.splitn(2, ';');
            for i in 0..2 {
                let t = self.engine_type(parts.next().unwrap_or(""));
                if t.unknown {
                    return DataType::unknown();
                }
                if t.kind != TypeKind::Variant {
                    r.set_container_element_type(i, t);
                }
            }
            return r;
        }
        if let Some(t) = VariantType::from_name(name) {
            return DataType::builtin(t, hard);
        }
        if name == "Object" || self.e.class_exists(name) {
            return DataType::native(name, hard);
        }
        DataType::unknown()
    }

    /// `make_enum_type` for an enum of the engine: "Error", "Node.ProcessMode",
    /// "Variant.Type", "Vector3.Axis".
    /// With `meta`, the enum itself (`make_*_enum_type` with `p_meta`): a
    /// pseudo type, not a Dictionary.
    fn engine_enum_type(&self, qualified: &str, meta: bool) -> DataType {
        let (base, name) = match qualified.rsplit_once('.') {
            Some((b, n)) if !self.e.global_enums.contains(qualified) => (b, n),
            _ => ("", qualified),
        };
        let values = if base.is_empty() {
            self.e.global_enum_members.get(qualified)
        } else if let Some(c) = self.e.classes.get(base) {
            c.enum_members.get(name)
        } else {
            self.e
                .builtins
                .get(base)
                .and_then(|b| b.enum_members.get(name))
        };
        let Some(values) = values else {
            return DataType::unknown();
        };
        DataType {
            kind: TypeKind::Enum,
            builtin_type: if meta {
                VariantType::Nil
            } else {
                VariantType::Int
            },
            type_source: TypeSource::AnnotatedExplicit,
            enum_type: name.to_string(),
            native_type: qualified.to_string(),
            enum_values: values.clone(),
            is_meta_type: meta,
            is_pseudo_type: meta,
            is_constant: meta,
            ..Default::default()
        }
    }

    /// `make_native_enum_type`: the enum `name` of `native` or of the parent
    /// that declares it.
    fn native_enum_type(&self, name: &str, native: &str, meta: bool) -> DataType {
        match self.native_has(native.to_string(), |i| i.enums.contains(name)) {
            Some(owner) => self.engine_enum_type(&format!("{owner}.{name}"), meta),
            None => DataType::unknown(),
        }
    }

    fn sig_from_engine(&self, m: &crate::engine::Method, ignore_args_if_vararg: bool) -> Sig {
        let params = if ignore_args_if_vararg && m.is_vararg {
            Vec::new()
        } else {
            m.args.iter().map(|a| self.engine_type(a)).collect()
        };
        Sig {
            ret: self.engine_type(&m.ret),
            params,
            defaults: m.defaults,
            vararg: m.is_vararg,
            is_static: m.is_static,
            is_virtual: false,
            is_abstract: false,
            is_coroutine: false,
        }
    }

    /// GDScript's own utility functions (`GDScriptUtilityFunctions`).
    fn gdscript_function_sig(&self, name: &str) -> Option<Sig> {
        let b = |t| DataType::builtin(t, TypeSource::AnnotatedExplicit);
        let var = DataType {
            kind: TypeKind::Variant,
            type_source: TypeSource::AnnotatedExplicit,
            ..Default::default()
        };
        use VariantType as V;
        let (ret, params, defaults, vararg): (DataType, Vec<DataType>, usize, bool) = match name {
            "convert" => (var.clone(), vec![var.clone(), b(V::Int)], 0, false),
            "type_exists" => (b(V::Bool), vec![b(V::StringName)], 0, false),
            "char" => (b(V::String), vec![b(V::Int)], 0, false),
            "ord" => (b(V::Int), vec![b(V::String)], 0, false),
            "range" => (b(V::Array), vec![], 0, true),
            "load" => (
                DataType::native("Resource", TypeSource::AnnotatedExplicit),
                vec![b(V::String)],
                0,
                false,
            ),
            "inst_to_dict" => (
                b(V::Dictionary),
                vec![DataType::native("Object", TypeSource::AnnotatedExplicit)],
                0,
                false,
            ),
            "dict_to_inst" => (
                DataType::native("Object", TypeSource::AnnotatedExplicit),
                vec![b(V::Dictionary)],
                0,
                false,
            ),
            "Color8" => (b(V::Color), vec![b(V::Int); 4], 1, false),
            "print_debug" => (b(V::Nil), vec![], 0, true),
            "print_stack" => (b(V::Nil), vec![], 0, false),
            "get_stack" => (b(V::Array), vec![], 0, false),
            "len" => (b(V::Int), vec![var.clone()], 0, false),
            "is_instance_of" => (b(V::Bool), vec![var.clone(), var], 0, false),
            _ => return None,
        };
        Some(Sig {
            ret,
            params,
            defaults,
            vararg,
            is_static: true,
            is_virtual: false,
            is_abstract: false,
            is_coroutine: false,
        })
    }

    /// `get_function_signature`.
    fn get_function_signature(
        &mut self,
        call: NodeId,
        is_constructor: bool,
        base: &DataType,
        function: &str,
    ) -> SigLookup {
        if base.unknown {
            return SigLookup::Unknown;
        }
        match base.kind {
            TypeKind::Builtin => {
                let Some(info) = self.e.builtins.get(base.builtin_type.name()) else {
                    return SigLookup::Unknown;
                };
                return match info.methods.get(function) {
                    Some(m) => SigLookup::Found(Box::new(self.sig_from_engine(m, false))),
                    None => SigLookup::NotFound,
                };
            }
            TypeKind::Native | TypeKind::Class => {}
            _ => return SigLookup::Unknown,
        }
        let native = base.native_type.clone();
        if !native.is_empty() && !self.e.class_exists(&native) {
            return SigLookup::Unknown;
        }
        // `ClassDB::is_abstract`: every class of the API that can't be
        // instantiated and isn't a singleton (checked against Godot 4.7.2).
        if is_constructor
            && !native.is_empty()
            && !self.e.classes[&native].instantiable
            && !self.e.singletons.contains(&native)
        {
            let msg = match base.kind {
                TypeKind::Class => {
                    let file = base.class_fqcn.rsplit('/').next().unwrap_or("");
                    format!(
                        "Class \"{file}\" cannot be constructed as it is based on abstract native class \"{native}\"."
                    )
                }
                _ => format!("Native class \"{native}\" cannot be constructed as it is abstract."),
            };
            self.push_error(msg, call);
            return SigLookup::Error;
        }
        let function_name = if is_constructor { "_init" } else { function };
        if base.kind == TypeKind::Class {
            let mut t = base.clone();
            for _ in 0..64 {
                if t.unknown {
                    return SigLookup::Unknown;
                }
                if t.kind != TypeKind::Class {
                    break;
                }
                let Some(c) = self.class_ref(&t) else {
                    return SigLookup::Unknown;
                };
                let member = self.class_data_of(&c).get_member(function_name).cloned();
                if let Some(m) = member {
                    if m.kind != MemberKind::Function {
                        self.push_error(
                            format!("Member \"{function_name}\" is not a function."),
                            call,
                        );
                        return SigLookup::Error;
                    }
                    let mut in_cycle = false;
                    // The name of the call: its callee's, or the call's
                    // own text when it has no base (`f()`).
                    let at = match self.node(call).kind {
                        Kind::Call {
                            callee: Some(callee),
                            ..
                        } => match self.node(callee).kind {
                            Kind::Subscript {
                                index: Some(index),
                                is_attribute: true,
                                ..
                            } => index,
                            _ => callee,
                        },
                        _ => call,
                    };
                    if !is_constructor {
                        let script = c.script.clone();
                        self.record_member_ref(at, script.as_deref(), m.node);
                    }
                    match &c.script {
                        None => {
                            in_cycle = self.function_cycle(m.node, function_name, call);
                            self.resolve_function_signature(m.node);
                        }
                        Some(script) => self.external_member(script, m.node, function_name, call),
                    }
                    let tree = self.tree_of(&c);
                    let f = tree.function(m.node);
                    let mut params = Vec::new();
                    let mut defaults = 0;
                    for &param in &f.parameters {
                        let mut pt = tree[param].datatype.clone();
                        if !pt.is_set() && !pt.unknown {
                            pt = DataType::unknown();
                        }
                        params.push(pt);
                        if matches!(&tree[param].kind, Kind::Parameter(a) if a.initializer.is_some())
                        {
                            defaults += 1;
                        }
                    }
                    let mut ret = if is_constructor {
                        base.clone()
                    } else if c.script.is_none()
                        && let Some(t) = self.inferred_returns.get(&m.node)
                    {
                        t.clone()
                    } else {
                        tree[m.node].datatype.clone()
                    };
                    if in_cycle {
                        // The call has no type (`resolve_class_member`).
                        ret = DataType {
                            kind: TypeKind::Resolving,
                            ..Default::default()
                        };
                    } else if !ret.is_set() && !ret.unknown {
                        ret = DataType::unknown();
                    }
                    ret.is_meta_type = false;
                    return SigLookup::Found(Box::new(Sig {
                        ret,
                        params,
                        defaults,
                        vararg: f.rest_parameter.is_some(),
                        is_static: is_constructor || f.is_static,
                        is_virtual: false,
                        is_abstract: f.is_abstract,
                        is_coroutine: f.is_coroutine,
                    }));
                }
                t = self.class_data_of(&c).base_type.clone();
            }
            if base.is_meta_type
                && !is_constructor
                && let Some(m) = self.native_method("GDScript", function_name)
            {
                return SigLookup::Found(Box::new(self.sig_from_engine(&m, false)));
            }
            if native.is_empty() {
                return SigLookup::Unknown;
            }
        }
        if is_constructor {
            // Native types always have a default constructor.
            let mut ret = base.clone();
            ret.type_source = TypeSource::AnnotatedExplicit;
            ret.is_meta_type = false;
            ret.is_constant = false;
            return SigLookup::Found(Box::new(Sig {
                ret,
                params: Vec::new(),
                defaults: 0,
                vararg: false,
                is_static: true,
                is_virtual: false,
                is_abstract: false,
                is_coroutine: false,
            }));
        }
        if let Some(m) = self.native_method(&native, function_name) {
            let mut sig = self.sig_from_engine(&m, false);
            sig.is_virtual = m.flag;
            if self.e.singletons.contains(&native) {
                sig.is_static = true;
            }
            return SigLookup::Found(Box::new(sig));
        }
        if function_name == "_init" {
            // Object's virtual constructor, left out of the extension API.
            return SigLookup::Found(Box::new(Sig {
                ret: DataType::builtin(VariantType::Nil, TypeSource::AnnotatedExplicit),
                params: Vec::new(),
                defaults: 0,
                vararg: false,
                is_static: false,
                is_virtual: true,
                is_abstract: false,
                is_coroutine: false,
            }));
        }
        // Object's other virtual methods (`BIND_OBJ_CORE_METHOD`, the same
        // in Godot 4.6 to 4.8) aren't in the extension API; Godot finds them.
        if matches!(
            function_name,
            "_get"
                | "_get_property_list"
                | "_iter_get"
                | "_iter_init"
                | "_iter_next"
                | "_notification"
                | "_property_can_revert"
                | "_property_get_revert"
                | "_set"
                | "_to_string"
                | "_validate_property"
        ) {
            return SigLookup::Unknown;
        }
        SigLookup::NotFound
    }

    /// A native class's method, walking up its parents.
    fn native_method(&self, class: &str, name: &str) -> Option<crate::engine::Method> {
        let owner = self.native_has(class.to_string(), |i| i.methods.contains_key(name))?;
        Some(self.e.classes[&owner].methods[name].clone())
    }

    /// Whether `expr` preloads something other than a script: a resource,
    /// never a type, whether or not its class is known.
    fn preloads_a_resource(&self, expr: NodeId) -> bool {
        match &self.node(expr).kind {
            Kind::Preload { resolved_path, .. } => {
                let extension = resolved_path.rsplit_once('.').map_or("", |(_, e)| e);
                !resolved_path.is_empty() && !matches!(extension, "gd" | "cs")
            }
            _ => false,
        }
    }

    /// `validate_call_arg`.
    fn validate_call_arg(
        &mut self,
        call: NodeId,
        function_name: &str,
        sig: &Sig,
        arguments: &[NodeId],
    ) {
        let required = sig.params.len().saturating_sub(sig.defaults);
        if arguments.len() < required {
            self.push_error(
                format!(
                    "Too few arguments for \"{function_name}()\" call. Expected at least {required} but received {}.",
                    arguments.len()
                ),
                call,
            );
        }
        if !sig.vararg && arguments.len() > sig.params.len() {
            self.push_error(
                format!(
                    "Too many arguments for \"{function_name}()\" call. Expected at most {} but received {}.",
                    sig.params.len(),
                    arguments.len()
                ),
                arguments[sig.params.len()],
            );
        }
        for (i, (&arg, par)) in arguments.iter().zip(sig.params.iter()).enumerate() {
            if par.unknown || !Self::checkable(par) {
                continue;
            }
            if par.is_hard_type() && self.node(arg).is_constant {
                self.update_const_expression_builtin_type(arg, par, "pass");
            }
            let at = self.dt(arg);
            if at.unknown || !Self::checkable(&at) {
                continue;
            }
            if at.is_variant() || !at.is_hard_type() {
                if !(par.is_hard_type() && par.is_variant()) {
                    self.warn(
                        arg,
                        "UNSAFE_CALL_ARGUMENT",
                        vec![
                            (i + 1).to_string(),
                            "function".into(),
                            function_name.to_string(),
                            par.to_string(),
                            at.to_string_strict(),
                        ],
                    );
                }
            } else if par.is_hard_type() && !self.is_type_compatible(par, &at, true) {
                if !self.is_type_compatible(&at, par, false) {
                    self.push_error(
                        format!(
                            "Invalid argument for \"{function_name}()\" function: argument {} should be \"{par}\" but is \"{at}\".",
                            i + 1
                        ),
                        arg,
                    );
                } else {
                    self.warn(
                        arg,
                        "UNSAFE_CALL_ARGUMENT",
                        vec![
                            (i + 1).to_string(),
                            "function".into(),
                            function_name.to_string(),
                            par.to_string(),
                            at.to_string_strict(),
                        ],
                    );
                }
            } else if par.kind == TypeKind::Builtin
                && par.builtin_type == VariantType::Int
                && at.kind == TypeKind::Builtin
                && at.builtin_type == VariantType::Float
            {
                self.warn(arg, "NARROWING_CONVERSION", vec![function_name.to_string()]);
            }
        }
    }

    /// `Variant::call_utility_function` on constants checks the argument
    /// count first, with the same messages as `validate_call_arg`. Whether
    /// the count is right.
    fn utility_argument_count_on_constants(
        &mut self,
        call: NodeId,
        function_name: &str,
        sig: &Sig,
        arguments: &[NodeId],
    ) -> bool {
        if sig.vararg {
            // `min` and `max`, Godot's variadic math functions, take two
            // arguments at least.
            if matches!(function_name, "min" | "max") && arguments.len() < 2 {
                self.push_error(
                    format!(
                        "Too few arguments for \"{function_name}()\" call. Expected at least 2 but received {}.",
                        arguments.len()
                    ),
                    call,
                );
                return false;
            }
            return true;
        }
        let expected = sig.params.len();
        let required = expected.saturating_sub(sig.defaults);
        if arguments.len() < required {
            self.push_error(
                format!(
                    "Too few arguments for \"{function_name}()\" call. Expected at least {required} but received {}.",
                    arguments.len()
                ),
                call,
            );
            return false;
        }
        if arguments.len() > expected {
            self.push_error(
                format!(
                    "Too many arguments for \"{function_name}()\" call. Expected at most {expected} but received {}.",
                    arguments.len()
                ),
                call,
            );
            return false;
        }
        true
    }

    /// The checks Godot's utility functions make when called on constants
    /// (the call itself, while analyzing), for those whose outcome only
    /// depends on the arguments' types. Whether the call succeeds.
    fn call_utility_on_constants(&mut self, function_name: &str, arguments: &[NodeId]) -> bool {
        use VariantType::*;
        // On numbers, `min`, `max`, `clamp` and the math functions taking
        // `int` or `float` succeed: Godot folds them.
        let numeric = |t: &DataType| {
            !t.unknown
                && t.is_hard_type()
                && (t.kind == TypeKind::Enum
                    || t.kind == TypeKind::Builtin && matches!(t.builtin_type, Int | Float))
        };
        let takes_numbers = matches!(function_name, "min" | "max" | "clamp")
            || MATH_UTILITIES.contains(&function_name)
                && self
                    .e
                    .utility_functions
                    .get(function_name)
                    .is_some_and(|m| {
                        !m.is_vararg && m.args.iter().all(|a| a == "int" || a == "float")
                    });
        if takes_numbers && !arguments.is_empty() && arguments.iter().all(|a| numeric(&self.dt(*a)))
        {
            return true;
        }
        if let Some((i, expected)) = self.invalid_math_argument(function_name, arguments) {
            let t = self.dt(arguments[i]);
            self.push_error(
                format!(
                    "Invalid argument for \"{function_name}()\" function: argument {} should be \"{expected}\" but is \"{t}\".",
                    i + 1
                ),
                arguments[i],
            );
            return false;
        }
        let [arg] = arguments else {
            return false;
        };
        let t = self.dt(*arg);
        if t.unknown || t.kind != TypeKind::Builtin || !t.is_hard_type() {
            return false;
        }
        let ty = t.builtin_type;
        let message = match function_name {
            "floor" | "ceil" | "round" | "abs" | "sign" => {
                if matches!(
                    ty,
                    Int | Float | Vector2 | Vector2i | Vector3 | Vector3i | Vector4 | Vector4i
                ) {
                    return true;
                }
                r#"Argument "x" must be "int", "float", "Vector2", "Vector2i", "Vector3", "Vector3i", "Vector4", or "Vector4i"."#.to_string()
            }
            "len" => {
                if matches!(ty, String | StringName | Dictionary | Array) || is_type_shared(ty) {
                    return true;
                }
                format!("Value of type '{}' can't provide a length.", ty.name())
            }
            // Godot 4.8 (GH-120049).
            "char" if self.rules().checks_char_code => {
                let Variant::Int(code) = self.node(*arg).reduced_value else {
                    return true;
                };
                if code > 0 && (code & 0xFFFF_F800) != 0xD800 && code <= 0x10FFFF {
                    return true;
                }
                format!("{code} is not a valid character code.")
            }
            _ => return false,
        };
        self.push_error(
            format!("Invalid argument for \"{function_name}()\" function: {message}"),
            *arg,
        );
        false
    }

    /// The first argument a math utility function called on constants
    /// refuses, with the type it wanted: `None` when they all pass, or
    /// when one's type isn't known (Godot stops at the first refused).
    fn invalid_math_argument(
        &self,
        function_name: &str,
        arguments: &[NodeId],
    ) -> Option<(usize, String)> {
        use VariantType::*;
        let types: Vec<DataType> = arguments.iter().map(|a| self.dt(*a)).collect();
        let known = |t: &DataType| {
            !t.unknown && t.is_hard_type() && matches!(t.kind, TypeKind::Builtin | TypeKind::Enum)
        };
        let builtin = |t: &DataType| {
            if t.kind == TypeKind::Enum {
                Int
            } else {
                t.builtin_type
            }
        };
        match function_name {
            // `VariantUtilityFunctions::max`: each must be an int or a float.
            "min" | "max" if types.len() >= 2 => {
                for (i, t) in types.iter().enumerate() {
                    if !known(t) {
                        return None;
                    }
                    if !matches!(builtin(t), Int | Float) {
                        return Some((i, "float".into()));
                    }
                }
                None
            }
            // `clamp`: `x < min` first, whatever the values.
            "clamp" if types.len() == 3 => {
                let (x, min) = (&types[0], &types[1]);
                if !known(x) || !known(min) {
                    return None;
                }
                let (xt, mt) = (builtin(x).name(), builtin(min).name());
                self.e
                    .operator_return("<", xt, mt)
                    .is_none()
                    .then(|| (1, xt.to_string()))
            }
            _ if MATH_UTILITIES.contains(&function_name) => {
                let m = self.e.utility_functions.get(function_name)?;
                if m.is_vararg
                    || m.args.len() != types.len()
                    || !m.args.iter().all(|a| a == "int" || a == "float")
                {
                    return None;
                }
                // `VariantCasterAndValidate`: a number or a bool converts.
                for (i, t) in types.iter().enumerate() {
                    if !known(t) {
                        return None;
                    }
                    if !matches!(builtin(t), Int | Float | Bool) {
                        return Some((i, m.args[i].clone()));
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// `Variant::construct` on constant arguments, for the one case the
    /// port can decide without the values: a typed constant holding `null`
    /// (its initializer failed), where no constructor of that many
    /// arguments takes `null` (`Variant` or `Object`) at its place.
    fn construct_with_nil_constants(
        &mut self,
        call: NodeId,
        builtin: VariantType,
        function_name: &str,
        arguments: &[NodeId],
        types: &[DataType],
    ) {
        let nil_at: Vec<usize> = (0..arguments.len())
            .filter(|&i| {
                let t = &types[i];
                self.p.nil_values.contains(&arguments[i])
                    && !t.unknown
                    && t.kind == TypeKind::Builtin
                    && t.builtin_type != VariantType::Nil
                    && !t.is_meta_type
            })
            .collect();
        if nil_at.is_empty() {
            return;
        }
        let Some(info) = self.e.builtins.get(builtin.name()) else {
            return;
        };
        let takes_nil = |name: &str| !matches!(VariantType::from_name(name), Some(t) if t != VariantType::Object && t != VariantType::Nil);
        let fails = info
            .constructors
            .iter()
            .filter(|c| c.len() == arguments.len())
            .all(|c| nil_at.iter().any(|&i| !takes_nil(&c[i])));
        if !fails {
            return;
        }
        let signature: Vec<String> = types.iter().map(|t| t.to_string()).collect();
        let callee = match &self.node(call).kind {
            Kind::Call {
                callee: Some(c), ..
            } => *c,
            _ => call,
        };
        self.push_error(
            format!(
                "No constructor of \"{function_name}\" matches the signature \"{function_name}({})\".",
                signature.join(", ")
            ),
            callee,
        );
    }

    /// `Variant::construct` on constant arguments of known built-in types:
    /// a constructor with as many arguments, each of which converts
    /// strictly, or "No constructor matches". (Nil arguments are
    /// [`Self::construct_with_nil_constants`]'s.)
    fn construct_on_constants(
        &mut self,
        call: NodeId,
        builtin: VariantType,
        function_name: &str,
        types: &[DataType],
    ) {
        let known = |t: &DataType| {
            !t.unknown
                && t.kind == TypeKind::Builtin
                && !t.is_meta_type
                && t.builtin_type != VariantType::Nil
        };
        if types.is_empty() || !types.iter().all(known) {
            return;
        }
        if types.len() == 1 && types[0].builtin_type == builtin {
            return;
        }
        let Some(info) = self.e.builtins.get(builtin.name()) else {
            return;
        };
        let matches = info.constructors.iter().any(|ctor| {
            ctor.len() == types.len()
                && ctor
                    .iter()
                    .zip(types)
                    .all(|(par, arg)| match VariantType::from_name(par) {
                        Some(to) => can_convert_strict(arg.builtin_type, to),
                        // "Variant" and the like take anything.
                        None => true,
                    })
        });
        if matches {
            return;
        }
        let signature: Vec<String> = types
            .iter()
            .map(|t| t.builtin_type.name().to_string())
            .collect();
        self.push_error(
            format!(
                "No constructor of \"{function_name}\" matches the signature \"{function_name}({})\".",
                signature.join(", ")
            ),
            call,
        );
    }

    fn reduce_builtin_constructor(
        &mut self,
        call: NodeId,
        builtin: VariantType,
        function_name: &str,
        arguments: &[NodeId],
        all_constant: bool,
    ) -> DataType {
        let call_type = DataType::builtin(builtin, TypeSource::AnnotatedExplicit);
        let types: Vec<DataType> = arguments.iter().map(|a| self.dt(*a)).collect();
        if all_constant && !is_type_shared(builtin) {
            self.construct_with_nil_constants(call, builtin, function_name, arguments, &types);
            self.construct_on_constants(call, builtin, function_name, &types);
        }
        if all_constant || types.iter().any(|t| t.unknown || !Self::checkable(t)) {
            // Godot constructs constant values while analyzing: not ported.
            return call_type;
        }
        if arguments.len() == 1 {
            let at = &types[0];
            if at.is_hard_type() && !at.is_variant() {
                if at.kind == TypeKind::Builtin && at.builtin_type == builtin {
                    return call_type;
                }
            } else {
                let mut convertible: Vec<&str> = crate::types::ALL_VARIANT_TYPES
                    .iter()
                    .filter(|(t, _)| *t != builtin && can_convert_strict(*t, builtin))
                    .map(|(_, n)| *n)
                    .collect();
                // `Variant::can_convert_strict` from Nil to Object.
                convertible.retain(|n| *n != "Nil");
                let mut expected = function_name.to_string();
                if convertible.len() == 1 {
                    expected += &format!("\" or \"{}", convertible[0]);
                } else if convertible.len() >= 2 {
                    for t in &convertible[..convertible.len() - 1] {
                        expected += &format!("\", \"{t}");
                    }
                    expected += &format!("\", or \"{}", convertible[convertible.len() - 1]);
                }
                self.warn(
                    arguments[0],
                    "UNSAFE_CALL_ARGUMENT",
                    vec![
                        "1".into(),
                        "constructor".into(),
                        function_name.to_string(),
                        expected,
                        "Variant".into(),
                    ],
                );
                return call_type;
            }
        }
        let Some(info) = self.e.builtins.get(builtin.name()) else {
            return call_type;
        };
        let constructors = info.constructors.clone();
        for ctor in &constructors {
            if arguments.len() != ctor.len() {
                // Built-in constructors have no default arguments.
                continue;
            }
            let pars: Vec<DataType> = ctor.iter().map(|a| self.engine_type(a)).collect();
            if pars.iter().any(|p| p.unknown) {
                return call_type;
            }
            let matches = pars
                .iter()
                .zip(&types)
                .all(|(p, a)| self.is_type_compatible(p, a, true));
            if !matches {
                continue;
            }
            for (i, (p, a)) in pars.iter().zip(&types).enumerate() {
                if p.builtin_type == VariantType::Int
                    && a.builtin_type == VariantType::Float
                    && builtin != VariantType::Int
                {
                    self.warn(
                        call,
                        "NARROWING_CONVERSION",
                        vec![function_name.to_string()],
                    );
                }
                if self.node(arguments[i]).is_constant {
                    self.update_const_expression_builtin_type(arguments[i], p, "pass");
                }
                if !(p.is_variant() && p.is_hard_type()) && (a.is_variant() || !a.is_hard_type()) {
                    self.warn(
                        arguments[i],
                        "UNSAFE_CALL_ARGUMENT",
                        vec![
                            (i + 1).to_string(),
                            "constructor".into(),
                            function_name.to_string(),
                            p.to_string(),
                            a.to_string_strict(),
                        ],
                    );
                }
            }
            return call_type;
        }
        let signature = types
            .iter()
            .map(|t| t.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        self.push_error(
            format!("No constructor of \"{function_name}\" matches the signature \"{function_name}({signature})\"."),
            call,
        );
        call_type
    }

    #[allow(clippy::too_many_arguments)]
    fn reduce_call(
        &mut self,
        expr: NodeId,
        callee: Option<NodeId>,
        arguments: Vec<NodeId>,
        function_name: String,
        is_super: bool,
        is_root: bool,
        is_await: bool,
    ) {
        let frees_self = function_name == "free"
            && self.rules().self_free_is_an_error
            && callee.is_some_and(|c| {
                matches!(
                    self.node(c).kind,
                    Kind::Subscript { base: Some(b), is_attribute: true, .. }
                        if matches!(self.node(b).kind, Kind::SelfNode { .. })
                )
            });
        self.reduce_call_inner(
            expr,
            callee,
            arguments,
            function_name,
            is_super,
            is_root,
            is_await,
        );
        // Godot 4.8.
        if frees_self {
            self.push_error(
                "Calling \"self.free()\" can lead to bugs and crashes. Consider using \"queue_free()\" instead.",
                expr,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn reduce_call_inner(
        &mut self,
        expr: NodeId,
        callee: Option<NodeId>,
        arguments: Vec<NodeId>,
        function_name: String,
        is_super: bool,
        is_root: bool,
        is_await: bool,
    ) {
        let mut all_constant = true;
        for a in &arguments {
            self.reduce_expression(*a, false);
            all_constant &= self.node(*a).is_constant || self.opaque_constants.contains(a);
        }
        // `emit_signal("x")`, `connect("x", ...)`: implicit uses of a signal.
        if matches!(
            function_name.as_str(),
            "emit_signal" | "connect" | "disconnect"
        ) && let Some(first) = arguments.first()
            && let Some(s) = self.node(*first).reduced_value.as_str().map(str::to_string)
        {
            self.count_member_usage(&s);
        }
        let callee_is_identifier =
            callee.is_some_and(|c| matches!(self.node(c).kind, Kind::Identifier { .. }));

        if !is_super && callee_is_identifier {
            if function_name == "Object" {
                self.push_error(
                    "Invalid constructor \"Object()\", use \"Object.new()\" instead.",
                    expr,
                );
                return self.set_dt(expr, DataType::unknown());
            }
            if let Some(t) = VariantType::from_name(&function_name) {
                // `Signal(self, "my_signal")` is an implicit use of the signal.
                if t == VariantType::Signal
                    && arguments.len() >= 2
                    && matches!(self.node(arguments[0]).kind, Kind::SelfNode { .. })
                    && let Some(s) = self
                        .node(arguments[1])
                        .reduced_value
                        .as_str()
                        .map(str::to_string)
                {
                    self.count_member_usage(&s);
                }
                // Godot 4.8 checks a constant color code (GH-89357).
                if self.rules().checks_color_code
                    && t == VariantType::Color
                    && all_constant
                    && let Some(&first) = arguments.first()
                    && let Variant::String(code) = &self.node(first).reduced_value
                    && !html_is_valid(code)
                    && !is_named_color(code)
                {
                    let message = format!("Invalid color code \"{code}\".");
                    self.push_error(message, first);
                    let ty = DataType::builtin(VariantType::Color, TypeSource::AnnotatedExplicit);
                    return self.set_dt(expr, ty);
                }
                let ty = self.reduce_builtin_constructor(
                    expr,
                    t,
                    &function_name,
                    &arguments,
                    all_constant,
                );
                if all_constant && !is_type_shared(t) {
                    // Godot constructs it here: a constant, of a value the
                    // port doesn't compute.
                    self.opaque_constants.insert(expr);
                }
                return self.set_dt(expr, ty);
            }
            let utility = match self.gdscript_function_sig(&function_name) {
                Some(sig) => Some((sig, true)),
                None => self
                    .e
                    .utility_functions
                    .get(&function_name)
                    .map(|m| (self.sig_from_engine(m, true), false)),
            };
            if let Some((sig, is_gdscript)) = utility {
                let is_void =
                    sig.ret.kind == TypeKind::Builtin && sig.ret.builtin_type == VariantType::Nil;
                if !is_root && !is_await && is_void {
                    self.push_error(
                        format!("Cannot get return value of call to \"{function_name}()\" because it returns \"void\"."),
                        expr,
                    );
                }
                let is_const_function = if is_gdscript {
                    matches!(
                        function_name.as_str(),
                        "convert"
                            | "type_exists"
                            | "char"
                            | "ord"
                            | "Color8"
                            | "len"
                            | "is_instance_of"
                    )
                } else {
                    // The others are only checked, constants or not.
                    MATH_UTILITIES.contains(&function_name.as_str())
                };
                if !(all_constant && is_const_function) {
                    self.validate_call_arg(expr, &function_name, &sig, &arguments);
                } else if !self.utility_argument_count_on_constants(
                    expr,
                    &function_name,
                    &sig,
                    &arguments,
                ) {
                    // Godot calls it, which fails on the argument count.
                } else if self.call_utility_on_constants(&function_name, &arguments) {
                    self.opaque_constants.insert(expr);
                }
                let ret = if sig.ret.kind == TypeKind::Variant || is_void {
                    sig.ret.clone()
                } else {
                    sig.ret
                };
                return self.set_dt(expr, ret);
            }
        }

        // The base the function is looked up in.
        let mut is_self = false;
        let base_type = if is_super {
            is_self = true;
            let Some(c) = self.current_class else {
                return self.set_dt(expr, DataType::unknown());
            };
            let mut b = self.p.tree.class(c).base_type.clone();
            b.is_meta_type = false;
            b
        } else if callee_is_identifier {
            is_self = true;
            self.current_class_instance_type()
        } else if let Some(c) = callee
            && let Kind::Subscript {
                base: Some(b),
                index: Some(attr),
                is_attribute: true,
            } = self.node(c).kind
        {
            let builtin_meta = match &self.node(b).kind {
                Kind::Identifier { name, .. } => VariantType::from_name(name),
                _ => None,
            };
            let attr_name = self.name(attr);
            self.count_member_usage(&attr_name);
            self.set_dt(c, DataType::unknown());
            match builtin_meta {
                Some(t) => {
                    self.p.tree[b].reduced = true;
                    let mut m = DataType::builtin(t, TypeSource::AnnotatedExplicit);
                    m.is_meta_type = true;
                    m.is_constant = true;
                    self.set_dt(b, m.clone());
                    m
                }
                None => {
                    self.reduce_expression(b, false);
                    is_self = matches!(self.node(b).kind, Kind::SelfNode { .. });
                    self.warn_confusable_temporary_modification(c, c, false);
                    self.dt(b)
                }
            }
        } else {
            if let Some(c) = callee {
                self.reduce_expression(c, false);
            }
            return self.set_dt(expr, DataType::unknown());
        };
        if base_type.unknown {
            return self.set_dt(expr, DataType::unknown());
        }
        if base_type.kind == TypeKind::Enum && base_type.is_meta_type && !is_super {
            return self.call_on_enum(expr, callee, &function_name, &base_type);
        }
        if base_type.kind == TypeKind::Variant
            && base_type.is_hard_type()
            && base_type.is_meta_type
            && !base_type.native_type.is_empty()
            && !self.e.class_exists(&base_type.native_type)
        {
            // An engine enum that was used on its own (`Vector3.Axis.size()`).
            self.push_error(
                format!(
                    "Native class {} used in script doesn't exist or isn't exposed.",
                    base_type.native_type
                ),
                expr,
            );
            self.push_error(
                format!("Static function \"{function_name}()\" not found in base \"{base_type}\"."),
                expr,
            );
            return self.set_dt(
                expr,
                DataType {
                    kind: TypeKind::Variant,
                    ..Default::default()
                },
            );
        }
        // A weak built-in or native type (`var p = PackedVector2Array()`):
        // Godot looks the method up as on a hard type. Only what it finds
        // is followed here.
        let weak_lookup = !is_self
            && callee.is_some_and(|c| self.weak_base_is_exact(c))
            && !base_type.is_variant()
            && !base_type.is_hard_type()
            && !base_type.is_meta_type
            && matches!(base_type.kind, TypeKind::Builtin | TypeKind::Native);
        let weak_fallback = |this: &mut Self| {
            if Self::is_object(&base_type) {
                this.set_dt(expr, DataType::unknown())
            } else {
                this.set_dt(
                    expr,
                    DataType {
                        kind: TypeKind::Variant,
                        ..Default::default()
                    },
                )
            }
        };
        if !weak_lookup && (base_type.is_variant() || (!base_type.is_hard_type() && !is_self)) {
            // A call on a Variant: unsafe, not checked. Godot finds no
            // method on a Variant and warns.
            if base_type.kind == TypeKind::Variant && !is_self && !is_super {
                self.warn(
                    expr,
                    "UNSAFE_METHOD_ACCESS",
                    vec![function_name.clone(), base_type.to_string()],
                );
            }
            if !is_self && !base_type.is_hard_type() && Self::is_object(&base_type) {
                return self.set_dt(expr, DataType::unknown());
            }
            return self.set_dt(
                expr,
                DataType {
                    kind: TypeKind::Variant,
                    ..Default::default()
                },
            );
        }

        let is_constructor =
            (base_type.is_meta_type || callee_is_identifier) && function_name == "new";
        if is_constructor {
            if self.e.singletons.contains(&base_type.native_type)
                && base_type.kind == TypeKind::Native
            {
                self.push_error(
                    format!(
                        "Cannot construct native class \"{}\" because it is an engine singleton.",
                        base_type.native_type
                    ),
                    expr,
                );
                return self.set_dt(expr, DataType::unknown());
            }
            if base_type.kind == TypeKind::Class
                && let Some(c) = self.class_ref(&base_type)
                && self.class_data_of(&c).is_abstract
            {
                self.push_error(
                    format!("Cannot construct abstract class \"{base_type}\"."),
                    expr,
                );
            }
        }

        let sig =
            match self.get_function_signature(expr, is_constructor, &base_type, &function_name) {
                SigLookup::Found(sig) => *sig,
                _ if weak_lookup => return weak_fallback(self),
                SigLookup::Unknown => {
                    return self.set_dt(expr, DataType::unknown());
                }
                SigLookup::Error => {
                    // Godot then looks for the name as something else.
                    self.function_not_found(
                        expr,
                        callee,
                        &function_name,
                        &base_type,
                        is_self,
                        is_super,
                        callee_is_identifier,
                    );
                    return self.set_dt(expr, DataType::unknown());
                }
                SigLookup::NotFound => {
                    self.function_not_found(
                        expr,
                        callee,
                        &function_name,
                        &base_type,
                        is_self,
                        is_super,
                        callee_is_identifier,
                    );
                    return self.set_dt(
                        expr,
                        DataType {
                            kind: TypeKind::Variant,
                            ..Default::default()
                        },
                    );
                }
            };
        if is_super {
            if sig.is_virtual {
                self.push_error(
                    format!("Cannot call the parent class' virtual function \"{function_name}()\" because it hasn't been defined."),
                    expr,
                );
            } else if sig.is_abstract {
                self.push_error(
                    format!("Cannot call the parent class' abstract function \"{function_name}()\" because it hasn't been defined."),
                    expr,
                );
            }
        }
        self.validate_call_arg(expr, &function_name, &sig, &arguments);

        if is_self && self.static_context && !sig.is_static {
            let msg = match self.static_function_name() {
                Some(f) => format!(
                    "Cannot call non-static function \"{function_name}()\" from the static function \"{f}()\"."
                ),
                None => format!(
                    "Cannot call non-static function \"{function_name}()\" from a static variable initializer."
                ),
            };
            self.push_error(msg, expr);
        } else if !is_self && base_type.is_meta_type && !sig.is_static {
            let shown = Self::type_from_metatype(&base_type);
            self.push_error(
                format!(
                    "Cannot call non-static function \"{function_name}()\" on the class \"{shown}\" directly. Make an instance instead."
                ),
                expr,
            );
        }
        let ret = sig.ret.clone();
        let returns_void = ret.is_hard_type()
            && ret.kind == TypeKind::Builtin
            && ret.builtin_type == VariantType::Nil;
        if !is_root && !is_await && returns_void {
            self.push_error(
                format!("Cannot get return value of call to \"{function_name}()\" because it returns \"void\"."),
                expr,
            );
        }
        if is_root
            && !ret.unknown
            && ret.is_set()
            && ret.builtin_type != VariantType::Nil
            && !(is_super && function_name == "_init")
        {
            self.warn(expr, "RETURN_VALUE_DISCARDED", vec![function_name.clone()]);
        }
        if sig.is_static && !is_constructor && !base_type.is_meta_type && !is_self {
            self.warn(
                expr,
                "STATIC_CALLED_ON_INSTANCE",
                vec![function_name.clone(), base_type.to_string()],
            );
        }
        let mut call_type = ret;
        call_type.is_coroutine = sig.is_coroutine;
        if sig.is_coroutine && !is_await {
            if is_root {
                self.warn(expr, "MISSING_AWAIT", vec![]);
            } else {
                self.push_error(
                    format!("Function \"{function_name}()\" is a coroutine, so it must be called with \"await\"."),
                    expr,
                );
            }
        }
        self.set_dt(expr, call_type);
    }

    /// A call on an enum (`get_function_signature` and the not-found
    /// errors of `reduce_call`): a script's enum is a constant Dictionary,
    /// an engine's enum has no methods.
    fn call_on_enum(
        &mut self,
        expr: NodeId,
        callee: Option<NodeId>,
        function_name: &str,
        base_type: &DataType,
    ) {
        let at = callee.unwrap_or(expr);
        let enum_name = &base_type.enum_type;
        let method = if base_type.builtin_type == VariantType::Dictionary {
            self.e
                .builtins
                .get("Dictionary")
                .and_then(|d| d.methods.get(function_name))
                .cloned()
        } else {
            None
        };
        if let Some(m) = method {
            if !m.is_static && !m.flag {
                self.push_error(
                    format!("Cannot call non-const Dictionary function \"{function_name}()\" on enum \"{enum_name}\"."),
                    expr,
                );
            }
            let ret = self.sig_from_engine(&m, false).ret;
            return self.set_dt(expr, ret);
        }
        if base_type.builtin_type == VariantType::Dictionary {
            self.push_error(
                format!("Enums only have Dictionary built-in methods. Function \"{function_name}()\" does not exist for enum \"{enum_name}\"."),
                at,
            );
        } else {
            self.push_error(
                format!("The native enum \"{enum_name}\" does not behave like Dictionary and does not have methods of its own."),
                at,
            );
        }
        if base_type.is_hard_type() {
            self.push_error(
                format!("Static function \"{function_name}()\" not found in base \"{base_type}\"."),
                expr,
            );
        }
        self.set_dt(
            expr,
            DataType {
                kind: TypeKind::Variant,
                ..Default::default()
            },
        );
    }

    /// The end of `reduce_call` when no function has the name: maybe it
    /// names something else.
    #[allow(clippy::too_many_arguments)]
    fn function_not_found(
        &mut self,
        expr: NodeId,
        callee: Option<NodeId>,
        function_name: &str,
        base_type: &DataType,
        is_self: bool,
        is_super: bool,
        callee_is_identifier: bool,
    ) {
        let mut found = false;
        if !is_super && let Some(c) = callee {
            let callee_id = if callee_is_identifier {
                Some(c)
            } else {
                match self.node(c).kind {
                    Kind::Subscript { index, .. } => index,
                    _ => None,
                }
            };
            if let Some(at) = callee_id {
                let callee_type = match base_type.kind {
                    TypeKind::Class | TypeKind::Native => {
                        match self.lookup_in_class(base_type, function_name, true) {
                            Lookup::Found(hit) => Some(hit.datatype),
                            Lookup::NotFound => None,
                            Lookup::Unknown => return,
                        }
                    }
                    TypeKind::Builtin if !base_type.is_meta_type => self
                        .e
                        .builtins
                        .get(base_type.builtin_type.name())
                        .and_then(|b| b.members.get(function_name))
                        .map(|t| self.engine_type(t)),
                    // `reduce_identifier_from_base` on a built-in type:
                    // its constants, enum values and enums.
                    TypeKind::Builtin => {
                        let b = self.e.builtins.get(base_type.builtin_type.name());
                        let constant = b.and_then(|b| b.constants.get(function_name)).cloned();
                        let is_enum = b.is_some_and(|b| {
                            b.enums.contains(function_name)
                                || b.enum_members
                                    .values()
                                    .any(|v| v.iter().any(|(n, _)| n == function_name))
                        });
                        match constant {
                            Some(t) => Some(self.engine_type(&t)),
                            None if is_enum => return,
                            None => {
                                if base_type.is_hard_type() {
                                    self.push_error(
                                        format!("Cannot find member \"{function_name}\" in base \"{base_type}\"."),
                                        at,
                                    );
                                }
                                None
                            }
                        }
                    }
                    TypeKind::Variant => None,
                    _ => return,
                };
                match callee_type {
                    Some(t) if t.unknown => return,
                    Some(t) if t.is_set() && !t.is_variant() => {
                        found = true;
                        if t.kind == TypeKind::Builtin && t.builtin_type == VariantType::Callable {
                            self.push_error(
                                format!("Name \"{function_name}\" is a Callable. You can call it with \"{function_name}.call()\" instead."),
                                at,
                            );
                        } else {
                            self.push_error(
                                format!("Name \"{function_name}\" called as a function but is a \"{t}\"."),
                                at,
                            );
                        }
                    }
                    _ => {
                        if !is_self
                            && !(base_type.is_hard_type() && base_type.kind == TypeKind::Builtin)
                        {
                            self.warn(
                                expr,
                                "UNSAFE_METHOD_ACCESS",
                                vec![function_name.to_string(), base_type.to_string()],
                            );
                        }
                    }
                }
            }
        }
        if !found && (is_self || (base_type.is_hard_type() && base_type.kind == TypeKind::Builtin))
        {
            let base_name = if is_self && !is_super {
                "self".to_string()
            } else {
                base_type.to_string()
            };
            let at = if is_super {
                expr
            } else {
                callee.unwrap_or(expr)
            };
            self.push_error(
                format!("Function \"{function_name}()\" not found in base {base_name}."),
                at,
            );
        } else if !found && !is_super && base_type.is_hard_type() && base_type.is_meta_type {
            self.push_error(
                format!("Static function \"{function_name}()\" not found in base \"{base_type}\"."),
                expr,
            );
        }
    }

    /// The port doesn't type script objects yet, so an attribute named like
    /// a member counts as a use of that member, as in Godot.
    fn count_member_usage(&mut self, name: &str) {
        for i in 0..self.p.tree.nodes.len() {
            let id = NodeId(i as u32);
            if let Kind::Class(c) = &self.p.tree[id].kind
                && let Some(m) = c.get_member(name).cloned()
            {
                match &mut self.p.tree[m.node].kind {
                    Kind::Variable { a, .. } => a.usages += 1,
                    Kind::Signal { usages, .. } => *usages += 1,
                    _ => {}
                }
            }
        }
    }

    /// The attribute part of `reduce_subscript`: `base.name`.
    fn reduce_attribute(
        &mut self,
        expr: NodeId,
        base: NodeId,
        attr: NodeId,
        name: &str,
    ) -> DataType {
        let bt = self.dt(base);
        if bt.unknown {
            if let Some(path) = self.script_in_progress(base, 2) {
                self.wait_on_external(&path, name);
            }
            return DataType::unknown();
        }
        if bt.kind == TypeKind::Variant && bt.is_hard_type() && bt.is_meta_type && bt.is_pseudo_type
        {
            // `Variant.Type`: a global enum with a pseudo base.
            if let Kind::Identifier {
                name: base_name, ..
            } = &self.node(base).kind
            {
                let enum_name = format!("{base_name}.{name}");
                if self.e.global_enums.contains(&enum_name) {
                    return self.engine_enum_type(&enum_name, true);
                }
            }
            self.push_error(
                format!("Cannot find member \"{name}\" in base \"Variant\"."),
                attr,
            );
            return DataType {
                kind: TypeKind::Variant,
                ..Default::default()
            };
        }
        if bt.is_variant() || !bt.is_hard_type() {
            return DataType {
                kind: TypeKind::Variant,
                ..Default::default()
            };
        }
        let variant = DataType {
            kind: TypeKind::Variant,
            ..Default::default()
        };
        match bt.kind {
            TypeKind::Builtin => {
                if bt.is_meta_type {
                    // A built-in type's constant: its type is known, not its
                    // value (`Color.RED`). Enums: not ported.
                    if let Some(t) = self
                        .e
                        .builtins
                        .get(bt.builtin_type.name())
                        .and_then(|b| b.constants.get(name))
                        .and_then(|t| VariantType::from_name(t))
                    {
                        self.opaque_constants.insert(expr);
                        let mut t = DataType::builtin(t, TypeSource::AnnotatedExplicit);
                        t.is_constant = true;
                        return t;
                    }
                    let type_name = bt.builtin_type.name();
                    if let Some(info) = self.e.builtins.get(type_name) {
                        // An enum value (`Vector3.AXIS_X`), then an enum.
                        let value = info.enum_members.iter().find_map(|(e, vals)| {
                            vals.iter()
                                .find(|(n, _)| n == name)
                                .map(|(_, v)| (e.clone(), *v))
                        });
                        if let Some((e, v)) = value {
                            let t = self.engine_enum_type(&format!("{type_name}.{e}"), false);
                            if !t.unknown {
                                for n in [attr, expr] {
                                    self.p.tree[n].is_constant = true;
                                    self.p.tree[n].reduced_value = Variant::Int(v);
                                }
                                self.enum_refs.insert(expr);
                            }
                            return t;
                        }
                        if info.enums.contains(name) {
                            return self.engine_enum_type(&format!("{type_name}.{name}"), true);
                        }
                    }
                    return DataType::unknown();
                }
                match bt.builtin_type {
                    VariantType::Nil => {
                        self.push_error(
                            format!("Cannot get property \"{name}\" on a null object."),
                            attr,
                        );
                        return variant;
                    }
                    VariantType::Dictionary if self.opaque_constants.contains(&base) => {
                        // Godot reads the key of the constant: no value here.
                        return DataType::unknown();
                    }
                    VariantType::Dictionary => {
                        // Any name is a key: a Variant, or the value type of
                        // a typed Dictionary with String keys.
                        if bt.container_element_types.is_empty() {
                            return variant;
                        }
                        let key = bt.get_container_element_type_or_variant(0);
                        if !(key.is_variant()
                            || matches!(
                                key.builtin_type,
                                VariantType::String | VariantType::StringName
                            ))
                        {
                            // "Cannot find member": not ported.
                            return DataType::unknown();
                        }
                        if bt.container_element_types.len() > 1 {
                            let mut t = bt.container_element_types[1].clone();
                            t.type_source = bt.type_source;
                            return t;
                        }
                        return DataType {
                            kind: TypeKind::Variant,
                            type_source: TypeSource::Undetected,
                            ..Default::default()
                        };
                    }
                    _ => {}
                }
                let Some(info) = self.e.builtins.get(bt.builtin_type.name()) else {
                    return DataType::unknown();
                };
                if let Some(t) = info.members.get(name) {
                    let t = t.clone();
                    let mut t = self.type_from_engine(&t);
                    t.is_constant = false;
                    return t;
                }
                if info.methods.contains_key(name) {
                    let mut t =
                        DataType::builtin(VariantType::Callable, TypeSource::AnnotatedExplicit);
                    t.is_constant = true;
                    return t;
                }
                self.push_error(
                    format!("Cannot find member \"{name}\" in base \"{bt}\"."),
                    attr,
                );
                variant
            }
            TypeKind::Enum => {
                if !bt.is_meta_type {
                    return DataType::unknown();
                }
                match bt.enum_values.iter().find(|(n, _)| n == name) {
                    Some((_, v)) => {
                        let v = *v;
                        self.p.tree[attr].is_constant = true;
                        self.p.tree[attr].reduced_value = Variant::Int(v);
                        self.p.tree[expr].is_constant = true;
                        self.p.tree[expr].reduced_value = Variant::Int(v);
                        let t = Self::type_from_metatype(&bt);
                        self.set_dt(attr, t.clone());
                        t
                    }
                    None => {
                        let shown = Self::type_from_metatype(&bt);
                        self.push_error(
                            format!("Cannot find member \"{name}\" in base \"{shown}\"."),
                            attr,
                        );
                        variant
                    }
                }
            }
            TypeKind::Native | TypeKind::Class if bt.is_meta_type && name == "new" => {
                // The constructor, as a callable.
                let mut t = DataType::builtin(VariantType::Callable, TypeSource::AnnotatedExplicit);
                t.is_constant = true;
                t
            }
            TypeKind::Native | TypeKind::Class => {
                if let Some(c) = self.class_ref(&bt) {
                    self.check_external_wait(&c, name, attr);
                }
                self.reduce_attribute_in_class(expr, attr, &bt, name, variant)
            }
            _ => DataType::unknown(),
        }
    }

    /// Whether the weak type of a call's base (`base.f()`) is the one Godot
    /// has: a call's result, or a local variable, parameter or loop
    /// variable, which Godot turns into a Variant when a value of another
    /// type is assigned to it (`downgrade_node_type_source`).
    fn weak_base_is_exact(&mut self, callee: NodeId) -> bool {
        let Kind::Subscript { base: Some(b), .. } = self.node(callee).kind else {
            return false;
        };
        matches!(
            &self.node(b).kind,
            Kind::Call { .. }
                | Kind::Identifier {
                    source: IdentifierSource::LocalVariable
                        | IdentifierSource::FunctionParameter
                        | IdentifierSource::LocalIterator,
                    source_node: Some(_),
                    ..
                }
        ) || self.member_variable_of(b).is_some()
    }

    /// The variable of this script a bare identifier names: members are
    /// found at analysis, so their identifiers keep an undefined source.
    fn member_variable_of(&mut self, identifier: NodeId) -> Option<NodeId> {
        let Kind::Identifier {
            name,
            source: IdentifierSource::Undefined,
            ..
        } = &self.node(identifier).kind
        else {
            return None;
        };
        if self.undeclared.contains(&identifier) {
            return None;
        }
        let name = name.clone();
        let base = self.current_class_instance_type();
        match self.lookup_in_class(&base, &name, false) {
            Lookup::Found(hit)
                if matches!(hit.kind, HitKind::Member(MemberKind::Variable))
                    && hit.external.is_none() =>
            {
                hit.local_node
            }
            _ => None,
        }
    }

    /// `reduce_attribute` on a class or a native class: the member's lookup.
    fn reduce_attribute_in_class(
        &mut self,
        expr: NodeId,
        attr: NodeId,
        bt: &DataType,
        name: &str,
        variant: DataType,
    ) -> DataType {
        let bt = bt.clone();
        match self.lookup_in_class(&bt, name, true) {
            Lookup::Found(hit) => {
                if let Some((script, member)) = &hit.external {
                    self.external_member(script, *member, name, attr);
                }
                self.apply_hit(attr, &hit);
                let t = self.dt(attr);
                if self.node(attr).is_constant {
                    self.p.tree[expr].is_constant = true;
                    self.p.tree[expr].reduced_value = self.node(attr).reduced_value.clone();
                    if self.p.nil_values.contains(&attr) {
                        self.p.nil_values.insert(expr);
                    }
                    if self.enum_refs.contains(&attr) {
                        self.enum_refs.insert(expr);
                    }
                }
                t
            }
            Lookup::NotFound => {
                if !bt.is_meta_type || !bt.is_constant {
                    self.warn(
                        expr,
                        "UNSAFE_PROPERTY_ACCESS",
                        vec![name.to_string(), bt.to_string()],
                    );
                } else {
                    let shown = Self::type_from_metatype(&bt);
                    self.push_error(
                        format!("Cannot find member \"{name}\" in base \"{shown}\"."),
                        attr,
                    );
                }
                variant
            }
            Lookup::Unknown => DataType::unknown(),
        }
    }

    fn reduce_subscript(
        &mut self,
        expr: NodeId,
        base: Option<NodeId>,
        index: Option<NodeId>,
        is_attribute: bool,
        can_be_pseudo_type: bool,
    ) {
        if let Some(b) = base {
            self.reduce_expression_ex(b, false, true);
        }
        let mut result = DataType::unknown();
        if is_attribute {
            if let Some(attr) = index {
                let name = self.name(attr);
                self.count_member_usage(&name);
                if let Some(b) = base {
                    result = self.reduce_attribute(expr, b, attr, &name);
                    if result.is_pseudo_type && !can_be_pseudo_type && !result.unknown {
                        let base_type = Self::type_from_metatype(&self.dt(b));
                        self.push_error(
                            format!(
                                "Type \"{name}\" in base \"{base_type}\" cannot be used on its own."
                            ),
                            attr,
                        );
                        result.kind = TypeKind::Variant;
                    }
                }
            }
        } else if let Some(i) = index {
            self.reduce_expression(i, false);
            if let Some(b) = base {
                result = self.reduce_index(expr, b, i);
            }
        }
        self.set_dt(expr, result);
    }

    /// `reduce_subscript` with an index: the index type and the result type.
    fn reduce_index(&mut self, expr: NodeId, base: NodeId, index: NodeId) -> DataType {
        use VariantType::*;
        let mut bt = self.dt(base);
        let it = self.dt(index);
        if bt.unknown || !Self::checkable(&bt) || bt.is_meta_type {
            return DataType::unknown();
        }
        if self.opaque_constants.contains(&base)
            && (self.node(index).is_constant || self.opaque_constants.contains(&index))
        {
            // Godot reads the element of the constant: no value here.
            return DataType::unknown();
        }
        if self.node(base).is_constant && self.node(index).is_constant {
            // Our constants are scalars and strings.
            let bv = self.node(base).reduced_value.clone();
            let iv = self.node(index).reduced_value.clone();
            return match (&bv, &iv) {
                (Variant::String(s), Variant::Int(i)) => {
                    let chars: Vec<char> = s.chars().collect();
                    let len = chars.len() as i64;
                    let at = if *i < 0 { i + len } else { *i };
                    if (0..len).contains(&at) {
                        let v = Variant::String(chars[at as usize].to_string());
                        self.p.tree[expr].is_constant = true;
                        self.p.tree[expr].reduced_value = v.clone();
                        type_from_variant(&v)
                    } else {
                        self.push_error(
                            format!(
                                "Cannot get index \"{}\" from \"{}\".",
                                iv.stringify(),
                                bv.stringify()
                            ),
                            index,
                        );
                        DataType {
                            kind: TypeKind::Variant,
                            ..Default::default()
                        }
                    }
                }
                (Variant::Array(items), Variant::Int(i)) => {
                    let len = items.len() as i64;
                    let at = if *i < 0 { i + len } else { *i };
                    if (0..len).contains(&at) {
                        let v = items[at as usize].clone();
                        self.p.tree[expr].is_constant = true;
                        self.p.tree[expr].reduced_value = v.clone();
                        type_from_variant(&v)
                    } else {
                        DataType::unknown()
                    }
                }
                (Variant::Nil | Variant::Bool(_) | Variant::Int(_) | Variant::Float(_), _) => {
                    self.push_error(
                        format!(
                            "Cannot get index \"{}\" from \"{}\".",
                            iv.stringify(),
                            bv.stringify()
                        ),
                        index,
                    );
                    DataType {
                        kind: TypeKind::Variant,
                        ..Default::default()
                    }
                }
                _ => DataType::unknown(),
            };
        }
        if bt.is_variant() {
            return DataType {
                kind: TypeKind::Variant,
                ..Default::default()
            };
        }
        // Godot accepts enum values where integers are expected as indices.
        let it = if it.kind == TypeKind::Enum && !it.is_meta_type {
            DataType::builtin(VariantType::Int, it.type_source)
        } else {
            it
        };
        let index_known = !it.unknown && Self::checkable(&it) && !it.is_variant();
        if bt.kind == TypeKind::Builtin && index_known {
            let ib = it.builtin_type;
            let mut error = it.kind != TypeKind::Builtin && bt.builtin_type != Dictionary;
            if !error {
                error = match bt.builtin_type {
                    PackedByteArray | PackedFloat32Array | PackedFloat64Array
                    | PackedInt32Array | PackedInt64Array | PackedStringArray
                    | PackedVector2Array | PackedVector3Array | PackedColorArray
                    | PackedVector4Array | Array | String => ib != Int && ib != Float,
                    Rect2 | Rect2i | Plane | Quaternion | Aabb | Object => {
                        ib != String && ib != StringName
                    }
                    Basis | Vector2 | Vector2i | Vector3 | Vector3i | Vector4 | Vector4i
                    | Transform2D | Transform3D | Projection => {
                        ib != Int && ib != Float && ib != String && ib != StringName
                    }
                    Color => ib != Int && ib != String && ib != StringName,
                    Dictionary if bt.has_container_element_type(0) => {
                        let key = &bt.container_element_types[0];
                        if key.unknown
                            || key.kind != TypeKind::Builtin
                            || it.kind != TypeKind::Builtin
                        {
                            // Object keys: `can_reference`, not ported.
                            false
                        } else {
                            let kb = key.builtin_type;
                            match ib {
                                Nil => kb != Object,
                                Object => false,
                                String | StringName => kb != StringName && kb != String,
                                Int => kb != Int && kb != Float,
                                _ => kb != ib,
                            }
                        }
                    }
                    _ => false,
                };
            }
            if error {
                self.push_error(
                    format!("Invalid index type \"{it}\" for a base of type \"{bt}\"."),
                    index,
                );
            }
        } else if bt.kind != TypeKind::Builtin
            && index_known
            && it.builtin_type != String
            && it.builtin_type != StringName
        {
            self.push_error(
                format!(
                    "Only \"String\" or \"StringName\" can be used as index for type \"{bt}\", but received \"{it}\"."
                ),
                index,
            );
        }
        let source = if bt.is_hard_type() {
            TypeSource::AnnotatedInferred
        } else {
            TypeSource::Inferred
        };
        let variant = DataType {
            kind: TypeKind::Variant,
            ..Default::default()
        };
        if bt.kind != TypeKind::Builtin {
            bt.builtin_type = Object;
        }
        let element = match bt.builtin_type {
            Rid | Bool | Callable | Float | Int | Nil | NodePath | Signal | StringName => {
                self.push_error(
                    format!("Cannot use subscript operator on a base of type \"{bt}\"."),
                    base,
                );
                return variant;
            }
            PackedByteArray | PackedInt32Array | PackedInt64Array | Vector2i | Vector3i
            | Vector4i => Int,
            PackedFloat32Array | PackedFloat64Array | Vector2 | Vector3 | Vector4 | Quaternion => {
                Float
            }
            PackedStringArray | String => String,
            PackedVector2Array | Transform2D | Rect2 => Vector2,
            Rect2i => Vector2i,
            PackedVector3Array | Aabb | Basis => Vector3,
            PackedColorArray => Color,
            PackedVector4Array => Vector4,
            Array | Dictionary => {
                let i = if bt.builtin_type == Array { 0 } else { 1 };
                if bt.has_container_element_type(i) {
                    let mut t = bt.container_element_types[i].clone();
                    t.type_source = bt.type_source;
                    return t;
                }
                return variant;
            }
            _ => return variant,
        };
        DataType::builtin(element, source)
    }
}

/// The variable type an `@export_*` annotation checks (`t_type` in
/// `register_annotation`); `Nil` for `@export` and `@export_enum`, which
/// check it themselves. `None` for the annotations that don't check it.
fn export_annotation_type(name: &str) -> Option<VariantType> {
    Some(match name {
        "@export" | "@export_enum" => VariantType::Nil,
        "@export_file"
        | "@export_file_path"
        | "@export_dir"
        | "@export_global_file"
        | "@export_global_dir"
        | "@export_multiline"
        | "@export_placeholder" => VariantType::String,
        "@export_range" | "@export_exp_easing" => VariantType::Float,
        "@export_color_no_alpha" => VariantType::Color,
        "@export_node_path" => VariantType::NodePath,
        "@export_flags"
        | "@export_flags_2d_render"
        | "@export_flags_2d_physics"
        | "@export_flags_2d_navigation"
        | "@export_flags_3d_render"
        | "@export_flags_3d_physics"
        | "@export_flags_3d_navigation"
        | "@export_flags_avoidance" => VariantType::Int,
        _ => return None,
    })
}

/// The element type of a packed array (`DataType::get_typed_container_type`).
fn packed_element_type(t: VariantType) -> Option<VariantType> {
    Some(match t {
        VariantType::PackedByteArray
        | VariantType::PackedInt32Array
        | VariantType::PackedInt64Array => VariantType::Int,
        VariantType::PackedFloat32Array | VariantType::PackedFloat64Array => VariantType::Float,
        VariantType::PackedStringArray => VariantType::String,
        VariantType::PackedVector2Array => VariantType::Vector2,
        VariantType::PackedVector3Array => VariantType::Vector3,
        VariantType::PackedColorArray => VariantType::Color,
        VariantType::PackedVector4Array => VariantType::Vector4,
        _ => return None,
    })
}

/// The list of types in `_get_annotation_error_string`.
fn expected_export_types(expected: &[VariantType]) -> String {
    let mut types: Vec<String> = Vec::new();
    for &t in expected {
        types.push(t.name().to_string());
        types.push(format!("Array[{}]", t.name()));
        let packed: &[&str] = match t {
            VariantType::Int => &["PackedByteArray", "PackedInt32Array", "PackedInt64Array"],
            VariantType::Float => &["PackedFloat32Array", "PackedFloat64Array"],
            VariantType::String => &["PackedStringArray"],
            VariantType::Vector2 => &["PackedVector2Array"],
            VariantType::Vector3 => &["PackedVector3Array"],
            VariantType::Color => &["PackedColorArray"],
            VariantType::Vector4 => &["PackedVector4Array"],
            _ => &[],
        };
        types.extend(packed.iter().map(|s| s.to_string()));
    }
    let q: Vec<String> = types.iter().map(|t| format!("\"{t}\"")).collect();
    match q.len() {
        0 => String::new(),
        1 => q[0].clone(),
        2 => format!("{} or {}", q[0], q[1]),
        n => format!("{}, or {}", q[..n - 1].join(", "), q[n - 1]),
    }
}
