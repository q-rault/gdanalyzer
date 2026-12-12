//! The types gdanalyzer infers for declarations written without one, and
//! adding one when the user asks for it.
//!
//! Types are never added on their own: [`declarations`] shows what is
//! inferred, for an editor's inlay hints, its hover, or a listing, and
//! [`add_type`] writes one declaration's type, on request. It refuses when
//! the type can't be written in GDScript (unknown, `Variant`, a script
//! without `class_name`...), when the script has errors, and when the
//! script with the type has an error it didn't have: `var x = 1` then
//! `x = "a"` is valid, `var x: int = 1` then `x = "a"` is not.
//!
//! ```
//! use gdanalyzer::{inferred, project::Project};
//!
//! let mut project = Project::new();
//! project.add_script("res://a.gd", "extends Node\n\nfunc f() -> void:\n\tvar speed = 4.0\n\tprint(speed)\n");
//! let found = inferred::project_declarations(&project, "res://a.gd").unwrap();
//! assert_eq!(found[0].name, "speed");
//! assert_eq!(found[0].annotation.as_deref(), Some("float"));
//! let typed = inferred::add_type(&project, "res://a.gd", 4, None).unwrap();
//! assert!(typed.contains("\tvar speed: float = 4.0\n"));
//! ```

use crate::ast::Kind;
use crate::project::Project;
use crate::script::ParsedScript;
use crate::types::{DataType, TypeKind, VariantType};

/// What a declaration declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclarationKind {
    Variable,
    Constant,
    Parameter,
    /// A `for` loop's variable.
    LoopVariable,
}

impl DeclarationKind {
    pub fn keyword(self) -> &'static str {
        match self {
            DeclarationKind::Variable => "var",
            DeclarationKind::Constant => "const",
            DeclarationKind::Parameter => "parameter",
            DeclarationKind::LoopVariable => "for",
        }
    }
}

/// A declaration written without a type, and the type inferred for it.
#[derive(Debug, Clone)]
pub struct InferredDeclaration {
    pub name: String,
    pub kind: DeclarationKind,
    /// Where its name is, as Godot counts: lines from 1, columns from 1.
    pub line: i32,
    pub column: i32,
    /// Written with `:=`: the inferred type is the declaration's type
    /// already. With `=` (or a loop variable), the value is a `Variant` the
    /// analyzer only infers a type for.
    pub colon_equal: bool,
    pub inferred: DataType,
    /// How to write the type in GDScript, when it can be: `int`,
    /// `Array[Node]`, `Player`, `State`, `Node.ProcessMode`.
    pub annotation: Option<String>,
    /// The bytes of the name in the source.
    name_end: usize,
}

/// The declarations of an analyzed script written without a type.
/// `project` tells which script classes can be named (their `class_name`).
pub fn declarations(project: Option<&Project>, script: &ParsedScript) -> Vec<InferredDeclaration> {
    let tree = &script.tree;
    let mut found = Vec::new();
    for (index, node) in tree.nodes.iter().enumerate() {
        let (kind, identifier, colon_equal, typed_node) = match &node.kind {
            Kind::Variable { a, .. } if a.datatype_specifier.is_none() => (
                DeclarationKind::Variable,
                a.identifier,
                a.infer_datatype,
                index,
            ),
            Kind::Constant(a) if a.datatype_specifier.is_none() => (
                DeclarationKind::Constant,
                a.identifier,
                a.infer_datatype,
                index,
            ),
            Kind::Parameter(a) if a.datatype_specifier.is_none() && a.initializer.is_some() => (
                DeclarationKind::Parameter,
                a.identifier,
                a.infer_datatype,
                index,
            ),
            Kind::For {
                variable: Some(v),
                datatype_specifier: None,
                ..
            } => (DeclarationKind::LoopVariable, *v, false, v.0 as usize),
            _ => continue,
        };
        let inferred = script
            .declared_types
            .get(&crate::ast::NodeId(typed_node as u32))
            .unwrap_or(&tree.nodes[typed_node].datatype)
            .clone();
        // Nothing inferred: unknown to the port, or a `Variant`.
        if inferred.unknown || matches!(inferred.kind, TypeKind::Unresolved | TypeKind::Variant) {
            continue;
        }
        let name_node = &tree[identifier];
        found.push(InferredDeclaration {
            name: tree.name_of(identifier),
            kind,
            line: name_node.start_line,
            column: name_node.start_column,
            colon_equal,
            annotation: annotation(project, script, &inferred),
            inferred,
            name_end: usize::from(name_node.span.end()),
        });
    }
    found.sort_by_key(|d| (d.line, d.column));
    found
}

/// [`declarations`] for a script of a project, analyzed there. `None` when
/// it can't be read.
pub fn project_declarations(project: &Project, path: &str) -> Option<Vec<InferredDeclaration>> {
    let source = project.source(path)?;
    let (script, _) = project.analyze_source(&source, path);
    Some(declarations(Some(project), &script))
}

/// Why [`add_type`] wrote nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddTypeError {
    /// The script can't be read.
    NotFound,
    /// The script has errors: their first message.
    ScriptHasErrors(String),
    /// No declaration without a type on that line (with that name).
    NoDeclaration,
    /// Several on that line: their names.
    Ambiguous(Vec<String>),
    /// The type can't be written in GDScript: what the analyzer knows of it.
    NotWritable(String),
    /// With the type, the script would have this error.
    WouldBreak { line: i32, message: String },
}

