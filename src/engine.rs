//! What the analyzer needs to know about the engine (Godot 4.7.2): built-in
//! operators, native classes and their members, global enums and utility
//! functions. Extracted from `extension_api.json` by scripts/slim_api.py.

use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// A method or utility function's signature, as the extension API gives it.
#[derive(Debug, Clone)]
pub struct Method {
    /// "void" when it returns nothing, "Variant" when it returns anything.
    pub ret: String,
    pub is_static: bool,
    /// The arguments' types ("int", "Node", "enum::Node.ProcessMode",
    /// "typedarray::Node", "Variant"...).
    pub args: Vec<String>,
    /// How many of the last arguments have a default value.
    pub defaults: usize,
    pub is_vararg: bool,
    /// For a native class's method: virtual. For a built-in type's: const.
    pub flag: bool,
}

pub struct NativeClass {
    pub inherits: String,
    pub instantiable: bool,
    pub methods: HashMap<String, Method>,
    /// name -> (type, read-only)
    pub properties: HashMap<String, (String, bool)>,
    pub signals: HashSet<String>,
    pub constants: HashMap<String, i64>,
    pub enums: HashSet<String>,
    pub enum_values: HashSet<String>,
    /// enum -> its values, in order.
    pub enum_members: HashMap<String, Vec<(String, i64)>>,
}

pub struct BuiltinClass {
    pub methods: HashMap<String, Method>,
    pub members: HashMap<String, String>,
    pub constants: HashMap<String, String>,
    pub enums: HashSet<String>,
    /// enum -> its values, in order.
    pub enum_members: HashMap<String, Vec<(String, i64)>>,
    /// Each constructor's argument types.
    pub constructors: Vec<Vec<String>>,
}

pub struct Engine {
    /// (left type, operator, right type) -> return type. "Variant" as right
    /// type means any type; "" means a unary operator.
    pub operators: HashMap<(String, String, String), String>,
    pub classes: HashMap<String, NativeClass>,
    pub builtins: HashMap<String, BuiltinClass>,
    pub singletons: HashSet<String>,
    /// Every global enum value, e.g. `KEY_A`, `OK`.
    pub global_enum_values: HashMap<String, (String, i64)>,
    pub global_enums: HashSet<String>,
    /// Global enum -> its values.
    pub global_enum_members: HashMap<String, Vec<(String, i64)>>,
    pub utility_functions: HashMap<String, Method>,
}

/// The Godot versions whose engine API gdanalyzer has: a project analyzed
/// for 4.6 doesn't see what 4.7 added, changed or removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum GodotVersion {
    V4_6,
    V4_7,
    #[default]
    V4_8,
}

impl GodotVersion {
    pub const LATEST: GodotVersion = GodotVersion::V4_8;

    /// The release whose engine API and analyzer gdanalyzer follows.
    pub fn as_str(self) -> &'static str {
        match self {
            GodotVersion::V4_6 => "4.6.3",
            GodotVersion::V4_7 => "4.7.2",
            GodotVersion::V4_8 => "4.8",
        }
    }

    /// The version of a Godot series: `"4.7"`. `None` for one gdanalyzer
    /// does not have.
    pub fn of_series(series: &str) -> Option<GodotVersion> {
        match series {
            "4.6" => Some(GodotVersion::V4_6),
            "4.7" => Some(GodotVersion::V4_7),
            "4.8" => Some(GodotVersion::V4_8),
            _ => None,
        }
    }

    /// The version a project is made with, from `config/features` in its
    /// `project.godot` (`PackedStringArray("4.6", "Forward Plus")`). Godot
    /// 4.5 and older get 4.6's API (4.5 is deprecated); a newer or unknown
    /// version, the latest.
    pub fn of_project_godot(text: &str) -> GodotVersion {
        let features = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("config/features="))
            .unwrap_or("");
        let version = features.split('"').skip(1).step_by(2).find_map(|f| {
            let (major, minor) = f.split_once('.')?;
            Some((major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?))
        });
        match version {
            Some((4, minor)) if minor <= 6 => GodotVersion::V4_6,
            Some((4, 7)) => GodotVersion::V4_7,
            _ => GodotVersion::LATEST,
        }
    }
}

