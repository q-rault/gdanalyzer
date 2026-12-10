//! How much of a script gdanalyzer types: its expressions whose type it
//! knows. Where it doesn't (an *unknown* type), it checks nothing that
//! involves the expression, so a script with no unknown type is one it
//! judges as Godot does. `gdcompile --hybrid` asks Godot only about the
//! others, and the weekly benches publish the totals (`docs/fidelity.json`).

use std::collections::{BTreeMap, HashSet};

use crate::ast::Kind;
use crate::script::ParsedScript;

/// A script's expressions, and those of an unknown type.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TypeCoverage {
    pub expressions: usize,
    pub unknown: usize,
    /// The unknown ones by kind of expression (`Subscript`, `Identifier`).
    pub unknown_by_kind: BTreeMap<&'static str, usize>,
}

impl TypeCoverage {
    /// Whether every expression's type is known.
    pub fn is_complete(&self) -> bool {
        self.unknown == 0
    }
}

/// The type coverage of an analyzed script. A method call's callee
/// (`$Music.play`) doesn't count: neither Godot nor gdanalyzer types it, the
/// call is.
pub fn type_coverage(script: &ParsedScript) -> TypeCoverage {
    let nodes = &script.tree.nodes;
    let callees: HashSet<u32> = nodes
        .iter()
        .filter_map(|n| match &n.kind {
            Kind::Call {
                callee: Some(callee),
                ..
            } => Some(callee.0),
            _ => None,
        })
        .collect();
    let mut coverage = TypeCoverage::default();
    for (index, node) in nodes.iter().enumerate() {
        if !node.is_expression() || callees.contains(&(index as u32)) {
            continue;
        }
        coverage.expressions += 1;
        if node.datatype.unknown {
            coverage.unknown += 1;
            *coverage
                .unknown_by_kind
                .entry(kind_name(&node.kind))
                .or_default() += 1;
        }
    }
    coverage
}

fn kind_name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Array { .. } => "Array",
        Kind::Assignment { .. } => "Assignment",
        Kind::Await { .. } => "Await",
        Kind::BinaryOp { .. } => "BinaryOp",
        Kind::Call { .. } => "Call",
        Kind::Cast { .. } => "Cast",
        Kind::Dictionary { .. } => "Dictionary",
        Kind::GetNode { .. } => "GetNode",
        Kind::Identifier { .. } => "Identifier",
        Kind::Lambda { .. } => "Lambda",
        Kind::Literal { .. } => "Literal",
        Kind::Preload { .. } => "Preload",
        Kind::SelfNode { .. } => "Self",
        Kind::Subscript { .. } => "Subscript",
        Kind::TernaryOp { .. } => "TernaryOp",
        Kind::TypeTest { .. } => "TypeTest",
        Kind::UnaryOp { .. } => "UnaryOp",
        _ => "Other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;

    fn coverage_of(source: &str) -> TypeCoverage {
        let mut project = Project::new();
        project.add_script("res://a.gd", source);
        let (script, _) = project.analyze_source(source, "res://a.gd");
        type_coverage(&script)
    }

    #[test]
    fn typed_code_is_complete_and_callees_dont_count() {
        let c =
            coverage_of("extends Node\n\n\nfunc f(x: int) -> int:\n\tprint(x)\n\treturn x + 1\n");
        assert!(c.is_complete(), "{c:?}");
        assert!(c.expressions >= 4, "{c:?}");
        // `$Music.play()`: the callee isn't typed, the call is.
        let c = coverage_of("extends Node\n\n\nfunc f() -> void:\n\t$Music.play()\n");
        assert!(c.is_complete(), "{c:?}");
    }
}