impl std::fmt::Display for AddTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AddTypeError::NotFound => write!(f, "the script can't be read"),
            AddTypeError::ScriptHasErrors(m) => write!(f, "the script has errors: {m}"),
            AddTypeError::NoDeclaration => write!(f, "no declaration without a type there"),
            AddTypeError::Ambiguous(names) => {
                write!(f, "several declarations there: {}", names.join(", "))
            }
            AddTypeError::NotWritable(t) => write!(f, "its type ({t}) can't be written"),
            AddTypeError::WouldBreak { line, message } => {
                write!(f, "with the type, line {line} would fail: {message}")
            }
        }
    }
}

impl std::error::Error for AddTypeError {}

/// The source of the script at `path` with the type of the declaration on
/// `line` (named `name`, when the line has several) written: `var x = 1`
/// becomes `var x: int = 1`, `var x := 1` becomes `var x: int = 1`. The
/// script is analyzed again with it, and the type is refused if that adds
/// an error. Other scripts are not checked again: a member's type can make
/// another script's use of it an error.
pub fn add_type(
    project: &Project,
    path: &str,
    line: i32,
    name: Option<&str>,
) -> Result<String, AddTypeError> {
    let source = project.source(path).ok_or(AddTypeError::NotFound)?;
    let (script, _) = project.analyze_source(&source, path);
    if let Some(e) = script.errors.first() {
        return Err(AddTypeError::ScriptHasErrors(e.message.clone()));
    }
    let mut candidates: Vec<InferredDeclaration> = declarations(Some(project), &script)
        .into_iter()
        .filter(|d| d.line == line && name.is_none_or(|n| d.name == n))
        .collect();
    let declaration = match candidates.len() {
        0 => return Err(AddTypeError::NoDeclaration),
        1 => candidates.remove(0),
        _ => {
            return Err(AddTypeError::Ambiguous(
                candidates.into_iter().map(|d| d.name).collect(),
            ));
        }
    };
    let Some(annotation) = &declaration.annotation else {
        return Err(AddTypeError::NotWritable(declaration.inferred.to_string()));
    };
    let edited = write_type(&source, &declaration, annotation)
        .ok_or_else(|| AddTypeError::NotWritable(declaration.inferred.to_string()))?;
    let (after, _) = project.analyze_source(&edited, path);
    if let Some(e) = after.errors.first() {
        return Err(AddTypeError::WouldBreak {
            line: e.start_line,
            message: e.message.clone(),
        });
    }
    Ok(edited)
}

/// `source` with `annotation` written after the declaration's name.
fn write_type(source: &str, d: &InferredDeclaration, annotation: &str) -> Option<String> {
    let (before, after) = source.split_at(d.name_end);
    if d.colon_equal {
        // `name := value` → `name: T = value`.
        let gap = after.len() - after.trim_start_matches([' ', '\t']).len();
        let rest = after[gap..].strip_prefix(":=")?;
        return Some(format!("{before}: {annotation} ={rest}"));
    }
    Some(format!("{before}: {annotation}{after}"))
}

/// How `t` is written in GDScript, if it can be.
fn annotation(project: Option<&Project>, script: &ParsedScript, t: &DataType) -> Option<String> {
    if t.unknown || t.is_meta_type || t.is_pseudo_type {
        return None;
    }
    match t.kind {
        TypeKind::Builtin => match t.builtin_type {
            VariantType::Nil => None,
            VariantType::Array => match t.container_element_types.first() {
                Some(e) => Some(format!("Array[{}]", annotation(project, script, e)?)),
                None => Some("Array".into()),
            },
            VariantType::Dictionary => match t.container_element_types.len() {
                0 => Some("Dictionary".into()),
                _ => {
                    let key = t.get_container_element_type_or_variant(0);
                    let value = t.get_container_element_type_or_variant(1);
                    let spell = |e: &DataType| {
                        if e.kind == TypeKind::Variant && !e.unknown {
                            Some("Variant".to_string())
                        } else {
                            annotation(project, script, e)
                        }
                    };
                    Some(format!("Dictionary[{}, {}]", spell(&key)?, spell(&value)?))
                }
            },
            _ => Some(t.builtin_type.name().to_string()),
        },
        TypeKind::Native => Some(t.native_type.clone()).filter(|n| !n.is_empty()),
        TypeKind::Class => {
            // A script class named by its `class_name`, which must be the
            // head of its script.
            let name = &t.class_name;
            let path = project?.class_path(name)?;
            if path != t.script_path {
                return None;
            }
            let head = if path == script.script_path {
                script.head
            } else {
                project?.analyzed(path)?.head
            };
            (head.is_some() && head == t.class_type).then(|| name.clone())
        }
        TypeKind::Enum => {
            let full = &t.native_type;
            match full.strip_prefix("res://") {
                // A native or global enum: `Node.ProcessMode`, `Error`.
                None => Some(full.clone()).filter(|n| !n.is_empty()),
                Some(_) => {
                    // `res://path.gd.Enum`: an enum of a script's main class.
                    let (path, enum_name) = full.rsplit_once('.')?;
                    if path.contains("::") || !is_identifier(enum_name) {
                        return None;
                    }
                    if path == script.script_path {
                        return Some(enum_name.to_string());
                    }
                    let class = project?
                        .class_names()
                        .into_iter()
                        .find(|c| project.and_then(|p| p.class_path(c)) == Some(path))?;
                    Some(format!("{class}.{enum_name}"))
                }
            }
        }
        _ => None,
    }
}

fn is_identifier(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| c == '_' || c.is_alphanumeric())
        && !s.starts_with(|c: char| c.is_ascii_digit())
}
