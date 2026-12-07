//! The parse tree of `gdscript_parser.h`, as an arena: nodes refer to each
//! other by `NodeId` where Godot uses pointers, so the analyzer can annotate
//! them in place as Godot's does.

use crate::types::DataType;
use crate::variant::Variant;
pub use gdsyntax::rowan::{TextRange, TextSize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    None,
    Addition,
    Subtraction,
    Multiplication,
    Division,
    Modulo,
    Power,
    BitShiftLeft,
    BitShiftRight,
    BitAnd,
    BitOr,
    BitXor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Addition,
    Subtraction,
    Multiplication,
    Division,
    Modulo,
    Power,
    BitLeftShift,
    BitRightShift,
    BitAnd,
    BitOr,
    BitXor,
    LogicAnd,
    LogicOr,
    ContentTest,
    CompEqual,
    CompNotEqual,
    CompLess,
    CompLessEqual,
    CompGreater,
    CompGreaterEqual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Positive,
    Negative,
    Complement,
    LogicNot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentifierSource {
    Undefined,
    FunctionParameter,
    LocalVariable,
    LocalConstant,
    LocalIterator,
    LocalBind,
    MemberVariable,
    MemberConstant,
    MemberFunction,
    MemberSignal,
    MemberClass,
    InheritedVariable,
    StaticVariable,
    NativeClass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternKind {
    Literal,
    Expression,
    Bind,
    Array,
    Dictionary,
    Rest,
    Wildcard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberKind {
    Class,
    Constant,
    Function,
    Signal,
    Variable,
    Enum,
    EnumValue,
    Group,
}

#[derive(Debug, Clone)]
pub struct EnumValue {
    pub identifier: NodeId,
    pub custom_value: Option<NodeId>,
    pub parent_enum: Option<NodeId>,
    pub index: i32,
    pub resolved: bool,
    pub value: i64,
    pub line: i32,
}

#[derive(Debug, Clone)]
pub struct Member {
    pub kind: MemberKind,
    /// The member's node (for an enum value, its identifier).
    pub node: NodeId,
    pub name: String,
    pub enum_value: Option<EnumValue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalKind {
    Constant,
    Variable,
    Parameter,
    ForVariable,
    PatternBind,
}

#[derive(Debug, Clone)]
pub struct Local {
    pub kind: LocalKind,
    pub node: NodeId,
    pub name: String,
    pub source_function: Option<NodeId>,
    pub start_line: i32,
}

#[derive(Debug, Clone, Default)]
pub struct ClassData {
    pub identifier: Option<NodeId>,
    pub members: Vec<Member>,
    pub members_indices: HashMap<String, usize>,
    pub outer: Option<NodeId>,
    pub extends_used: bool,
    pub onready_used: bool,
    pub is_abstract: bool,
    pub is_tool: bool,
    pub has_static_data: bool,
    pub annotated_static_unload: bool,
    pub extends_path: String,
    pub extends: Vec<NodeId>,
    pub base_type: DataType,
    pub fqcn: String,
    pub resolved_interface: bool,
    pub resolved_body: bool,
}

impl ClassData {
    pub fn has_member(&self, name: &str) -> bool {
        self.members_indices.contains_key(name)
    }
    pub fn get_member(&self, name: &str) -> Option<&Member> {
        self.members_indices.get(name).map(|i| &self.members[*i])
    }
    pub fn add_member(&mut self, member: Member) {
        self.members_indices
            .insert(member.name.clone(), self.members.len());
        self.members.push(member);
    }
}

#[derive(Debug, Clone, Default)]
pub struct FunctionData {
    pub identifier: Option<NodeId>,
    pub parameters: Vec<NodeId>,
    pub parameters_indices: HashMap<String, usize>,
    pub rest_parameter: Option<NodeId>,
    pub return_type: Option<NodeId>,
    pub body: Option<NodeId>,
    pub is_abstract: bool,
    pub is_static: bool,
    pub is_coroutine: bool,
    pub source_lambda: Option<NodeId>,
    /// gdanalyzer only: a syntax error breaks the signature (`func f(a, :`),
    /// so its parameters may not be the ones meant: calls to it can't be
    /// checked against them.
    pub broken_signature: bool,
    /// gdanalyzer only: a syntax error inside or right after the function
    /// may have cut its body short (an unexpected indent ends it), so what
    /// its body lacks (a `return`) can't be checked.
    pub body_may_be_cut: bool,
    pub resolved_signature: bool,
    pub resolved_body: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SuiteData {
    pub parent_block: Option<NodeId>,
    pub statements: Vec<NodeId>,
    pub locals: Vec<Local>,
    pub locals_indices: HashMap<String, usize>,
    pub parent_function: Option<NodeId>,
    pub parent_if: Option<NodeId>,
    pub has_return: bool,
    pub has_continue: bool,
    pub has_unreachable_code: bool,
    pub is_in_loop: bool,
}

impl SuiteData {
    pub fn has_local(&self, name: &str) -> bool {
        self.locals_indices.contains_key(name)
    }
    pub fn add_local(&mut self, local: Local) {
        self.locals_indices
            .insert(local.name.clone(), self.locals.len());
        self.locals.push(local);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyStyle {
    None,
    Inline,
    SetGet,
}

/// What VariableNode, ConstantNode and ParameterNode share (AssignableNode).
#[derive(Debug, Clone)]
pub struct Assignable {
    pub identifier: NodeId,
    pub initializer: Option<NodeId>,
    pub datatype_specifier: Option<NodeId>,
    pub infer_datatype: bool,
    pub use_conversion_assign: bool,
    pub usages: i32,
}

#[derive(Debug, Clone)]
pub enum Kind {
    Annotation {
        name: String,
        arguments: Vec<NodeId>,
    },
    Array {
        elements: Vec<NodeId>,
    },
    Assert {
        condition: Option<NodeId>,
        message: Option<NodeId>,
    },
    Assignment {
        operation: AssignOp,
        assignee: Option<NodeId>,
        assigned_value: Option<NodeId>,
        use_conversion_assign: bool,
    },
    Await {
        to_await: Option<NodeId>,
    },
    BinaryOp {
        operation: BinaryOp,
        left: Option<NodeId>,
        right: Option<NodeId>,
    },
    Break,
    Breakpoint,
    Call {
        callee: Option<NodeId>,
        arguments: Vec<NodeId>,
        function_name: String,
        is_super: bool,
        is_static: bool,
    },
    Cast {
        operand: Option<NodeId>,
        cast_type: Option<NodeId>,
    },
    Class(Box<ClassData>),
    Constant(Assignable),
    Continue,
    Dictionary {
        elements: Vec<(Option<NodeId>, Option<NodeId>)>,
        lua_style: bool,
    },
    Enum {
        identifier: Option<NodeId>,
        values: Vec<EnumValue>,
    },
    /// gdanalyzer only: an expression a syntax error breaks (`1 +`,
    /// `foo(a,, b)`), or one that may depend on code a syntax error
    /// swallowed. It has an unknown type, so no check involves it, and
    /// holds what could be lowered of it (its operands, the arguments of a
    /// call...), for their spans and the usages of what they name. Godot
    /// doesn't analyze a script with syntax errors; gdanalyzer does, but
    /// reports nothing about the broken parts.
    Error {
        children: Vec<NodeId>,
    },
    For {
        variable: Option<NodeId>,
        datatype_specifier: Option<NodeId>,
        list: Option<NodeId>,
        loop_body: Option<NodeId>,
    },
    Function(Box<FunctionData>),
    GetNode {
        full_path: String,
        use_dollar: bool,
    },
    Identifier {
        name: String,
        source: IdentifierSource,
        source_node: Option<NodeId>,
        suite: Option<NodeId>,
        source_function: Option<NodeId>,
        usages: i32,
    },
    If {
        condition: Option<NodeId>,
        true_block: Option<NodeId>,
        false_block: Option<NodeId>,
    },
    Lambda {
        function: NodeId,
        parent_function: Option<NodeId>,
        parent_lambda: Option<NodeId>,
        captures: Vec<NodeId>,
        use_self: bool,
    },
    Literal {
        value: Variant,
    },
    Match {
        test: Option<NodeId>,
        branches: Vec<NodeId>,
    },
    MatchBranch {
        patterns: Vec<NodeId>,
        block: Option<NodeId>,
        has_wildcard: bool,
        guard_body: Option<NodeId>,
    },
    Parameter(Assignable),
    Pass,
    Pattern {
        kind: PatternKind,
        node: Option<NodeId>,
        array: Vec<NodeId>,
        dictionary: Vec<(Option<NodeId>, Option<NodeId>)>,
        binds: Vec<(String, NodeId)>,
    },
    Preload {
        path: Option<NodeId>,
        resolved_path: String,
    },
    Return {
        value: Option<NodeId>,
        void_return: bool,
    },
    SelfNode {
        current_class: Option<NodeId>,
    },
    Signal {
        identifier: NodeId,
        parameters: Vec<NodeId>,
        parameters_indices: HashMap<String, usize>,
        usages: i32,
    },
    Subscript {
        base: Option<NodeId>,
        index: Option<NodeId>,
        is_attribute: bool,
    },
    Suite(Box<SuiteData>),
    TernaryOp {
        condition: Option<NodeId>,
        true_expr: Option<NodeId>,
        false_expr: Option<NodeId>,
    },
    Type {
        type_chain: Vec<NodeId>,
        container_types: Vec<NodeId>,
    },
    TypeTest {
        operand: Option<NodeId>,
        test_type: Option<NodeId>,
    },
    UnaryOp {
        operation: UnaryOp,
        operand: Option<NodeId>,
    },
    Variable {
        a: Assignable,
        property: PropertyStyle,
        setter: Option<NodeId>,
        getter: Option<NodeId>,
        setter_parameter: Option<NodeId>,
        exported: bool,
        onready: bool,
        assignments: i32,
        is_static: bool,
    },
    While {
        condition: Option<NodeId>,
        loop_body: Option<NodeId>,
    },
}

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: Kind,
    pub start_line: i32,
    pub start_column: i32,
    pub end_line: i32,
    pub end_column: i32,
    /// The bytes of the source the node was lowered from: the range of
    /// that gdsyntax node or token, without the comments, whitespace,
    /// newlines and statement-ending semicolons around it (`syntax.root().covering_element(span)` finds it
    /// back). Unlike the line and column extents above, which reproduce
    /// Godot's, it is exact: a binary operation spans its operands, a
    /// declaration its annotations on the same line, a parenthesized
    /// expression its parentheses (but `(a)` lowers to `a`, which spans
    /// `a` only). Nodes Godot's parser adds have the span of what they
    /// stand for: an `elif`'s `else` block and the `if` in it span from
    /// `elif` to the end of the chain, a `not in` or `is not` negation spans
    /// the whole test, an inline setter or getter spans its accessor. An
    /// empty body (a function without one, an `EMPTY_FILE` script) has an
    /// empty span where it would start.
    pub span: TextRange,
    pub annotations: Vec<NodeId>,
    pub datatype: DataType,
    // ExpressionNode
    pub reduced: bool,
    pub is_constant: bool,
    pub reduced_value: Variant,
}

impl Node {
    pub fn is_expression(&self) -> bool {
        matches!(
            self.kind,
            Kind::Array { .. }
                | Kind::Assignment { .. }
                | Kind::Await { .. }
                | Kind::BinaryOp { .. }
                | Kind::Call { .. }
                | Kind::Cast { .. }
                | Kind::Dictionary { .. }
                | Kind::Error { .. }
                | Kind::GetNode { .. }
                | Kind::Identifier { .. }
                | Kind::Lambda { .. }
                | Kind::Literal { .. }
                | Kind::Preload { .. }
                | Kind::SelfNode { .. }
                | Kind::Subscript { .. }
                | Kind::TernaryOp { .. }
                | Kind::TypeTest { .. }
                | Kind::UnaryOp { .. }
        )
    }

    pub fn identifier_name(&self) -> Option<&str> {
        match &self.kind {
            Kind::Identifier { name, .. } => Some(name),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    pub fn add(&mut self, kind: Kind) -> NodeId {
        self.nodes.push(Node {
            kind,
            start_line: -1,
            start_column: -1,
            end_line: -1,
            end_column: -1,
            span: TextRange::default(),
            annotations: Vec::new(),
            datatype: DataType::default(),
            reduced: false,
            is_constant: false,
            reduced_value: Variant::Nil,
        });
        NodeId(self.nodes.len() as u32 - 1)
    }
}

impl std::ops::Index<NodeId> for Tree {
    type Output = Node;
    fn index(&self, id: NodeId) -> &Node {
        &self.nodes[id.0 as usize]
    }
}

impl std::ops::IndexMut<NodeId> for Tree {
    fn index_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.0 as usize]
    }
}

impl Tree {
    pub fn class(&self, id: NodeId) -> &ClassData {
        match &self[id].kind {
            Kind::Class(c) => c,
            _ => panic!("not a class"),
        }
    }
    pub fn class_mut(&mut self, id: NodeId) -> &mut ClassData {
        match &mut self[id].kind {
            Kind::Class(c) => c,
            _ => panic!("not a class"),
        }
    }
    pub fn function(&self, id: NodeId) -> &FunctionData {
        match &self[id].kind {
            Kind::Function(f) => f,
            _ => panic!("not a function"),
        }
    }
    pub fn function_mut(&mut self, id: NodeId) -> &mut FunctionData {
        match &mut self[id].kind {
            Kind::Function(f) => f,
            _ => panic!("not a function"),
        }
    }
    pub fn suite(&self, id: NodeId) -> &SuiteData {
        match &self[id].kind {
            Kind::Suite(s) => s,
            _ => panic!("not a suite"),
        }
    }
    pub fn suite_mut(&mut self, id: NodeId) -> &mut SuiteData {
        match &mut self[id].kind {
            Kind::Suite(s) => s,
            _ => panic!("not a suite"),
        }
    }
    pub fn name_of(&self, identifier: NodeId) -> String {
        self[identifier]
            .identifier_name()
            .unwrap_or_default()
            .to_string()
    }
}
