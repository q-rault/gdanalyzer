//! What the analyzer needs to know about the engine (Godot 4.7.2): built-in
//! operators, native classes and their members, global enums and utility
//! functions. Extracted from `extension_api.json` by scripts/slim_api.py.

use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub struct NativeClass {
    pub inherits: String,
    pub instantiable: bool,
    /// name -> (return type, is_static)
    pub methods: HashMap<String, (String, bool)>,
    pub properties: HashMap<String, String>,
    pub signals: HashSet<String>,
    pub constants: HashMap<String, i64>,
    pub enums: HashSet<String>,
    pub enum_values: HashSet<String>,
}

pub struct BuiltinClass {
    pub methods: HashMap<String, (String, bool)>,
    pub members: HashMap<String, String>,
    pub constants: HashMap<String, String>,
    pub enums: HashSet<String>,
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
    pub utility_functions: HashMap<String, String>,
}

static ENGINE: OnceLock<Engine> = OnceLock::new();
static DATA: &str = include_str!("../data/engine-4.7.2.json");

pub fn engine() -> &'static Engine {
    ENGINE.get_or_init(|| {
        let v: Value = serde_json::from_str(DATA).expect("engine data");
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let methods = |m: &Value| -> HashMap<String, (String, bool)> {
            m.as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| (k.clone(), (s(&v[0]), v[1].as_bool().unwrap_or(false))))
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
                    properties: strmap(&c["properties"]),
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
        let mut builtins = HashMap::new();
        for (name, b) in v["builtins"].as_object().unwrap() {
            builtins.insert(
                name.clone(),
                BuiltinClass {
                    methods: methods(&b["methods"]),
                    members: strmap(&b["members"]),
                    constants: strmap(&b["constants"]),
                    enums: names(&b["enums"]),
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
        Engine {
            operators,
            classes,
            builtins,
            singletons: names(&v["singletons"]),
            global_enum_values,
            global_enums,
            utility_functions: strmap(&v["utility_functions"]),
        }
    })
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
                _ => return false,
            }
        }
    }

    /// `Variant::get_operator_return_type`, or None when the operator is
    /// not defined for these types.
    pub fn operator_return(&self, op: &str, left: &str, right: &str) -> Option<&str> {
        let k = |r: &str| (left.to_string(), op.to_string(), r.to_string());
        self.operators
            .get(&k(right))
            .or_else(|| self.operators.get(&k("Variant")))
            .map(|s| s.as_str())
    }
}
