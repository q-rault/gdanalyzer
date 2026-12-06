//! `GDScriptParser::DataType` and Godot's `Variant::Type`.

use crate::ast::NodeId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VariantType {
    #[default]
    Nil,
    Bool,
    Int,
    Float,
    String,
    Vector2,
    Vector2i,
    Rect2,
    Rect2i,
    Vector3,
    Vector3i,
    Transform2D,
    Vector4,
    Vector4i,
    Plane,
    Quaternion,
    Aabb,
    Basis,
    Transform3D,
    Projection,
    Color,
    StringName,
    NodePath,
    Rid,
    Object,
    Callable,
    Signal,
    Dictionary,
    Array,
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
}

pub const ALL_VARIANT_TYPES: &[(VariantType, &str)] = &[
    (VariantType::Nil, "Nil"),
    (VariantType::Bool, "bool"),
    (VariantType::Int, "int"),
    (VariantType::Float, "float"),
    (VariantType::String, "String"),
    (VariantType::Vector2, "Vector2"),
    (VariantType::Vector2i, "Vector2i"),
    (VariantType::Rect2, "Rect2"),
    (VariantType::Rect2i, "Rect2i"),
    (VariantType::Vector3, "Vector3"),
    (VariantType::Vector3i, "Vector3i"),
    (VariantType::Transform2D, "Transform2D"),
    (VariantType::Vector4, "Vector4"),
    (VariantType::Vector4i, "Vector4i"),
    (VariantType::Plane, "Plane"),
    (VariantType::Quaternion, "Quaternion"),
    (VariantType::Aabb, "AABB"),
    (VariantType::Basis, "Basis"),
    (VariantType::Transform3D, "Transform3D"),
    (VariantType::Projection, "Projection"),
    (VariantType::Color, "Color"),
    (VariantType::StringName, "StringName"),
    (VariantType::NodePath, "NodePath"),
    (VariantType::Rid, "RID"),
    (VariantType::Object, "Object"),
    (VariantType::Callable, "Callable"),
    (VariantType::Signal, "Signal"),
    (VariantType::Dictionary, "Dictionary"),
    (VariantType::Array, "Array"),
    (VariantType::PackedByteArray, "PackedByteArray"),
    (VariantType::PackedInt32Array, "PackedInt32Array"),
    (VariantType::PackedInt64Array, "PackedInt64Array"),
    (VariantType::PackedFloat32Array, "PackedFloat32Array"),
    (VariantType::PackedFloat64Array, "PackedFloat64Array"),
    (VariantType::PackedStringArray, "PackedStringArray"),
    (VariantType::PackedVector2Array, "PackedVector2Array"),
    (VariantType::PackedVector3Array, "PackedVector3Array"),
    (VariantType::PackedColorArray, "PackedColorArray"),
    (VariantType::PackedVector4Array, "PackedVector4Array"),
];

