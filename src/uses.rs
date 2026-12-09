//! Which other scripts a script uses, as the analysis resolved it: the
//! exact counterpart of `gdsyntax::project`, which reads names from the
//! text. A local variable named like a class is not that class, and a value
//! whose type comes from another script uses that script, named or not.
//!
//! ```
//! use gdanalyzer::{project::Project, uses};
//!
//! let mut project = Project::new();
//! project.add_script("res://enemy.gd", "class_name Enemy\nextends Node\n\nvar hp := 3\n");
//! project.add_script("res://spawner.gd", "class_name Spawner\nextends Node\n\nfunc make() -> Enemy:\n\treturn Enemy.new()\n");
//! project.add_script(
//!     "res://game.gd",
//!     "extends Node\n\n\nfunc f(spawner: Spawner) -> void:\n\tvar Enemy := 1\n\tprint(Enemy, spawner.make().hp)\n",
//! );
//! let found = uses::script_uses(&project, "res://game.gd").unwrap();
//! assert_eq!(
//!     found.iter().map(|u| (u.path.as_str(), u.kind, u.line)).collect::<Vec<_>>(),
//!     [("res://spawner.gd", uses::UseKind::ClassName, 4), ("res://enemy.gd", uses::UseKind::Type, 6)],
//! );
//! ```

use std::collections::BTreeMap;

use crate::ast::Kind;
use crate::project::Project;

/// How a script uses another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UseKind {
    /// The other script's `class_name`, written: `Enemy.new()`, `var e: Enemy`.
    ClassName,
    /// An autoload, by its name.
    Autoload,
    /// A value or type from the other script, reached without naming it:
    /// `spawner.make().hp` when `make()` returns an `Enemy`.
    Type,
}

/// One script another uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptUse {
    /// The `res://` path of the script used.
    pub path: String,
    pub kind: UseKind,
    /// The first line it is used on this way, from 1.
    pub line: i32,
}

/// The scripts the script at `path` uses by name or by type, each once per
/// kind, at its first line, in line order; a script used by name is not
/// listed again as a type. `None` when the script can't be read, or has
/// errors (its analysis may have stopped early, as Godot's does): only its
/// text can tell then. Paths (`preload`, `extends "…"`)
/// are left to the text, which says them exactly already.
pub fn script_uses(project: &Project, path: &str) -> Option<Vec<ScriptUse>> {
    let source = project.source(path)?;
    let (script, parsed) = project.analyze_source(&source, path);
    if !parsed || !script.errors.is_empty() {
        return None;
    }
    let mut first: BTreeMap<(String, UseKind), i32> = BTreeMap::new();
    for node in &script.tree.nodes {
        // A type written by name (`var e: Enemy`, `x as Enemy`): its name says
        // which class, even where the analysis doesn't type the node.
        if let Kind::Type { type_chain, .. } = &node.kind
            && let Some(Kind::Identifier { name, .. }) =
                type_chain.first().map(|n| &script.tree[*n].kind)
            && let Some(used) = project.class_path(name)
            && used != path
        {
            let line = first
                .entry((used.to_string(), UseKind::ClassName))
                .or_insert(node.start_line);
            *line = (*line).min(node.start_line);
            continue;
        }
        let used = &node.datatype.script_path;
        if used.is_empty() || used == path || node.datatype.unknown || node.start_line < 1 {
            continue;
        }
        let kind = match &node.kind {
            Kind::Identifier { name, .. } if project.class_path(name) == Some(used.as_str()) => {
                UseKind::ClassName
            }
            Kind::Identifier { name, .. }
                if project.is_autoload(name)
                    && project.autoload_path(name) == Some(used.as_str()) =>
            {
                UseKind::Autoload
            }
            Kind::Type { .. } => continue,
            _ => UseKind::Type,
        };
        let line = first.entry((used.clone(), kind)).or_insert(node.start_line);
        *line = (*line).min(node.start_line);
    }
    let named: Vec<String> = first
        .keys()
        .filter(|(_, kind)| *kind != UseKind::Type)
        .map(|(path, _)| path.clone())
        .collect();
    let mut found: Vec<ScriptUse> = first
        .into_iter()
        .filter(|((path, kind), _)| *kind != UseKind::Type || !named.contains(path))
        .map(|((path, kind), line)| ScriptUse { path, kind, line })
        .collect();
    found.sort_by(|a, b| (a.line, a.kind, &a.path).cmp(&(b.line, b.kind, &b.path)));
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autoloads_and_node_paths() {
        let mut project = Project::new();
        project.add_script("res://clock.gd", "extends Node\n\nvar tick := 0\n");
        project.add_autoload("Clock", "res://clock.gd");
        project.add_script("res://hp.gd", "class_name Health\nextends Node\n");
        project.add_script(
            "res://a.gd",
            "extends Node\n\n@onready var hp: Node = $Health\n\n\nfunc f() -> void:\n\tprint(Clock.tick, hp)\n",
        );
        let found = script_uses(&project, "res://a.gd").unwrap();
        // `$Health` is a node path, not the class.
        assert_eq!(
            found
                .iter()
                .map(|u| (u.path.as_str(), u.kind))
                .collect::<Vec<_>>(),
            [("res://clock.gd", UseKind::Autoload)]
        );
    }

    #[test]
    fn none_when_the_analysis_fails() {
        let mut project = Project::new();
        project.add_script(
            "res://a.gd",
            "extends NoSuchBase\n\nfunc f() -> void:\n\tpass\n",
        );
        assert!(script_uses(&project, "res://a.gd").is_none());
        assert!(script_uses(&project, "res://missing.gd").is_none());
    }
}