static ENGINE_4_6: OnceLock<Engine> = OnceLock::new();
static ENGINE_4_7: OnceLock<Engine> = OnceLock::new();
static ENGINE_4_8: OnceLock<Engine> = OnceLock::new();
static DATA_4_6: &str = include_str!("../data/engine-4.6.3.json");
static DATA_4_7: &str = include_str!("../data/engine-4.7.2.json");
static DATA_4_8: &str = include_str!("../data/engine-4.8.json");

/// The latest version's engine API.
pub fn engine() -> &'static Engine {
    engine_for(GodotVersion::LATEST)
}

/// The engine API of a Godot version.
pub fn engine_for(version: GodotVersion) -> &'static Engine {
    match version {
        GodotVersion::V4_6 => ENGINE_4_6.get_or_init(|| load(DATA_4_6)),
        GodotVersion::V4_7 => ENGINE_4_7.get_or_init(|| load(DATA_4_7)),
        GodotVersion::V4_8 => ENGINE_4_8.get_or_init(|| load(DATA_4_8)),
    }
}

fn load(data: &str) -> Engine {
    {
        let v: Value = serde_json::from_str(data).expect("engine data");
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let method = |v: &Value, has_static: bool| -> Method {
            // [ret, static, args, defaults, vararg, flag] or, for utility
            // functions, [ret, args, vararg].
            let (args, rest) = if has_static { (&v[2], 3) } else { (&v[1], 2) };
            Method {
                ret: s(&v[0]),
                is_static: has_static && v[1].as_bool().unwrap_or(false),
                args: args
                    .as_array()
                    .map(|a| a.iter().map(s).collect())
                    .unwrap_or_default(),
                defaults: if has_static {
                    v[rest].as_u64().unwrap_or(0) as usize
                } else {
                    0
                },
                is_vararg: v[if has_static { rest + 1 } else { rest }]
                    .as_bool()
                    .unwrap_or(false),
                flag: has_static && v[rest + 2].as_bool().unwrap_or(false),
            }
        };
        let methods = |m: &Value| -> HashMap<String, Method> {
            m.as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| (k.clone(), method(v, true)))
                        .collect()
                })
                .unwrap_or_default()
        };
        let enum_members = |m: &Value| -> HashMap<String, Vec<(String, i64)>> {
            m.as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| {
                            let mut values: Vec<(String, i64)> = v
                                .as_object()
                                .map(|vals| {
                                    vals.iter()
                                        .map(|(n, x)| (n.clone(), x.as_i64().unwrap_or(0)))
                                        .collect()
                                })
                                .unwrap_or_default();
                            values.sort_by_key(|(_, x)| *x);
                            (k.clone(), values)
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let names = |m: &Value| -> HashSet<String> {
            match m {
                Value::Object(o) => o.keys().cloned().collect(),
                Value::Array(a) => a.iter().map(s).collect(),
                _ => HashSet::new(),
            }
        };
        let strmap = |m: &Value| -> HashMap<String, String> {
            m.as_object()
                .map(|o| o.iter().map(|(k, v)| (k.clone(), s(v))).collect())
                .unwrap_or_default()
        };
        let mut operators = HashMap::new();
        for op in v["operators"].as_array().unwrap() {
            operators.insert((s(&op[0]), s(&op[1]), s(&op[2])), s(&op[3]));
        }
        let mut classes = HashMap::new();
        for (name, c) in v["classes"].as_object().unwrap() {
            classes.insert(
                name.clone(),
                NativeClass {
                    inherits: s(&c["inherits"]),
                    instantiable: c["instantiable"].as_bool().unwrap_or(false),
                    methods: methods(&c["methods"]),
                    properties: c["properties"]
                        .as_object()
                        .map(|o| {
                            o.iter()
                                .map(|(k, v)| {
                                    (k.clone(), (s(&v[0]), v[1].as_bool().unwrap_or(false)))
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    signals: names(&c["signals"]),
                    constants: c["constants"]
                        .as_object()
                        .map(|o| {
                            o.iter()
                                .map(|(k, v)| (k.clone(), v.as_i64().unwrap_or(0)))
                                .collect()
                        })
                        .unwrap_or_default(),
                    enums: names(&c["enums"]),
                    enum_members: enum_members(&c["enums"]),
                    enum_values: c["enums"]
                        .as_object()
                        .map(|o| {
                            o.values()
                                .flat_map(|v| v.as_object().unwrap().keys().cloned())
                                .collect()
                        })
                        .unwrap_or_default(),
                },
            );
        }
        // `Object.free()` is bound by ClassDB but absent from the extension
        // API.
        if let Some(object) = classes.get_mut("Object") {
            object.methods.insert(
                "free".to_string(),
                Method {
                    ret: "void".to_string(),
                    is_static: false,
                    args: Vec::new(),
                    defaults: 0,
                    is_vararg: false,
                    flag: false,
                },
            );
        }
        let mut builtins = HashMap::new();
        for (name, b) in v["builtins"].as_object().unwrap() {
            builtins.insert(
                name.clone(),
                BuiltinClass {
                    methods: methods(&b["methods"]),
                    members: strmap(&b["members"]),
                    constants: strmap(&b["constants"]),
                    enums: names(&b["enums"]),
                    enum_members: enum_members(&b["enums"]),
                    constructors: b["constructors"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|c| {
                                    c.as_array()
                                        .map(|x| x.iter().map(s).collect())
                                        .unwrap_or_default()
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                },
            );
        }
        let mut global_enum_values = HashMap::new();
        let mut global_enums = HashSet::new();
        for (name, values) in v["global_enums"].as_object().unwrap() {
            global_enums.insert(name.clone());
            for (k, val) in values.as_object().unwrap() {
                global_enum_values.insert(k.clone(), (name.clone(), val.as_i64().unwrap_or(0)));
            }
        }
        let global_enum_members = enum_members(&v["global_enums"]);
        Engine {
            operators,
            classes,
            builtins,
            singletons: names(&v["singletons"]),
            global_enum_values,
            global_enums,
            global_enum_members,
            utility_functions: v["utility_functions"]
                .as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| (k.clone(), method(v, false)))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

impl Engine {
    pub fn class_exists(&self, name: &str) -> bool {
        self.classes.contains_key(name)
    }

    pub fn is_parent_class(&self, class: &str, parent: &str) -> bool {
        let mut c = class.to_string();
        loop {
            if c == parent {
                return true;
            }
            match self.classes.get(&c) {
                Some(info) if !info.inherits.is_empty() => c = info.inherits.clone(),
                // Not in extension_api.json: the type of a native class
                // used as a value (`Node`).
                None if c == "GDScriptNativeClass" => c = "RefCounted".to_string(),
                _ => return false,
            }
        }
    }

    /// `Variant::get_operator_return_type`, or None when the operator is
    /// not defined for these types.
    pub fn operator_return(&self, op: &str, left: &str, right: &str) -> Option<&str> {
        let k = |r: &str| (left.to_string(), op.to_string(), r.to_string());
        // The API names Godot's `Variant::NIL` "Variant": an operand that is
        // `null`, or none for a unary operator. Not any type: `1 == "1"` has
        // no operator.
        let nil = right.is_empty() || right == "Nil" || right == "null";
        self.operators
            .get(&k(right))
            .or_else(|| nil.then(|| self.operators.get(&k("Variant"))).flatten())
            .map(|s| s.as_str())
    }
}
