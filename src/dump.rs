//! A canonical text form of a parse tree, to compare two trees built in
//! different ways (gdanalyzer's parser and the lowering from gdsyntax).
//!
//! Nodes are numbered in the order of a walk from the script's class along
//! the edges a node owns (its children); references to other nodes (an
//! identifier's declaration, a block's parent...) print that number, so two
//! trees compare equal whatever order their nodes were allocated in.

use crate::ast::*;
use std::collections::HashMap;
use std::fmt::Write;

/// The children a node owns, in a fixed order.
fn children(tree: &Tree, id: NodeId) -> Vec<NodeId> {
    let n = &tree[id];
    let mut c: Vec<NodeId> = n.annotations.clone();
    let opt = |c: &mut Vec<NodeId>, o: &Option<NodeId>| c.extend(o.iter().copied());
    let assignable = |c: &mut Vec<NodeId>, a: &Assignable| {
        c.push(a.identifier);
        c.extend(a.datatype_specifier);
        c.extend(a.initializer);
    };
    match &n.kind {
        Kind::Annotation { arguments, .. } => c.extend(arguments),
        Kind::Array { elements } => c.extend(elements),
        Kind::Assert { condition, message } => {
            opt(&mut c, condition);
            opt(&mut c, message);
        }
        Kind::Assignment { assignee, assigned_value, .. } => {
            opt(&mut c, assignee);
            opt(&mut c, assigned_value);
        }
        Kind::Await { to_await } => opt(&mut c, to_await),
        Kind::BinaryOp { left, right, .. } => {
            opt(&mut c, left);
            opt(&mut c, right);
        }
        Kind::Call { callee, arguments, .. } => {
            opt(&mut c, callee);
            c.extend(arguments);
        }
        Kind::Cast { operand, cast_type } => {
            opt(&mut c, operand);
            opt(&mut c, cast_type);
        }
        Kind::Class(k) => {
            opt(&mut c, &k.identifier);
            c.extend(&k.extends);
            for m in &k.members {
                if m.kind != MemberKind::EnumValue {
                    c.push(m.node);
                }
            }
        }
        Kind::Constant(a) | Kind::Parameter(a) => assignable(&mut c, a),
        Kind::Dictionary { elements, .. } => {
            for (k, v) in elements {
                opt(&mut c, k);
                opt(&mut c, v);
            }
        }
        Kind::Enum { identifier, values } => {
            opt(&mut c, identifier);
            for v in values {
                c.push(v.identifier);
                opt(&mut c, &v.custom_value);
            }
        }
        Kind::For { variable, datatype_specifier, list, loop_body } => {
            opt(&mut c, variable);
            opt(&mut c, datatype_specifier);
            opt(&mut c, list);
            opt(&mut c, loop_body);
        }
        Kind::Function(f) => {
            opt(&mut c, &f.identifier);
            c.extend(&f.parameters);
            opt(&mut c, &f.rest_parameter);
            opt(&mut c, &f.return_type);
            opt(&mut c, &f.body);
        }
        Kind::If { condition, true_block, false_block } => {
            opt(&mut c, condition);
            opt(&mut c, true_block);
            opt(&mut c, false_block);
        }
        Kind::Lambda { function, .. } => c.push(*function),
        Kind::Match { test, branches } => {
            opt(&mut c, test);
            c.extend(branches);
        }
        Kind::MatchBranch { patterns, block, guard_body, .. } => {
            c.extend(patterns);
            opt(&mut c, guard_body);
            opt(&mut c, block);
        }
        Kind::Pattern { node, array, dictionary, .. } => {
            opt(&mut c, node);
            c.extend(array);
            for (k, v) in dictionary {
                opt(&mut c, k);
                opt(&mut c, v);
            }
        }
        Kind::Preload { path, .. } => opt(&mut c, path),
        Kind::Return { value, .. } => opt(&mut c, value),
        Kind::Signal { identifier, parameters, .. } => {
            c.push(*identifier);
            c.extend(parameters);
        }
        Kind::Subscript { base, index, .. } => {
            opt(&mut c, base);
            opt(&mut c, index);
        }
        Kind::Suite(s) => c.extend(&s.statements),
        Kind::TernaryOp { condition, true_expr, false_expr } => {
            opt(&mut c, true_expr);
            opt(&mut c, condition);
            opt(&mut c, false_expr);
        }
        Kind::Type { type_chain, container_types } => {
            c.extend(type_chain);
            c.extend(container_types);
        }
        Kind::TypeTest { operand, test_type } => {
            opt(&mut c, operand);
            opt(&mut c, test_type);
        }
        Kind::UnaryOp { operand, .. } => opt(&mut c, operand),
        Kind::Variable { a, setter, getter, .. } => {
            assignable(&mut c, a);
            opt(&mut c, setter);
            opt(&mut c, getter);
        }
        Kind::While { condition, loop_body } => {
            opt(&mut c, condition);
            opt(&mut c, loop_body);
        }
        Kind::Break | Kind::Breakpoint | Kind::Continue | Kind::GetNode { .. } | Kind::Identifier { .. } | Kind::Literal { .. } => {}
        Kind::Pass | Kind::SelfNode { .. } => {}
    }
    c
}

