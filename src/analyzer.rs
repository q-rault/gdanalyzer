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
use crate::engine::{Engine, engine};
use crate::script::ParsedScript;
use crate::types::{DataType, TypeKind, TypeSource, VariantType};
use crate::variant::Variant;
use std::collections::{HashMap, HashSet};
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

fn gdscript_function(name: &str) -> Option<&'static str> {
    GDSCRIPT_FUNCTIONS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, r)| *r)
}

#[derive(Clone)]
enum Base {
    Native(String),
    Unknown,
}

pub struct Analyzer<'a> {
    pub p: &'a mut ParsedScript,
    e: &'static Engine,
    current_class: Option<NodeId>,
    current_function: Option<NodeId>,
    static_context: bool,
    bases: HashMap<NodeId, Base>,
    resolving: HashSet<NodeId>,
    resolved: HashSet<NodeId>,
    owner_class: HashMap<NodeId, NodeId>,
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
    }
}

/// `type_from_variant` for the values the port can hold.
fn type_from_variant(v: &Variant) -> DataType {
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
    pub fn new(p: &'a mut ParsedScript) -> Self {
        Analyzer {
            p,
            e: engine(),
            current_class: None,
            current_function: None,
            static_context: false,
            bases: HashMap::new(),
            resolving: HashSet::new(),
            resolved: HashSet::new(),
            owner_class: HashMap::new(),
            enum_refs: HashSet::new(),
        }
    }

    pub fn analyze(&mut self) {
        let Some(head) = self.p.head else { return };
        self.collect_owners(head);
        self.resolve_class(head);
    }

    // ---- helpers ----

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

    fn base_of(&self, class: NodeId) -> Base {
        self.bases.get(&class).cloned().unwrap_or(Base::Unknown)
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

        // `resolve_class_inheritance`, for native bases only.
        let (extends, extends_path) = {
            let c = self.p.tree.class(class);
            (c.extends.clone(), c.extends_path.clone())
        };
        let base = if !extends_path.is_empty() {
            Base::Unknown
        } else if extends.is_empty() {
            Base::Native("RefCounted".into())
        } else if extends.len() == 1 {
            let n = self.name(extends[0]);
            if self.e.class_exists(&n) {
                Base::Native(n)
            } else {
                Base::Unknown
            }
        } else {
            Base::Unknown
        };
        self.bases.insert(class, base);

        let members = self.p.tree.class(class).members.clone();
        // Member annotations (`@abstract`...) are applied by the analyzer.
        if Some(class) != self.p.head {
            for ann in self.node(class).annotations.clone() {
                self.p.apply_annotation(ann, Some(class));
            }
        }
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
            match m.kind {
                MemberKind::Variable | MemberKind::Constant => self.resolve_member(m.node),
                MemberKind::Function => self.resolve_function_signature(m.node),
                _ => {}
            }
        }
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
        for m in &members {
            if m.kind == MemberKind::Class {
                self.resolve_class(m.node);
            }
        }
        // Unused variables and signals (`resolve_class_body`).
        for m in &members {
            match &self.node(m.node).kind {
                Kind::Variable { a, .. } => {
                    if a.usages == 0 && m.name.starts_with('_') {
                        self.warn(
                            a.identifier,
                            "UNUSED_PRIVATE_CLASS_VARIABLE",
                            vec![m.name.clone()],
                        );
                    }
                }
                Kind::Signal {
                    identifier, usages, ..
                } => {
                    if *usages == 0 {
                        let id = *identifier;
                        self.warn(id, "UNUSED_SIGNAL", vec![m.name.clone()]);
                    }
                }
                _ => {}
            }
        }

        self.current_class = prev_class;
        self.current_function = prev_function;
    }

    /// Resolves a member variable or constant, on first use or in order.
    fn resolve_member(&mut self, node: NodeId) {
        if self.resolved.contains(&node) {
            return;
        }
        if self.resolving.contains(&node) {
            // Cyclic reference: not ported, stay silent.
            self.set_dt(node, DataType::unknown());
            return;
        }
        self.resolving.insert(node);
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
        }
        self.static_context = prev_static;
        self.current_class = prev_class;
        self.current_function = prev_function;
        self.resolving.remove(&node);
        self.resolved.insert(node);
    }

    // ---- types ----

    /// `resolve_datatype` for type specifiers. Returns an unknown type for
    /// what the port can't resolve yet (script classes, enums...).
    fn resolve_datatype(&mut self, type_node: NodeId) -> DataType {
        let (chain, containers) = match &self.node(type_node).kind {
            Kind::Type {
                type_chain,
                container_types,
            } => (type_chain.clone(), container_types.clone()),
            _ => return DataType::unknown(),
        };
        if chain.is_empty() {
            return DataType::unknown();
        }
        if chain.len() > 1 {
            return DataType::unknown();
        }
        let first = chain[0];
        let name = self.name(first);
        if !matches!(
            self.node(first).kind,
            Kind::Identifier {
                source: IdentifierSource::Undefined,
                ..
            }
        ) {
            return DataType::unknown(); // A local constant used as a type.
        }
        if let Kind::Identifier { suite: Some(s), .. } = self.node(first).kind {
            if self.find_local(s, &name).is_some() {
                return DataType::unknown(); // Local types: not ported.
            }
        }
        let mut result = if name == "Variant" {
            DataType {
                kind: TypeKind::Variant,
                type_source: TypeSource::AnnotatedExplicit,
                ..Default::default()
            }
        } else if name == "void" {
            DataType::builtin(VariantType::Nil, TypeSource::AnnotatedExplicit)
        } else if let Some(t) = VariantType::from_name(&name) {
            DataType::builtin(t, TypeSource::AnnotatedExplicit)
        } else if name == "Object"
            || (self.e.class_exists(&name) && !self.class_member_exists(&name))
        {
            DataType::native(&name, TypeSource::AnnotatedExplicit)
        } else if self.class_member_exists(&name)
            || global_classes().contains(&name)
            || self.e.global_enums.contains(&name)
            || self.e.class_exists(&name)
        {
            return DataType::unknown();
        } else {
            self.push_error(
                format!("Could not find type \"{name}\" in the current scope."),
                type_node,
            );
            return DataType::unknown();
        };
        if !containers.is_empty() {
            if result.kind != TypeKind::Builtin {
                return DataType::unknown();
            }
            for (i, c) in containers.iter().enumerate() {
                let t = self.resolve_datatype(*c);
                if t.unknown {
                    return DataType::unknown();
                }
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

    /// Whether a name is a member of the current class, of its outer
    /// classes, or could be one of a base the port doesn't know.
    fn class_member_exists(&self, name: &str) -> bool {
        let mut c = self.current_class;
        while let Some(class) = c {
            let data = self.p.tree.class(class);
            if data.has_member(name) {
                return true;
            }
            match self.base_of(class) {
                Base::Unknown => return true,
                Base::Native(n) => {
                    if self
                        .native_has(n, |i| {
                            i.enums.contains(name) || i.constants.contains_key(name)
                        })
                        .is_some()
                    {
                        return true;
                    }
                }
            }
            c = data.outer;
        }
        false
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
            if valid
                && target.builtin_type == VariantType::Array
                && source.builtin_type == VariantType::Array
            {
                if target.has_container_element_type(0) && source.has_container_element_type(0) {
                    valid = target.container_element_types[0]
                        .same_as(&source.container_element_types[0]);
                }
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
        if source.kind == TypeKind::Builtin && source.builtin_type == VariantType::Nil {
            return true;
        }
        if target.kind == TypeKind::Native && source.kind == TypeKind::Native {
            return self
                .e
                .is_parent_class(&source.native_type, &target.native_type);
        }
        if target.kind == TypeKind::Native && source.kind == TypeKind::Builtin {
            return false;
        }
        true
    }

    /// Whether a compatibility check can be trusted for these types.
    fn checkable(t: &DataType) -> bool {
        !t.unknown
            && matches!(
                t.kind,
                TypeKind::Builtin | TypeKind::Native | TypeKind::Variant
            )
            && t.container_element_types.iter().all(|c| !c.unknown)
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
        {
            if a.has_container_element_type(0)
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
            if let Some(parent) = self.p.tree.suite(*s).parent_block {
                if let Some(local) = self.find_local(parent, &name) {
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
        }

        let mut specified = DataType::default();
        let has_specified = a.datatype_specifier.is_some();
        if let Some(spec) = a.datatype_specifier {
            specified = self.resolve_datatype(spec);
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
                // `update_array_literal_element_type`: not ported, the literal takes the type.
                let mut t = specified.clone();
                t.unknown = true;
                self.set_dt(init, t);
            }
            if has_specified && self.node(init).is_constant && Self::checkable(&specified) {
                self.update_const_expression_builtin_type(init, &specified, "assign");
            }
            let init_type = self.dt(init);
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
                    } else if !self.is_type_compatible(&specified, &init_type, true) {
                        if !is_constant && self.is_type_compatible(&init_type, &specified, false) {
                            // Downcast: allowed.
                        } else {
                            self.push_error(
                                format!(
                                    "Cannot assign a value of type {} to {kind} \"{name}\" with specified type {}.",
                                    init_type.to_string(),
                                    specified.to_string()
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
        ty.is_constant = is_constant;
        ty.is_read_only = false;
        self.set_dt(node, ty);
    }

    /// `update_const_expression_builtin_type`, for built-in types.
    fn update_const_expression_builtin_type(&mut self, expr: NodeId, ty: &DataType, usage: &str) {
        let expr_type = self.dt(expr);
        if expr_type.unknown || !Self::checkable(&expr_type) {
            return;
        }
        if expr_type.same_as(ty) {
            return;
        }
        if ty.kind != TypeKind::Builtin {
            return;
        }
        if !self.is_type_compatible(ty, &expr_type, true) {
            self.push_error(
                format!(
                    "Cannot {usage} a value of type \"{}\" as \"{}\".",
                    expr_type.to_string(),
                    ty.to_string()
                ),
                expr,
            );
            return;
        }
        let value = self.node(expr).reduced_value.clone();
        let value_type = type_from_variant(&value);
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
        let global = if gdscript_function(&name).is_some() || name == "preload" || name == "assert"
        {
            Some("built-in function".to_string())
        } else if self.e.utility_functions.contains_key(&name) {
            Some("built-in function".to_string())
        } else if self.e.class_exists(&name) {
            Some("native class".to_string())
        } else if global_classes().contains(&name) {
            // The file the class is in isn't known here.
            return;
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
        if let Base::Native(mut native) = self.base_of(class) {
            loop {
                let Some(info) = self.e.classes.get(&native) else {
                    break;
                };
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

    fn resolve_function_signature(&mut self, f: NodeId) {
        if self.p.tree.function(f).resolved_signature {
            return;
        }
        self.p.tree.function_mut(f).resolved_signature = true;
        let prev_function = self.current_function.replace(f);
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
            if a.usages == 0 && !pname.starts_with('_') && !fd.is_abstract {
                self.warn(
                    a.identifier,
                    "UNUSED_PARAMETER",
                    vec![visible.clone(), pname],
                );
            }
            self.is_shadowing(a.identifier, "function parameter", true);
        }
        let ret = match fd.return_type {
            Some(t) => self.resolve_datatype(t),
            None => DataType {
                kind: TypeKind::Variant,
                ..Default::default()
            },
        };
        self.set_dt(f, ret);
        self.current_function = prev_function;
        self.static_context = prev_static;
    }

    fn resolve_function_body(&mut self, f: NodeId) {
        if self.p.tree.function(f).resolved_body {
            return;
        }
        self.p.tree.function_mut(f).resolved_body = true;
        let Some(body) = self.p.tree.function(f).body else {
            return;
        };
        let prev_function = self.current_function.replace(f);
        let prev_static =
            std::mem::replace(&mut self.static_context, self.p.tree.function(f).is_static);
        self.resolve_suite(body);
        self.current_function = prev_function;
        self.static_context = prev_static;
    }

    fn resolve_suite(&mut self, suite: NodeId) {
        let statements = match &self.node(suite).kind {
            Kind::Suite(s) => s.statements.clone(),
            _ => return,
        };
        for stmt in statements {
            self.resolve_node(stmt);
        }
    }

    fn resolve_node(&mut self, stmt: NodeId) {
        let kind = self.node(stmt).kind.clone();
        match kind {
            Kind::Variable { a, .. } => {
                self.resolve_assignable(stmt, "variable");
                let name = self.name(a.identifier);
                let usages = self.assignable(stmt).unwrap().usages;
                if usages == 0 && !name.starts_with('_') {
                    self.warn(stmt, "UNUSED_VARIABLE", vec![name]);
                }
                self.is_shadowing(a.identifier, "variable", true);
            }
            Kind::Constant(a) => {
                self.resolve_assignable(stmt, "constant");
                let name = self.name(a.identifier);
                let usages = self.assignable(stmt).unwrap().usages;
                if usages == 0 && !name.starts_with('_') {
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
                if let Some(l) = list {
                    self.reduce_expression(l, false);
                }
                if let Some(t) = datatype_specifier {
                    self.resolve_datatype(t);
                }
                if let Some(v) = variable {
                    self.set_dt(v, DataType::unknown());
                    self.is_shadowing(v, "\"for\" iterator variable", true);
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
                    for p in patterns {
                        self.resolve_match_pattern(p, &test_type);
                    }
                    if let Some(g) = guard_body {
                        self.resolve_suite(g);
                    }
                    if let Some(bl) = block {
                        self.resolve_suite(bl);
                    }
                }
            }
            Kind::Return { value, .. } => {
                if let Some(v) = value {
                    self.reduce_expression(v, false);
                }
            }
            Kind::Assert { condition, message } => {
                if let Some(c) = condition {
                    self.reduce_expression(c, false);
                }
                if let Some(m) = message {
                    self.reduce_expression(m, false);
                }
                if let Some(c) = condition {
                    if self.node(c).is_constant && !self.dt(c).unknown {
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
            PatternKind::Expression | PatternKind::Literal => {
                if let Some(n) = node {
                    self.reduce_expression(n, false);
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
                    if usages == 0 && !name.starts_with('_') {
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
                for e in elements {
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
            } => self.reduce_call(expr, callee, arguments, function_name, is_super),
            Kind::Subscript {
                base,
                index,
                is_attribute,
            } => self.reduce_subscript(expr, base, index, is_attribute),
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
                    self.reduce_expression(t, false);
                }
                self.set_dt(expr, DataType::unknown());
            }
            Kind::Cast { operand, cast_type } => {
                if let Some(o) = operand {
                    self.reduce_expression(o, false);
                }
                if let Some(t) = cast_type {
                    self.resolve_datatype(t);
                }
                self.set_dt(expr, DataType::unknown());
            }
            Kind::Preload { path, .. } => {
                if let Some(p) = path {
                    self.reduce_expression(p, false);
                }
                self.set_dt(expr, DataType::unknown());
            }
            Kind::SelfNode { .. } | Kind::GetNode { .. } => self.set_dt(expr, DataType::unknown()),
            _ => self.set_dt(expr, DataType::unknown()),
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
            IdentifierSource::LocalIterator | IdentifierSource::LocalBind => {
                self.set_dt(id, DataType::unknown());
                return;
            }
            _ => {}
        }

        if let Kind::Identifier { suite: Some(s), .. } = self.node(id).kind {
            if self.find_local(s, &name).is_some() {
                self.warn(id, "CONFUSABLE_LOCAL_USAGE", vec![name.clone()]);
            }
        }

        // Members of the current class and its bases, then outer classes.
        if self.reduce_identifier_from_classes(id, &name) {
            return;
        }

        if VariantType::from_name(&name).is_some() {
            if can_be_builtin {
                self.set_dt(id, DataType::unknown());
            } else {
                self.push_error("Builtin type cannot be used as a name on its own.", id);
                self.set_dt(id, DataType::unknown());
            }
            return;
        }
        if self.e.class_exists(&name)
            || global_classes().contains(&name)
            || self.e.global_enums.contains(&name)
        {
            self.set_dt(id, DataType::unknown());
            return;
        }
        if self.e.global_enum_values.contains_key(&name) {
            self.set_dt(id, DataType::unknown());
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
        if self.e.utility_functions.contains_key(&name) || gdscript_function(&name).is_some() {
            self.set_dt(
                id,
                DataType::builtin(VariantType::Callable, TypeSource::AnnotatedExplicit),
            );
            return;
        }
        if can_be_builtin && name == "Variant" {
            self.set_dt(id, DataType::unknown());
            return;
        }
        self.push_error(
            format!("Identifier \"{name}\" not declared in the current scope."),
            id,
        );
        self.set_dt(id, DataType::unknown());
    }

    /// `reduce_identifier_from_base` on the current class, its bases and
    /// outer classes. Returns whether the name was found (or may exist in a
    /// base the port doesn't know).
    fn reduce_identifier_from_classes(&mut self, id: NodeId, name: &str) -> bool {
        let mut class = self.current_class;
        let mut is_current = true;
        while let Some(c) = class {
            if let Some(m) = self.p.tree.class(c).get_member(name).cloned() {
                match m.kind {
                    MemberKind::Variable => {
                        if let Kind::Variable { a, .. } = &mut self.p.tree[m.node].kind {
                            a.usages += 1;
                        }
                        if is_current {
                            self.resolve_member(m.node);
                            let t = self.dt(m.node);
                            self.set_dt(id, t);
                        } else {
                            self.set_dt(id, DataType::unknown());
                        }
                    }
                    MemberKind::Constant => {
                        self.resolve_member(m.node);
                        let mut t = self.dt(m.node);
                        if !t.unknown {
                            self.enum_refs.insert(id);
                        }
                        let init = self.assignable(m.node).and_then(|a| a.initializer);
                        match init {
                            Some(i) if self.node(i).is_constant && !t.unknown => {
                                self.p.tree[id].is_constant = true;
                                self.p.tree[id].reduced_value = self.node(i).reduced_value.clone();
                            }
                            _ => t.unknown = true,
                        }
                        self.set_dt(id, t);
                    }
                    MemberKind::Signal => {
                        if let Kind::Signal { usages, .. } = &mut self.p.tree[m.node].kind {
                            *usages += 1;
                        }
                        let mut t =
                            DataType::builtin(VariantType::Signal, TypeSource::AnnotatedExplicit);
                        t.is_constant = true;
                        self.set_dt(id, t);
                    }
                    MemberKind::Function => {
                        // `make_callable_type`
                        let mut t =
                            DataType::builtin(VariantType::Callable, TypeSource::AnnotatedExplicit);
                        t.is_constant = true;
                        self.set_dt(id, t);
                    }
                    MemberKind::Enum | MemberKind::EnumValue => {
                        // Enums aren't typed yet, but they are constants.
                        let mut t = DataType::unknown();
                        t.is_constant = true;
                        self.set_dt(id, t);
                        self.enum_refs.insert(id);
                    }
                    _ => self.set_dt(id, DataType::unknown()),
                }
                return true;
            }
            match self.base_of(c) {
                Base::Unknown => {
                    self.set_dt(id, DataType::unknown());
                    return true;
                }
                Base::Native(n) => {
                    let e = self.e;
                    if let Some(owner) =
                        self.native_has(n.clone(), |i| i.properties.contains_key(name))
                    {
                        let t = if is_current {
                            self.type_from_engine(&e.classes[&owner].properties[name])
                        } else {
                            DataType::unknown()
                        };
                        self.set_dt(id, t);
                        return true;
                    }
                    if self
                        .native_has(n.clone(), |i| i.methods.contains_key(name))
                        .is_some()
                    {
                        self.set_dt(
                            id,
                            DataType::builtin(VariantType::Callable, TypeSource::AnnotatedExplicit),
                        );
                        return true;
                    }
                    if self
                        .native_has(n.clone(), |i| i.signals.contains(name))
                        .is_some()
                    {
                        self.set_dt(
                            id,
                            DataType::builtin(VariantType::Signal, TypeSource::AnnotatedExplicit),
                        );
                        return true;
                    }
                    if self
                        .native_has(n, |i| {
                            i.constants.contains_key(name)
                                || i.enums.contains(name)
                                || i.enum_values.contains(name)
                        })
                        .is_some()
                    {
                        self.set_dt(id, DataType::unknown());
                        return true;
                    }
                }
            }
            // Inner classes see their outer classes' members (constants,
            // static members, classes...): the port doesn't type those yet.
            class = self.p.tree.class(c).outer;
            is_current = false;
        }
        false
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
        let (lt, rt) = (self.dt(l), self.dt(r));
        // Operators on objects aren't in the engine data: not ported.
        if lt.unknown
            || rt.unknown
            || !Self::checkable(&lt)
            || !Self::checkable(&rt)
            || lt.kind == TypeKind::Native
            || rt.kind == TypeKind::Native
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
        if self.node(l).is_constant && self.node(r).is_constant {
            let (lv, rv) = (
                self.node(l).reduced_value.clone(),
                self.node(r).reduced_value.clone(),
            );
            match evaluate(self.e, name, &lv, Some(&rv)) {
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
                    self.p.tree[expr].is_constant = true;
                    self.set_dt(expr, DataType::unknown());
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
                        lt.to_string(),
                        rt.to_string()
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
        if t.unknown || !Self::checkable(&t) || t.kind == TypeKind::Native {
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
                        t.to_string()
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
        if let Some(c) = condition {
            if self.node(c).is_constant && self.node(t).is_constant && self.node(f).is_constant {
                self.p.tree[expr].is_constant = true;
                let v = if self.node(c).reduced_value.booleanize() {
                    self.node(t).reduced_value.clone()
                } else {
                    self.node(f).reduced_value.clone()
                };
                self.p.tree[expr].reduced_value = v;
            }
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
        if let Some(v) = value {
            self.reduce_expression(v, false);
        }
        if let Some(a) = assignee {
            if let Kind::Identifier {
                source: IdentifierSource::LocalVariable,
                source_node: Some(src),
                ..
            } = self.node(a).kind
            {
                if let Kind::Variable { assignments, .. } = &mut self.p.tree[src].kind {
                    *assignments += 1;
                }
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
        if assignee_type.unknown {
            return self.set_dt(expr, DataType::unknown());
        }
        if !Self::checkable(&assignee_type) {
            return self.set_dt(expr, DataType::unknown());
        }
        if operation == AssignOp::None && assignee_type.is_hard_type() && self.node(v).is_constant {
            self.update_const_expression_builtin_type(v, &assignee_type, "assign");
        }
        let value_type = self.dt(v);
        if value_type.unknown || !Self::checkable(&value_type) {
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
                        assignee_type.to_string(),
                        value_type.to_string()
                    ),
                    expr,
                );
            }
        }
        self.set_dt(expr, op_type.clone());
        if !assignee_is_variant
            && !(assignee_is_hard && !assigned_is_hard)
            && compatible
            && !op_type.is_variant()
        {
            if !self.is_type_compatible(&assignee_type, &op_type, assignee_is_hard)
                && assignee_is_hard
                && !self.is_type_compatible(&op_type, &assignee_type, false)
            {
                self.push_error(
                    format!(
                        "Value of type \"{}\" cannot be assigned to a variable of type \"{}\".",
                        value_type.to_string(),
                        assignee_type.to_string()
                    ),
                    v,
                );
            }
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
        {
            if let Kind::Variable { assignments: 1, .. } = self.node(*src).kind {
                let name = name.clone();
                self.warn(
                    expr,
                    "UNASSIGNED_VARIABLE_OP_ASSIGN",
                    vec![name, op_name(bop).to_string()],
                );
            }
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
                        ot.to_string(),
                        tt.to_string()
                    ),
                    o,
                );
            }
            return;
        }
        if !self.is_type_compatible(&tt, &ot, false)
            && !self.is_type_compatible(&ot, &tt, false)
            && ot.is_hard_type()
        {
            self.push_error(
                format!(
                    "Expression is of type \"{}\" so it can't be of type \"{}\".",
                    ot.to_string(),
                    tt.to_string()
                ),
                o,
            );
        }
    }

    fn reduce_call(
        &mut self,
        expr: NodeId,
        callee: Option<NodeId>,
        arguments: Vec<NodeId>,
        function_name: String,
        is_super: bool,
    ) {
        for a in &arguments {
            self.reduce_expression(*a, false);
        }
        // `emit_signal("x")`, `connect("x", ...)`: implicit uses of a signal.
        if matches!(
            function_name.as_str(),
            "emit_signal" | "connect" | "disconnect"
        ) {
            if let Some(first) = arguments.first() {
                if let Some(s) = self.node(*first).reduced_value.as_str().map(str::to_string) {
                    self.count_member_usage(&s);
                }
            }
        }
        let mut result = DataType::unknown();
        match callee.map(|c| (c, self.node(c).kind.clone())) {
            Some((
                c,
                Kind::Identifier {
                    name,
                    source: IdentifierSource::Undefined,
                    ..
                },
            )) if !is_super => {
                let member_found = self.class_member_exists(&name);
                if !member_found {
                    if let Some(t) = VariantType::from_name(&name) {
                        result = DataType::builtin(t, TypeSource::AnnotatedExplicit);
                        // `Signal(self, "my_signal")` is an implicit use of the signal.
                        if t == VariantType::Signal
                            && arguments.len() >= 2
                            && matches!(self.node(arguments[0]).kind, Kind::SelfNode { .. })
                        {
                            if let Some(s) = self
                                .node(arguments[1])
                                .reduced_value
                                .as_str()
                                .map(str::to_string)
                            {
                                self.count_member_usage(&s);
                            }
                        }
                    } else if let Some(ret) = self
                        .e
                        .utility_functions
                        .get(&name)
                        .map(String::as_str)
                        .or(gdscript_function(&name))
                    {
                        result = self.type_from_engine(ret);
                    }
                }
                if let Some(Member {
                    kind: MemberKind::Function,
                    node,
                    ..
                }) = self
                    .current_class
                    .and_then(|cl| self.p.tree.class(cl).get_member(&name).cloned())
                {
                    self.resolve_function_signature(node);
                    let t = self.dt(node);
                    if !t.unknown
                        && t.kind == TypeKind::Builtin
                        && t.builtin_type != VariantType::Nil
                        && t.is_hard_type()
                    {
                        result = t;
                    } else if !t.unknown && t.kind == TypeKind::Native {
                        result = t;
                    } else if !t.unknown && t.kind == TypeKind::Variant && t.is_hard_type() {
                        result = t;
                    }
                    // `validate_call_arg`: only the narrowing warning so far.
                    let params = self.p.tree.function(node).parameters.clone();
                    for (param, arg) in params.iter().zip(arguments.iter()) {
                        let (pt, at) = (self.dt(*param), self.dt(*arg));
                        if !pt.unknown
                            && !at.unknown
                            && pt.kind == TypeKind::Builtin
                            && pt.builtin_type == VariantType::Int
                            && at.kind == TypeKind::Builtin
                            && at.builtin_type == VariantType::Float
                        {
                            self.warn(*arg, "NARROWING_CONVERSION", vec![name.clone()]);
                        }
                    }
                }
                let _ = c;
            }
            Some((
                c,
                Kind::Subscript {
                    base,
                    index: Some(attr),
                    is_attribute: true,
                },
            )) => {
                if let Some(b) = base {
                    self.reduce_expression_ex(b, false, true);
                }
                let name = self.name(attr);
                self.count_member_usage(&name);
                if let Some(b) = base {
                    let bt = self.dt(b);
                    if !bt.unknown && bt.is_hard_type() && bt.kind == TypeKind::Builtin {
                        if let Some(info) = self.e.builtins.get(bt.builtin_type.name()) {
                            if let Some((ret, _)) = info.methods.get(&name) {
                                result = self.type_from_engine(ret);
                            }
                        }
                    }
                }
                self.set_dt(c, DataType::unknown());
            }
            Some((c, _)) => {
                self.reduce_expression(c, false);
            }
            None => {}
        }
        self.set_dt(expr, result);
    }

    /// The port doesn't type script objects yet, so an attribute named like
    /// a member counts as a use of that member, as in Godot.
    fn count_member_usage(&mut self, name: &str) {
        for i in 0..self.p.tree.nodes.len() {
            let id = NodeId(i as u32);
            if let Kind::Class(c) = &self.p.tree[id].kind {
                if let Some(m) = c.get_member(name).cloned() {
                    match &mut self.p.tree[m.node].kind {
                        Kind::Variable { a, .. } => a.usages += 1,
                        Kind::Signal { usages, .. } => *usages += 1,
                        _ => {}
                    }
                }
            }
        }
    }

    fn reduce_subscript(
        &mut self,
        expr: NodeId,
        base: Option<NodeId>,
        index: Option<NodeId>,
        is_attribute: bool,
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
                    let bt = self.dt(b);
                    if !bt.unknown && bt.is_hard_type() && bt.kind == TypeKind::Builtin {
                        if let Some(info) = self.e.builtins.get(bt.builtin_type.name()) {
                            if let Some(t) = info.members.get(&name) {
                                result = self.type_from_engine(t);
                            }
                        }
                    }
                }
            }
        } else if let Some(i) = index {
            self.reduce_expression(i, false);
        }
        self.set_dt(expr, result);
    }
}
