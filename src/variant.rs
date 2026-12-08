//! The values a GDScript literal or constant expression can hold.

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Variant {
    #[default]
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    StringName(String),
    NodePath(String),
    /// An untyped constant array.
    Array(Vec<Variant>),
    /// A null `Object`, as a `preload` of a missing file gives: unlike
    /// `Nil`, its type is `Object`.
    NullObject,
}

impl Variant {
    /// The name Godot gives the type of this value.
    pub fn type_name(&self) -> &'static str {
        match self {
            Variant::Nil => "Nil",
            Variant::Bool(_) => "bool",
            Variant::Int(_) => "int",
            Variant::Float(_) => "float",
            Variant::String(_) => "String",
            Variant::StringName(_) => "StringName",
            Variant::NodePath(_) => "NodePath",
            Variant::Array(_) => "Array",
            Variant::NullObject => "Object",
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Variant::String(s) | Variant::StringName(s) | Variant::NodePath(s) => Some(s),
            _ => None,
        }
    }
}

impl Variant {
    /// `Variant::booleanize()`.
    pub fn booleanize(&self) -> bool {
        match self {
            Variant::Nil | Variant::NullObject => false,
            Variant::Bool(b) => *b,
            Variant::Int(i) => *i != 0,
            Variant::Float(f) => *f != 0.0,
            Variant::String(s) | Variant::StringName(s) | Variant::NodePath(s) => !s.is_empty(),
            Variant::Array(a) => !a.is_empty(),
        }
    }

    /// `Variant::stringify()` for the values a literal can hold.
    pub fn stringify(&self) -> String {
        match self {
            Variant::Nil | Variant::NullObject => "<null>".into(),
            Variant::Bool(b) => b.to_string(),
            Variant::Int(i) => i.to_string(),
            Variant::Float(f) => float_to_string(*f),
            Variant::String(s) | Variant::StringName(s) | Variant::NodePath(s) => s.clone(),
            Variant::Array(a) => {
                let items: Vec<String> = a
                    .iter()
                    .map(|v| match v {
                        Variant::String(s) => format!("\"{s}\""),
                        Variant::StringName(s) => format!("&\"{s}\""),
                        Variant::NodePath(s) => format!("^\"{s}\""),
                        _ => v.stringify(),
                    })
                    .collect();
                format!("[{}]", items.join(", "))
            }
        }
    }

    /// Dictionary key equality (`StringLikeVariantComparator`): String and
    /// StringName with the same text are the same key.
    pub fn same_key(&self, other: &Variant) -> bool {
        match (self, other) {
            (
                Variant::String(a) | Variant::StringName(a),
                Variant::String(b) | Variant::StringName(b),
            ) => a == b,
            (Variant::Float(a), Variant::Float(b)) => a.to_bits() == b.to_bits() || a == b,
            _ => self == other,
        }
    }
}

/// `String::num_scientific`-like output Godot uses for floats.
pub fn float_to_string(f: f64) -> String {
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if f.is_nan() {
        return "nan".into();
    }
    if f == f.trunc() && f.abs() < 1e15 {
        return format!("{:.1}", f);
    }
    format!("{}", f)
}