pub struct Dump {
    /// One line per node: its kind and fields, references as numbers.
    pub structure: Vec<String>,
    /// One line per node: its extents.
    pub extents: Vec<String>,
}

pub fn dump(tree: &Tree, head: NodeId) -> Dump {
    let mut order = vec![];
    let mut index: HashMap<NodeId, usize> = HashMap::new();
    let mut stack = vec![head];
    while let Some(id) = stack.pop() {
        if index.contains_key(&id) {
            continue;
        }
        index.insert(id, order.len());
        order.push(id);
        let mut c = children(tree, id);
        c.reverse();
        stack.extend(c);
    }
    let r = |id: &NodeId| index.get(id).map(|i| format!("#{i}")).unwrap_or_else(|| "#?".into());
    let ro = |id: &Option<NodeId>| id.as_ref().map(r).unwrap_or_else(|| "-".into());
    let mut structure = vec![];
    let mut extents = vec![];
    for (i, id) in order.iter().enumerate() {
        let n = &tree[*id];
        let mut s = format!("#{i} ");
        let kids: Vec<String> = children(tree, *id).iter().map(r).collect();
        match &n.kind {
            Kind::Class(k) => {
                let members: Vec<String> = k.members.iter().map(|m| format!("{}:{:?}:{}", m.name, m.kind, r(&m.node))).collect();
                write!(
                    s,
                    "Class fqcn={} outer={} extends_path={:?} used={} tool={} abstract={} static_data={} static_unload={} members=[{}]",
                    k.fqcn,
                    ro(&k.outer),
                    k.extends_path,
                    k.extends_used,
                    k.is_tool,
                    k.is_abstract,
                    k.has_static_data,
                    k.annotated_static_unload,
                    members.join(" ")
                )
                .unwrap();
            }
            Kind::Function(f) => {
                let pi: std::collections::BTreeMap<_, _> = f.parameters_indices.iter().collect();
                write!(
                    s,
                    "Function static={} abstract={} coroutine={} lambda={} rest={} params={:?}",
                    f.is_static,
                    f.is_abstract,
                    f.is_coroutine,
                    ro(&f.source_lambda),
                    ro(&f.rest_parameter),
                    pi
                )
                .unwrap();
            }
            Kind::Suite(su) => {
                let locals: Vec<String> =
                    su.locals.iter().map(|l| format!("{}:{:?}:{}:{}:L{}", l.name, l.kind, r(&l.node), ro(&l.source_function), l.start_line)).collect();
                write!(
                    s,
                    "Suite parent={} function={} if={} return={} continue={} unreachable={} loop={} locals=[{}]",
                    ro(&su.parent_block),
                    ro(&su.parent_function),
                    ro(&su.parent_if),
                    su.has_return,
                    su.has_continue,
                    su.has_unreachable_code,
                    su.is_in_loop,
                    locals.join(" ")
                )
                .unwrap();
            }
            Kind::Identifier { name, source, source_node, suite, source_function, usages } => {
                write!(s, "Identifier {name} {source:?} node={} suite={} function={} usages={usages}", ro(source_node), ro(suite), ro(source_function))
                    .unwrap();
            }
            Kind::Variable { a, property, setter_parameter, exported, onready, assignments, is_static, .. } => {
                write!(
                    s,
                    "Variable infer={} usages={} property={property:?} setter_param={} exported={exported} onready={onready} assignments={assignments} static={is_static}",
                    a.infer_datatype,
                    a.usages,
                    ro(setter_parameter)
                )
                .unwrap();
            }
            Kind::Constant(a) => write!(s, "Constant infer={} usages={}", a.infer_datatype, a.usages).unwrap(),
            Kind::Parameter(a) => write!(s, "Parameter infer={} usages={}", a.infer_datatype, a.usages).unwrap(),
            Kind::Lambda { parent_function, parent_lambda, .. } => write!(s, "Lambda parent_function={} parent_lambda={}", ro(parent_function), ro(parent_lambda)).unwrap(),
            Kind::SelfNode { current_class } => write!(s, "Self class={}", ro(current_class)).unwrap(),
            Kind::Enum { values, .. } => {
                let v: Vec<String> = values.iter().map(|v| format!("{}:{}:L{}:{}", v.index, ro(&v.parent_enum), v.line, r(&v.identifier))).collect();
                write!(s, "Enum [{}]", v.join(" ")).unwrap();
            }
            Kind::Signal { parameters_indices, usages, .. } => {
                let pi: std::collections::BTreeMap<_, _> = parameters_indices.iter().collect();
                write!(s, "Signal params={pi:?} usages={usages}").unwrap();
            }
            Kind::Pattern { kind, binds, .. } => {
                let b: Vec<String> = binds.iter().map(|(n, id)| format!("{n}:{}", r(id))).collect();
                write!(s, "Pattern {kind:?} binds=[{}]", b.join(" ")).unwrap();
            }
            Kind::MatchBranch { has_wildcard, .. } => write!(s, "MatchBranch wildcard={has_wildcard}").unwrap(),
            Kind::Literal { value } => write!(s, "Literal {value:?}").unwrap(),
            Kind::Dictionary { lua_style, .. } => write!(s, "Dictionary lua={lua_style}").unwrap(),
            Kind::Call { function_name, is_super, .. } => write!(s, "Call {function_name} super={is_super}").unwrap(),
            other => {
                // Variant name and scalar fields, without node ids.
                let d = format!("{other:?}");
                let name: String = d.chars().take_while(|c| c.is_alphanumeric()).collect();
                write!(s, "{name}").unwrap();
                match other {
                    Kind::Annotation { name, .. } => write!(s, " {name}").unwrap(),
                    Kind::BinaryOp { operation, .. } => write!(s, " {operation:?}").unwrap(),
                    Kind::UnaryOp { operation, .. } => write!(s, " {operation:?}").unwrap(),
                    Kind::Assignment { operation, .. } => write!(s, " {operation:?}").unwrap(),
                    Kind::Subscript { is_attribute, .. } => write!(s, " attribute={is_attribute}").unwrap(),
                    Kind::GetNode { full_path, use_dollar } => write!(s, " {full_path:?} dollar={use_dollar}").unwrap(),
                    Kind::Preload { resolved_path, .. } => write!(s, " {resolved_path:?}").unwrap(),
                    _ => {}
                }
            }
        }
        write!(s, " const={} reduced={:?} children=[{}]", n.is_constant, n.reduced_value, kids.join(" ")).unwrap();
        structure.push(s);
        extents.push(format!("#{i} {}:{}-{}:{}", n.start_line, n.start_column, n.end_line, n.end_column));
    }
    Dump { structure, extents }
}