impl VariantType {
    pub fn name(self) -> &'static str {
        ALL_VARIANT_TYPES
            .iter()
            .find(|(t, _)| *t == self)
            .map(|(_, n)| *n)
            .unwrap_or("Nil")
    }

    /// `GDScriptParser::get_builtin_type`: the type a name stands for, except
    /// Object, which is a native class there.
    pub fn from_name(name: &str) -> Option<VariantType> {
        ALL_VARIANT_TYPES
            .iter()
            .find(|(t, n)| *n == name && *t != VariantType::Object)
            .map(|(t, _)| *t)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TypeKind {
    Builtin,
    Native,
    Script,
    Class,
    Enum,
    Variant,
    Resolving,
    #[default]
    Unresolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum TypeSource {
    #[default]
    Undetected,
    Inferred,
    AnnotatedExplicit,
    AnnotatedInferred,
}

#[derive(Debug, Clone, Default)]
pub struct DataType {
    pub container_element_types: Vec<DataType>,
    pub kind: TypeKind,
    pub type_source: TypeSource,
    pub is_constant: bool,
    pub is_read_only: bool,
    pub is_meta_type: bool,
    pub is_pseudo_type: bool,
    pub is_coroutine: bool,
    pub builtin_type: VariantType,
    pub native_type: String,
    pub enum_type: String,
    pub script_path: String,
    pub class_type: Option<NodeId>,
    /// The class's fully qualified name, for comparing classes.
    pub class_fqcn: String,
    /// The class's name as `to_string()` gives it.
    pub class_name: String,
    pub enum_values: Vec<(String, i64)>,
    /// gdanalyzer only: a type the port can't determine yet. Checks that
    /// involve it are skipped, so they report nothing rather than guess.
    pub unknown: bool,
}

impl DataType {
    pub fn is_set(&self) -> bool {
        !matches!(self.kind, TypeKind::Resolving | TypeKind::Unresolved)
    }
    pub fn is_resolving(&self) -> bool {
        self.kind == TypeKind::Resolving
    }
    pub fn has_no_type(&self) -> bool {
        self.type_source == TypeSource::Undetected
    }
    pub fn is_variant(&self) -> bool {
        matches!(
            self.kind,
            TypeKind::Variant | TypeKind::Resolving | TypeKind::Unresolved
        )
    }
    pub fn is_hard_type(&self) -> bool {
        self.type_source > TypeSource::Inferred
    }

    pub fn unknown() -> DataType {
        DataType {
            kind: TypeKind::Variant,
            unknown: true,
            ..Default::default()
        }
    }

    pub fn variant() -> DataType {
        DataType {
            kind: TypeKind::Variant,
            type_source: TypeSource::Inferred,
            ..Default::default()
        }
    }

    pub fn builtin(t: VariantType, source: TypeSource) -> DataType {
        DataType {
            kind: TypeKind::Builtin,
            builtin_type: t,
            type_source: source,
            ..Default::default()
        }
    }

    pub fn native(name: &str, source: TypeSource) -> DataType {
        DataType {
            kind: TypeKind::Native,
            builtin_type: VariantType::Object,
            native_type: name.to_string(),
            type_source: source,
            ..Default::default()
        }
    }

    pub fn get_container_element_type_or_variant(&self, i: usize) -> DataType {
        self.container_element_types
            .get(i)
            .cloned()
            .unwrap_or_else(DataType::variant)
    }

    pub fn has_container_element_type(&self, i: usize) -> bool {
        i < self.container_element_types.len()
    }

    pub fn set_container_element_type(&mut self, i: usize, t: DataType) {
        while self.container_element_types.len() <= i {
            self.container_element_types.push(DataType::variant());
        }
        self.container_element_types[i] = t;
    }

    /// `DataType::to_string()` (gdscript_parser.cpp).
    pub fn to_string(&self) -> String {
        match self.kind {
            TypeKind::Variant => "Variant".into(),
            TypeKind::Builtin => {
                if self.builtin_type == VariantType::Nil {
                    return "null".into();
                }
                if self.builtin_type == VariantType::Array
                    && !self.container_element_types.is_empty()
                {
                    return format!("Array[{}]", self.container_element_types[0].to_string());
                }
                if self.builtin_type == VariantType::Dictionary
                    && !self.container_element_types.is_empty()
                {
                    return format!(
                        "Dictionary[{}, {}]",
                        self.get_container_element_type_or_variant(0).to_string(),
                        self.get_container_element_type_or_variant(1).to_string()
                    );
                }
                self.builtin_type.name().into()
            }
            TypeKind::Native => {
                if self.is_meta_type {
                    return "GDScriptNativeClass".into();
                }
                self.native_type.clone()
            }
            TypeKind::Class => {
                if self.is_meta_type {
                    return "GDScript".into();
                }
                if !self.class_name.is_empty() {
                    return self.class_name.clone();
                }
                self.script_path.clone()
            }
            TypeKind::Script => {
                if self.is_meta_type {
                    return "Script".into();
                }
                self.script_path.clone()
            }
            TypeKind::Enum => {
                // native_type contains either the native class defining the enum
                // or the fully qualified class name of the script defining the enum
                let base = self
                    .native_type
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_string();
                if self.is_meta_type {
                    format!("{}.{}", base, self.enum_type)
                } else {
                    format!("{}.{}", base, self.enum_type)
                }
            }
            TypeKind::Resolving | TypeKind::Unresolved => "<unresolved type>".into(),
        }
    }

    pub fn to_string_strict(&self) -> String {
        if self.is_hard_type() {
            self.to_string()
        } else {
            "Variant".into()
        }
    }

    /// `DataType::operator==`.
    pub fn same_as(&self, other: &DataType) -> bool {
        if self.type_source == TypeSource::Undetected || other.type_source == TypeSource::Undetected
        {
            return true;
        }
        if self.type_source == TypeSource::Inferred || other.type_source == TypeSource::Inferred {
            return true;
        }
        if self.kind != other.kind {
            return false;
        }
        match self.kind {
            TypeKind::Variant => true,
            TypeKind::Builtin => self.builtin_type == other.builtin_type,
            TypeKind::Native | TypeKind::Enum => self.native_type == other.native_type,
            TypeKind::Script => self.script_path == other.script_path,
            TypeKind::Class => {
                self.class_type == other.class_type || self.class_fqcn == other.class_fqcn
            }
            _ => false,
        }
    }
}
