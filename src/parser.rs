//! Port of Godot 4.7.2's `modules/gdscript/gdscript_parser.cpp`, function by
//! function. Not ported: completion contexts, documentation comments, the
//! binary tokenizer, and what annotations do once applied (beyond the errors
//! the parser itself reports).

use crate::ast::*;
use crate::tokenizer::{Token, TokenType as T, Tokenizer};
use crate::variant::Variant;

#[derive(Debug, Clone)]
pub struct ParserError {
    pub message: String,
    pub start_line: i32,
    pub start_column: i32,
}

#[derive(Debug, Clone)]
pub struct Warning {
    pub code: &'static str,
    pub symbols: Vec<String>,
    pub start_line: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Prec {
    None,
    Assignment,
    Cast,
    Ternary,
    LogicOr,
    LogicAnd,
    LogicNot,
    ContentTest,
    Comparison,
    BitOr,
    BitXor,
    BitAnd,
    BitShift,
    AdditionSubtraction,
    Factor,
    Sign,
    BitNot,
    Power,
    TypeTest,
    Await,
    Call,
    Attribute,
    Subscript,
    Primary,
}

impl Prec {
    fn next(self) -> Prec {
        use Prec::*;
        const ALL: [Prec; 24] = [
            None, Assignment, Cast, Ternary, LogicOr, LogicAnd, LogicNot, ContentTest, Comparison, BitOr, BitXor, BitAnd, BitShift,
            AdditionSubtraction, Factor, Sign, BitNot, Power, TypeTest, Await, Call, Attribute, Subscript, Primary,
        ];
        let i = ALL.iter().position(|p| *p == self).unwrap();
        ALL[(i + 1).min(ALL.len() - 1)]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    Identifier,
    Literal,
    Binary,
    Unary,
    NotIn,
    GetNode,
    Assignment,
    Ternary,
    Cast,
    Await,
    Lambda,
    TypeTest,
    Preload,
    SelfRule,
    Call,
    Yield,
    Array,
    Subscript,
    Dictionary,
    Grouping,
    Attribute,
    BuiltinConstant,
    InvalidToken,
}

/// `get_rule()`: (prefix, infix, precedence).
fn get_rule(t: T) -> (Option<Rule>, Option<Rule>, Prec) {
    use Rule as R;
    match t {
        T::Identifier => (Some(R::Identifier), None, Prec::None),
        T::Literal => (Some(R::Literal), None, Prec::None),
        T::Less | T::LessEqual | T::Greater | T::GreaterEqual | T::EqualEqual | T::BangEqual => (None, Some(R::Binary), Prec::Comparison),
        T::And | T::AmpersandAmpersand => (None, Some(R::Binary), Prec::LogicAnd),
        T::Or | T::PipePipe => (None, Some(R::Binary), Prec::LogicOr),
        T::Not => (Some(R::Unary), Some(R::NotIn), Prec::ContentTest),
        T::Bang | T::Tilde => (Some(R::Unary), None, Prec::None),
        T::Ampersand => (None, Some(R::Binary), Prec::BitAnd),
        T::Pipe => (None, Some(R::Binary), Prec::BitOr),
        T::Caret => (None, Some(R::Binary), Prec::BitXor),
        T::LessLess | T::GreaterGreater => (None, Some(R::Binary), Prec::BitShift),
        T::Plus | T::Minus => (Some(R::Unary), Some(R::Binary), Prec::AdditionSubtraction),
        T::Star | T::Slash => (None, Some(R::Binary), Prec::Factor),
        T::StarStar => (None, Some(R::Binary), Prec::Power),
        T::Percent => (Some(R::GetNode), Some(R::Binary), Prec::Factor),
        T::Equal
        | T::PlusEqual
        | T::MinusEqual
        | T::StarEqual
        | T::StarStarEqual
        | T::SlashEqual
        | T::PercentEqual
        | T::LessLessEqual
        | T::GreaterGreaterEqual
        | T::AmpersandEqual
        | T::PipeEqual
        | T::CaretEqual => (None, Some(R::Assignment), Prec::Assignment),
        T::If => (None, Some(R::Ternary), Prec::Ternary),
        T::As => (None, Some(R::Cast), Prec::Cast),
        T::Await => (Some(R::Await), None, Prec::None),
        T::Func => (Some(R::Lambda), None, Prec::None),
        T::In => (None, Some(R::Binary), Prec::ContentTest),
        T::Is => (None, Some(R::TypeTest), Prec::TypeTest),
        T::Preload => (Some(R::Preload), None, Prec::None),
        T::SelfKw => (Some(R::SelfRule), None, Prec::None),
        T::Super => (Some(R::Call), None, Prec::None),
        T::Yield => (Some(R::Yield), None, Prec::None),
        T::BracketOpen => (Some(R::Array), Some(R::Subscript), Prec::Subscript),
        T::BraceOpen => (Some(R::Dictionary), None, Prec::None),
        T::ParenthesisOpen => (Some(R::Grouping), Some(R::Call), Prec::Call),
        T::Period => (None, Some(R::Attribute), Prec::Attribute),
        T::Dollar => (Some(R::GetNode), None, Prec::None),
        T::ConstPi | T::ConstTau | T::ConstInf | T::ConstNan => (Some(R::BuiltinConstant), None, Prec::None),
        T::QuestionMark => (None, Some(R::InvalidToken), Prec::Cast),
        _ => (None, None, Prec::None),
    }
}

// Annotation target kinds.
pub const AT_SCRIPT: u32 = 1;
pub const AT_CLASS: u32 = 2;
pub const AT_VARIABLE: u32 = 4;
pub const AT_CONSTANT: u32 = 8;
pub const AT_SIGNAL: u32 = 16;
pub const AT_FUNCTION: u32 = 32;
pub const AT_STATEMENT: u32 = 64;
pub const AT_STANDALONE: u32 = 128;
pub const AT_CLASS_LEVEL: u32 = AT_CLASS | AT_VARIABLE | AT_CONSTANT | AT_SIGNAL | AT_FUNCTION;

/// (name, arguments, default arguments, vararg, targets).
const ANNOTATIONS: &[(&str, usize, usize, bool, u32)] = &[
    ("@tool", 0, 0, false, AT_SCRIPT),
    ("@icon", 1, 0, false, AT_SCRIPT),
    ("@static_unload", 0, 0, false, AT_SCRIPT),
    ("@abstract", 0, 0, false, AT_SCRIPT | AT_CLASS | AT_FUNCTION),
    ("@onready", 0, 0, false, AT_VARIABLE),
    ("@export", 0, 0, false, AT_VARIABLE),
    ("@export_enum", 1, 0, true, AT_VARIABLE),
    ("@export_file", 1, 1, true, AT_VARIABLE),
    ("@export_file_path", 1, 1, true, AT_VARIABLE),
    ("@export_dir", 0, 0, false, AT_VARIABLE),
    ("@export_global_file", 1, 1, true, AT_VARIABLE),
    ("@export_global_dir", 0, 0, false, AT_VARIABLE),
    ("@export_multiline", 1, 1, true, AT_VARIABLE),
    ("@export_placeholder", 1, 0, false, AT_VARIABLE),
    ("@export_range", 4, 2, true, AT_VARIABLE),
    ("@export_exp_easing", 1, 1, true, AT_VARIABLE),
    ("@export_color_no_alpha", 0, 0, false, AT_VARIABLE),
    ("@export_node_path", 1, 1, true, AT_VARIABLE),
    ("@export_flags", 1, 0, true, AT_VARIABLE),
    ("@export_flags_2d_render", 0, 0, false, AT_VARIABLE),
    ("@export_flags_2d_physics", 0, 0, false, AT_VARIABLE),
    ("@export_flags_2d_navigation", 0, 0, false, AT_VARIABLE),
    ("@export_flags_3d_render", 0, 0, false, AT_VARIABLE),
    ("@export_flags_3d_physics", 0, 0, false, AT_VARIABLE),
    ("@export_flags_3d_navigation", 0, 0, false, AT_VARIABLE),
    ("@export_flags_avoidance", 0, 0, false, AT_VARIABLE),
    ("@export_storage", 0, 0, false, AT_VARIABLE),
    ("@export_custom", 3, 1, false, AT_VARIABLE),
    ("@export_tool_button", 2, 1, false, AT_VARIABLE),
    ("@export_category", 1, 0, false, AT_STANDALONE),
    ("@export_group", 2, 1, false, AT_STANDALONE),
    ("@export_subgroup", 2, 1, false, AT_STANDALONE),
    ("@warning_ignore", 1, 0, true, AT_CLASS_LEVEL | AT_STATEMENT),
    ("@warning_ignore_start", 1, 0, true, AT_STANDALONE),
    ("@warning_ignore_restore", 1, 0, true, AT_STANDALONE),
    ("@rpc", 4, 4, false, AT_FUNCTION),
];

fn annotation_info(name: &str) -> Option<&'static (&'static str, usize, usize, bool, u32)> {
    ANNOTATIONS.iter().find(|a| a.0 == name)
}

pub fn annotation_applies_to(name: &str, targets: u32) -> bool {
    annotation_info(name).is_some_and(|a| a.4 & targets != 0)
}

pub(crate) fn capitalize(s: &str) -> String {
    // String::capitalize for the member kinds used here ("variable", ...).
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub(crate) fn local_kind_name(kind: LocalKind) -> &'static str {
    match kind {
        LocalKind::Parameter => "parameter",
        LocalKind::Constant => "constant",
        LocalKind::Variable => "variable",
        LocalKind::ForVariable => "for loop iterator",
        LocalKind::PatternBind => "pattern bind",
    }
}

pub fn member_type_name(kind: MemberKind) -> &'static str {
    match kind {
        MemberKind::Class => "class",
        MemberKind::Constant => "constant",
        MemberKind::Function => "function",
        MemberKind::Signal => "signal",
        MemberKind::Variable => "variable",
        MemberKind::Enum => "enum",
        MemberKind::EnumValue => "enum value",
        MemberKind::Group => "group",
    }
}

pub struct Parser {
    pub tree: Tree,
    tokenizer: Tokenizer,
    pub errors: Vec<ParserError>,
    pub warnings: Vec<Warning>,
    pending_warnings: Vec<Warning>,
    pub warning_ignored_lines: std::collections::HashMap<String, std::collections::HashSet<i32>>,
    warning_ignore_start_lines: std::collections::HashMap<String, i32>,
    has_icon: bool,
    previous: Token,
    current: Token,
    panic_mode: bool,
    can_break: bool,
    can_continue: bool,
    in_lambda: bool,
    lambda_ended: bool,
    multiline_stack: Vec<bool>,
    nodes_in_progress: Vec<NodeId>,
    annotation_stack: Vec<NodeId>,
    pub head: Option<NodeId>,
    current_class: Option<NodeId>,
    current_function: Option<NodeId>,
    current_suite: Option<NodeId>,
    current_lambda: Option<NodeId>,
    pub script_path: String,
    is_tool: bool,
}

type Expr = Option<NodeId>;

impl Parser {
    pub fn new(source: &str, script_path: &str) -> Self {
        Parser {
            tree: Tree::default(),
            tokenizer: Tokenizer::new(source),
            errors: Vec::new(),
            warnings: Vec::new(),
            pending_warnings: Vec::new(),
            warning_ignored_lines: Default::default(),
            warning_ignore_start_lines: Default::default(),
            has_icon: false,
            previous: Token::new(T::Empty),
            current: Token::new(T::Empty),
            panic_mode: false,
            can_break: false,
            can_continue: false,
            in_lambda: false,
            lambda_ended: false,
            multiline_stack: Vec::new(),
            nodes_in_progress: Vec::new(),
            annotation_stack: Vec::new(),
            head: None,
            current_class: None,
            current_function: None,
            current_suite: None,
            current_lambda: None,
            script_path: script_path.to_string(),
            is_tool: false,
        }
    }

    // ---- Errors, warnings, extents ----

    pub fn push_error(&mut self, message: impl Into<String>) {
        self.panic_mode = true;
        self.errors.push(ParserError {
            message: message.into(),
            start_line: self.previous.start_line,
            start_column: self.previous.start_column,
        });
    }

    pub fn push_error_at(&mut self, message: impl Into<String>, origin: NodeId) {
        self.panic_mode = true;
        let n = &self.tree[origin];
        self.errors.push(ParserError { message: message.into(), start_line: n.start_line, start_column: n.start_column });
    }

    fn push_error_token(&mut self, message: impl Into<String>, token: &Token) {
        self.panic_mode = true;
        self.errors.push(ParserError { message: message.into(), start_line: token.start_line, start_column: token.start_column });
    }

    pub fn push_warning(&mut self, source: NodeId, code: &'static str, symbols: Vec<String>) {
        let line = self.tree[source].start_line;
        self.pending_warnings.push(Warning { code, symbols, start_line: line });
    }

    /// `apply_pending_warnings()`: drops ignored warnings, sorts the others by line.
    pub fn apply_pending_warnings(&mut self) {
        for w in std::mem::take(&mut self.pending_warnings) {
            let key = w.code.to_string();
            if self.warning_ignored_lines.get(&key).is_some_and(|l| l.contains(&w.start_line)) {
                continue;
            }
            if self.warning_ignore_start_lines.get(&key).is_some_and(|l| *l <= w.start_line) {
                continue;
            }
            let at = self.warnings.iter().position(|x| x.start_line > w.start_line).unwrap_or(self.warnings.len());
            self.warnings.insert(at, w);
        }
    }

    fn string_arguments(&self, annotation: NodeId) -> Vec<String> {
        match &self.tree[annotation].kind {
            Kind::Annotation { arguments, .. } => arguments
                .iter()
                .filter_map(|a| match &self.tree[*a].kind {
                    Kind::Literal { value } => value.as_str().map(|s| s.to_string()),
                    _ => None,
                })
                .collect(),
            _ => vec![],
        }
    }

    pub(crate) fn warning_ignore_region(&mut self, annotation: NodeId) {
        let is_start = self.annotation_name(annotation) == "@warning_ignore_start";
        let line = self.tree[annotation].start_line;
        for name in self.string_arguments(annotation) {
            let code = name.to_uppercase();
            if !crate::warning::is_code(&code) {
                self.push_error_at(format!("Invalid warning name: \"{name}\"."), annotation);
                continue;
            }
            if is_start {
                if let Some(at) = self.warning_ignore_start_lines.get(&code) {
                    let at = *at;
                    self.push_error_at(format!("Warning \"{code}\" is already being ignored by \"@warning_ignore_start\" at line {at}."), annotation);
                    continue;
                }
                self.warning_ignore_start_lines.insert(code, line);
            } else {
                let Some(start) = self.warning_ignore_start_lines.remove(&code) else {
                    self.push_error_at(format!("Warning \"{code}\" is not being ignored by \"@warning_ignore_start\"."), annotation);
                    continue;
                };
                let set = self.warning_ignored_lines.entry(code).or_default();
                for l in start..=start.max(line) {
                    set.insert(l);
                }
            }
        }
    }

    /// `warning_ignore_annotation()`, applied once the target is parsed.
    pub fn warning_ignore(&mut self, annotation: NodeId, target: NodeId) {
        let start_line = self.tree[annotation].start_line;
        let t = &self.tree[target];
        let mut start = start_line;
        let mut end_line = match &t.kind {
            Kind::Variable { a, .. } => a.initializer.map(|i| self.tree[i].end_line).unwrap_or(t.start_line),
            Kind::For { list, .. } => list.map(|i| self.tree[i].end_line).unwrap_or(t.start_line),
            Kind::If { condition, .. } | Kind::While { condition, .. } => condition.map(|i| self.tree[i].end_line).unwrap_or(t.start_line),
            Kind::Match { test, .. } => test.map(|i| self.tree[i].end_line).unwrap_or(t.start_line),
            Kind::Class(_) => {
                let mut e = t.start_line;
                for a in &t.annotations {
                    start = start.min(self.tree[*a].start_line);
                    e = e.max(self.tree[*a].end_line);
                }
                e
            }
            Kind::Function(f) => {
                let mut e = t.start_line;
                for p in &f.parameters {
                    e = e.max(self.tree[*p].end_line);
                    if let Kind::Parameter(a) = &self.tree[*p].kind {
                        if let Some(i) = a.initializer {
                            e = e.max(self.tree[i].end_line);
                        }
                    }
                }
                e
            }
            Kind::MatchBranch { patterns, .. } => {
                let mut e = t.start_line;
                for p in patterns {
                    e = e.max(self.tree[*p].end_line);
                }
                e
            }
            _ => t.end_line,
        };
        end_line = end_line.max(start);
        for name in self.string_arguments(annotation) {
            let code = name.to_uppercase();
            if !crate::warning::is_code(&code) {
                self.push_error_at(format!("Invalid warning name: \"{name}\"."), annotation);
                continue;
            }
            let set = self.warning_ignored_lines.entry(code).or_default();
            for l in start..=end_line {
                set.insert(l);
            }
        }
    }

    pub(crate) fn apply_warning_ignores(&mut self, target: NodeId) {
        for a in self.tree[target].annotations.clone() {
            if self.annotation_name(a) == "@warning_ignore" {
                self.warning_ignore(a, target);
            }
        }
    }

    fn alloc(&mut self, kind: Kind) -> NodeId {
        let id = self.tree.add(kind);
        let p = self.previous.clone();
        self.reset_extents_token(id, &p);
        self.nodes_in_progress.push(id);
        id
    }

    fn alloc_recovery(&mut self, kind: Kind) -> NodeId {
        self.tree.add(kind)
    }

    fn complete_extents(&mut self, id: NodeId) {
        while let Some(last) = self.nodes_in_progress.last() {
            if *last == id {
                break;
            }
            self.nodes_in_progress.pop();
        }
        self.nodes_in_progress.pop();
    }

    fn update_extents(&mut self, id: NodeId) {
        let (l, c) = (self.previous.end_line, self.previous.end_column);
        let n = &mut self.tree[id];
        n.end_line = l;
        n.end_column = c;
    }

    fn reset_extents_token(&mut self, id: NodeId, t: &Token) {
        let n = &mut self.tree[id];
        n.start_line = t.start_line;
        n.end_line = t.end_line;
        n.start_column = t.start_column;
        n.end_column = t.end_column;
    }

    fn reset_extents_node(&mut self, id: NodeId, from: Option<NodeId>) {
        if let Some(from) = from {
            let f = self.tree[from].clone_extents();
            let n = &mut self.tree[id];
            (n.start_line, n.end_line, n.start_column, n.end_column) = f;
        }
    }

    // ---- Token stream ----

    fn advance(&mut self) -> Token {
        self.lambda_ended = false;
        if self.current.ty == T::Eof {
            return self.current.clone();
        }
        self.previous = std::mem::replace(&mut self.current, Token::new(T::Empty));
        self.current = self.tokenizer.scan();
        while self.current.ty == T::Error {
            let c = self.current.clone();
            self.push_error_token(c.literal.as_str().unwrap_or_default().to_string(), &c);
            self.current = self.tokenizer.scan();
        }
        if self.previous.ty != T::Dedent {
            for id in self.nodes_in_progress.clone() {
                self.update_extents(id);
            }
        }
        self.previous.clone()
    }

    fn check(&self, t: T) -> bool {
        if t == T::Identifier {
            return self.current.is_identifier();
        }
        self.current.ty == t
    }

    fn matches(&mut self, t: T) -> bool {
        if !self.check(t) {
            return false;
        }
        self.advance();
        true
    }

    fn consume(&mut self, t: T, message: impl Into<String>) -> bool {
        if self.matches(t) {
            return true;
        }
        self.push_error(message);
        false
    }

    fn is_at_end(&self) -> bool {
        self.check(T::Eof)
    }

    fn synchronize(&mut self) {
        self.panic_mode = false;
        while !self.is_at_end() {
            if self.previous.ty == T::Newline || self.previous.ty == T::Semicolon {
                return;
            }
            match self.current.ty {
                T::Class | T::Func | T::Static | T::Var | T::Const | T::Signal | T::For | T::While | T::Match | T::Return | T::Annotation => {
                    return;
                }
                _ => {}
            }
            self.advance();
        }
    }

    fn push_multiline(&mut self, state: bool) {
        self.multiline_stack.push(state);
        self.tokenizer.set_multiline_mode(state);
        if state {
            while matches!(self.current.ty, T::Newline | T::Indent | T::Dedent) {
                self.current = self.tokenizer.scan();
            }
        }
    }

    fn pop_multiline(&mut self) {
        self.multiline_stack.pop();
        let state = self.multiline_stack.last().copied().unwrap_or(false);
        self.tokenizer.set_multiline_mode(state);
    }

    fn is_statement_end_token(&self) -> bool {
        self.check(T::Newline) || self.check(T::Semicolon) || self.check(T::Eof)
    }

    fn is_statement_end(&self) -> bool {
        self.lambda_ended || self.in_lambda || self.is_statement_end_token()
    }

    fn end_statement(&mut self, context: &str) {
        let mut found = false;
        while self.is_statement_end() && !self.is_at_end() {
            if self.is_statement_end_token() {
                self.advance();
            } else if self.lambda_ended {
                self.lambda_ended = false;
                found = true;
                break;
            } else {
                if !found {
                    self.lambda_ended = true;
                    found = true;
                }
                break;
            }
            found = true;
        }
        if !found && !self.is_at_end() {
            self.push_error(format!("Expected end of statement after {}, found \"{}\" instead.", context, self.current.ty.name()));
        }
    }

    fn previous_identifier(&self) -> String {
        self.previous.identifier()
    }

    // ---- Program and classes ----

    pub fn parse(&mut self) -> bool {
        self.current = self.tokenizer.scan();
        while self.current.ty == T::Error || self.current.ty == T::Newline {
            if self.current.ty == T::Error {
                let c = self.current.clone();
                self.push_error_token(c.literal.as_str().unwrap_or_default().to_string(), &c);
            }
            self.current = self.tokenizer.scan();
        }
        if self.current.ty == T::Eof {
            let nd = self.tree.add(Kind::Pass);
            self.tree[nd].start_line = 1;
            self.push_warning(nd, "EMPTY_FILE", vec![]);
        }
        self.push_multiline(false);
        self.parse_program();
        self.pop_multiline();
        self.errors.is_empty()
    }

    fn head(&self) -> NodeId {
        self.head.unwrap()
    }

    fn class_mut(&mut self) -> &mut ClassData {
        let c = self.current_class.unwrap();
        self.tree.class_mut(c)
    }

    fn annotation_name(&self, id: NodeId) -> String {
        match &self.tree[id].kind {
            Kind::Annotation { name, .. } => name.clone(),
            _ => String::new(),
        }
    }

    fn parse_program(&mut self) {
        let head = self.alloc(Kind::Class(Box::default()));
        self.head = Some(head);
        self.tree[head].start_line = 1;
        self.tree[head].end_line = 1;
        self.tree.class_mut(head).fqcn = self.script_path.clone();
        self.current_class = Some(head);
        let mut can_have_class_or_extends = true;

        while !self.check(T::Eof) {
            if self.matches(T::Annotation) {
                if let Some(annotation) = self.parse_annotation(AT_SCRIPT | AT_CLASS_LEVEL | AT_STANDALONE) {
                    let name = self.annotation_name(annotation);
                    if annotation_applies_to(&name, AT_CLASS) {
                        self.annotation_stack.push(annotation);
                    } else if annotation_applies_to(&name, AT_SCRIPT) {
                        self.push_pending_annotations_to_head();
                        if name == "@tool" || name == "@icon" || name == "@static_unload" {
                            self.apply_annotation(annotation, Some(head));
                        } else {
                            self.tree[head].annotations.push(annotation);
                        }
                    } else if annotation_applies_to(&name, AT_STANDALONE) {
                        if self.previous.ty != T::Newline {
                            self.push_error("Expected newline after a standalone annotation.");
                        }
                        if name == "@export_category" || name == "@export_group" || name == "@export_subgroup" {
                            self.add_member_group(annotation);
                            can_have_class_or_extends = false;
                            break;
                        } else if name == "@warning_ignore_start" || name == "@warning_ignore_restore" {
                            self.warning_ignore_region(annotation);
                        } else {
                            self.push_error("Unexpected standalone annotation.");
                        }
                    } else {
                        self.annotation_stack.push(annotation);
                        can_have_class_or_extends = false;
                        break;
                    }
                }
            } else if self.check(T::Literal) && matches!(self.current.literal, Variant::String(_)) {
                self.advance();
                if !self.matches(T::Newline) {
                    self.push_error("Expected newline after comment string.");
                }
            } else {
                break;
            }
        }

        if self.current.ty == T::ClassName || self.current.ty == T::Extends {
            let c = self.current.clone();
            self.reset_extents_token(head, &c);
        }

        while can_have_class_or_extends {
            match self.current.ty {
                T::ClassName => {
                    self.push_pending_annotations_to_head();
                    self.advance();
                    if self.tree.class(head).identifier.is_some() {
                        self.push_error("\"class_name\" can only be used once.");
                    } else {
                        self.parse_class_name();
                    }
                }
                T::Extends => {
                    self.push_pending_annotations_to_head();
                    self.advance();
                    if self.tree.class(head).extends_used {
                        self.push_error("\"extends\" can only be used once.");
                    } else {
                        self.parse_extends();
                        self.end_statement("superclass");
                    }
                }
                T::Eof => {
                    self.push_pending_annotations_to_head();
                    can_have_class_or_extends = false;
                }
                T::Literal if matches!(self.current.literal, Variant::String(_)) => {
                    self.advance();
                    if !self.matches(T::Newline) {
                        self.push_error("Expected newline after comment string.");
                    }
                }
                _ => can_have_class_or_extends = false,
            }
            if self.panic_mode {
                self.synchronize();
            }
        }

        for annotation in self.tree[head].annotations.clone() {
            if self.annotation_name(annotation) == "@abstract" {
                self.apply_annotation(annotation, Some(head));
            }
        }

        self.apply_warning_ignores(head);
        self.parse_class_body(true);
        self.tree[head].end_line = self.current.end_line;
        self.tree[head].end_column = self.current.end_column;
        self.complete_extents(head);

        if !self.check(T::Eof) {
            self.push_error("Expected end of file.");
        }
        self.clear_unused_annotations();
    }

    fn push_pending_annotations_to_head(&mut self) {
        let head = self.head();
        let pending = std::mem::take(&mut self.annotation_stack);
        self.tree[head].annotations.extend(pending);
    }

    fn add_member_group(&mut self, annotation: NodeId) {
        let c = self.class_mut();
        let name = format!("@group_{}", c.members.len());
        c.add_member(Member { kind: MemberKind::Group, node: annotation, name, enum_value: None });
    }

    fn parse_class(&mut self, _is_static: bool) -> Option<NodeId> {
        let n_class = self.alloc(Kind::Class(Box::default()));
        let previous_class = self.current_class;
        self.current_class = Some(n_class);
        self.tree.class_mut(n_class).outer = previous_class;

        if self.consume(T::Identifier, "Expected identifier for the class name after \"class\".") {
            let id = self.parse_identifier();
            let name = self.tree.name_of(id);
            let outer_fqcn = previous_class.map(|o| self.tree.class(o).fqcn.clone());
            let c = self.tree.class_mut(n_class);
            c.identifier = Some(id);
            c.fqcn = match outer_fqcn {
                Some(f) => format!("{}::{}", if f.is_empty() { self.script_path.clone() } else { f }, name),
                None => name,
            };
        }
        if self.matches(T::Extends) {
            self.parse_extends();
        }
        self.consume(T::Colon, "Expected \":\" after class declaration.");
        let multiline = self.matches(T::Newline);
        if multiline && !self.consume(T::Indent, "Expected indented block after class declaration.") {
            self.current_class = previous_class;
            self.complete_extents(n_class);
            return Some(n_class);
        }
        if self.matches(T::Extends) {
            if self.tree.class(n_class).extends_used {
                self.push_error("Cannot use \"extends\" more than once in the same class.");
            }
            self.parse_extends();
            self.end_statement("superclass");
        }
        self.parse_class_body(multiline);
        self.complete_extents(n_class);
        if multiline {
            self.consume(T::Dedent, "Missing unindent at the end of the class body.");
        }
        self.current_class = previous_class;
        Some(n_class)
    }

    fn parse_class_name(&mut self) {
        if self.consume(T::Identifier, "Expected identifier for the global class name after \"class_name\".") {
            let id = self.parse_identifier();
            let name = self.tree.name_of(id);
            let c = self.class_mut();
            c.identifier = Some(id);
            c.fqcn = name;
        }
        if self.matches(T::Extends) {
            self.parse_extends();
            self.end_statement("superclass");
        } else {
            self.end_statement("class_name statement");
        }
    }

    fn parse_extends(&mut self) {
        self.class_mut().extends_used = true;
        if self.matches(T::Literal) {
            match &self.previous.literal {
                Variant::String(s) => {
                    let s = s.clone();
                    self.class_mut().extends_path = s;
                }
                other => {
                    let n = other.type_name();
                    self.push_error(format!("Only strings or identifiers can be used after \"extends\", found \"{n}\" instead."));
                }
            }
            if !self.matches(T::Period) {
                return;
            }
        }
        if !self.consume(T::Identifier, "Expected superclass name after \"extends\".") {
            return;
        }
        let id = self.parse_identifier();
        self.class_mut().extends.push(id);
        while self.matches(T::Period) {
            if !self.consume(T::Identifier, "Expected superclass name after \".\".") {
                return;
            }
            let id = self.parse_identifier();
            self.class_mut().extends.push(id);
        }
    }

    fn parse_class_member(&mut self, which: T, target: u32, member_kind: &str, is_static: bool) {
        self.advance();
        let mut annotations: Vec<NodeId> = Vec::new();
        while let Some(last) = self.annotation_stack.last().copied() {
            let name = self.annotation_name(last);
            if annotation_applies_to(&name, target) {
                annotations.insert(0, last);
                self.annotation_stack.pop();
            } else {
                self.push_error(format!("Annotation \"{name}\" cannot be applied to a {member_kind}."));
                self.clear_unused_annotations();
            }
        }
        let member = match which {
            T::Var => self.parse_variable(is_static, true),
            T::Const => self.parse_constant(),
            T::Signal => self.parse_signal(),
            T::Func => self.parse_function(is_static),
            T::Class => self.parse_class(is_static),
            _ => self.parse_enum(),
        };
        let Some(member) = member else { return };
        self.tree[member].annotations.extend(annotations);
        self.apply_warning_ignores(member);

        let (kind, identifier) = match &self.tree[member].kind {
            Kind::Variable { a, .. } => (MemberKind::Variable, Some(a.identifier)),
            Kind::Constant(a) => (MemberKind::Constant, Some(a.identifier)),
            Kind::Signal { identifier, .. } => (MemberKind::Signal, Some(*identifier)),
            Kind::Function(f) => (MemberKind::Function, f.identifier),
            Kind::Class(c) => (MemberKind::Class, c.identifier),
            Kind::Enum { identifier, .. } => (MemberKind::Enum, *identifier),
            _ => return,
        };
        if let Some(identifier) = identifier {
            let name = self.tree.name_of(identifier);
            let existing = self.class_mut().get_member(&name).map(|m| m.kind);
            if let Some(existing) = existing {
                self.push_error_at(
                    format!(
                        "{} \"{}\" has the same name as a previously declared {}.",
                        capitalize(member_kind),
                        name,
                        member_type_name(existing)
                    ),
                    identifier,
                );
            } else {
                self.class_mut().add_member(Member { kind, node: member, name, enum_value: None });
            }
        }
    }

    fn parse_class_body(&mut self, is_multiline: bool) {
        let mut class_end = false;
        let mut next_is_static = false;
        while !class_end && !self.is_at_end() {
            let token = self.current.clone();
            match token.ty {
                T::Var => {
                    self.parse_class_member(T::Var, AT_VARIABLE, "variable", next_is_static);
                    if next_is_static {
                        self.class_mut().has_static_data = true;
                    }
                }
                T::Const => self.parse_class_member(T::Const, AT_CONSTANT, "constant", false),
                T::Signal => self.parse_class_member(T::Signal, AT_SIGNAL, "signal", false),
                T::Func => self.parse_class_member(T::Func, AT_FUNCTION, "function", next_is_static),
                T::Class => self.parse_class_member(T::Class, AT_CLASS, "class", false),
                T::Enum => self.parse_class_member(T::Enum, 0, "enum", false),
                T::Static => {
                    self.advance();
                    next_is_static = true;
                    if !self.check(T::Func) && !self.check(T::Var) {
                        self.push_error("Expected \"func\" or \"var\" after \"static\".");
                    }
                }
                T::Annotation => {
                    self.advance();
                    if let Some(annotation) = self.parse_annotation(AT_CLASS_LEVEL | AT_STANDALONE) {
                        let name = self.annotation_name(annotation);
                        if annotation_applies_to(&name, AT_STANDALONE) {
                            if self.previous.ty != T::Newline {
                                self.push_error("Expected newline after a standalone annotation.");
                            }
                            if name == "@export_category" || name == "@export_group" || name == "@export_subgroup" {
                                self.add_member_group(annotation);
                            } else if name == "@warning_ignore_start" || name == "@warning_ignore_restore" {
                                self.warning_ignore_region(annotation);
                            } else {
                                self.push_error("Unexpected standalone annotation.");
                            }
                        } else {
                            self.annotation_stack.push(annotation);
                        }
                    }
                }
                T::Pass => {
                    self.advance();
                    self.end_statement("\"pass\"");
                }
                T::Dedent => class_end = true,
                T::Literal if matches!(self.current.literal, Variant::String(_)) => {
                    self.advance();
                    if !self.matches(T::Newline) {
                        self.push_error("Expected newline after comment string.");
                    }
                }
                _ => {
                    self.advance();
                    let id = self.previous_identifier();
                    let message = match id.as_str() {
                        "export" => "The \"export\" keyword was removed in Godot 4. Use an export annotation (\"@export\", \"@export_range\", etc.) instead.".to_string(),
                        "tool" => "The \"tool\" keyword was removed in Godot 4. Use the \"@tool\" annotation instead.".to_string(),
                        "onready" => "The \"onready\" keyword was removed in Godot 4. Use the \"@onready\" annotation instead.".to_string(),
                        "remote" => "The \"remote\" keyword was removed in Godot 4. Use the \"@rpc\" annotation with \"any_peer\" instead.".to_string(),
                        "remotesync" => "The \"remotesync\" keyword was removed in Godot 4. Use the \"@rpc\" annotation with \"any_peer\" and \"call_local\" instead.".to_string(),
                        "puppet" => "The \"puppet\" keyword was removed in Godot 4. Use the \"@rpc\" annotation with \"authority\" instead.".to_string(),
                        "puppetsync" => "The \"puppetsync\" keyword was removed in Godot 4. Use the \"@rpc\" annotation with \"authority\" and \"call_local\" instead.".to_string(),
                        "master" => "The \"master\" keyword was removed in Godot 4. Use the \"@rpc\" annotation with \"any_peer\" and perform a check inside the function instead.".to_string(),
                        "mastersync" => "The \"mastersync\" keyword was removed in Godot 4. Use the \"@rpc\" annotation with \"any_peer\" and \"call_local\", and perform a check inside the function instead.".to_string(),
                        _ => format!("Unexpected {} in class body.", self.previous.debug_name()),
                    };
                    self.push_error(message);
                }
            }
            if token.ty != T::Static {
                next_is_static = false;
            }
            if self.panic_mode {
                self.synchronize();
            }
            if !is_multiline {
                class_end = true;
            }
        }
    }

    // ---- Members ----

    pub(crate) fn new_assignable(identifier: NodeId) -> Assignable {
        Assignable { identifier, initializer: None, datatype_specifier: None, infer_datatype: false, use_conversion_assign: false, usages: 0 }
    }

    fn variable_mut(&mut self, id: NodeId) -> (&mut Assignable, &mut PropertyStyle) {
        match &mut self.tree[id].kind {
            Kind::Variable { a, property, .. } => (a, property),
            _ => panic!("not a variable"),
        }
    }

    fn parse_variable(&mut self, is_static: bool, allow_property: bool) -> Option<NodeId> {
        let placeholder = NodeId(0);
        let variable = self.alloc(Kind::Variable {
            a: Self::new_assignable(placeholder),
            property: PropertyStyle::None,
            setter: None,
            getter: None,
            setter_parameter: None,
            exported: false,
            onready: false,
            assignments: 0,
            is_static,
        });
        if !self.consume(T::Identifier, "Expected variable name after \"var\".") {
            self.complete_extents(variable);
            return None;
        }
        let identifier = self.parse_identifier();
        self.variable_mut(variable).0.identifier = identifier;

        if self.matches(T::Colon) {
            if self.check(T::Newline) {
                if allow_property {
                    self.advance();
                    return self.parse_property(variable, true);
                } else {
                    self.push_error("Expected type after \":\"");
                    self.complete_extents(variable);
                    return None;
                }
            } else if self.check(T::Equal) {
                self.variable_mut(variable).0.infer_datatype = true;
            } else {
                if allow_property && self.check(T::Identifier) {
                    let id = self.current.identifier();
                    if id == "get" || id == "set" {
                        return self.parse_property(variable, false);
                    }
                }
                let t = self.parse_type(false);
                self.variable_mut(variable).0.datatype_specifier = t;
            }
        }
        if self.matches(T::Equal) {
            let init = self.parse_expression(false);
            if init.is_none() {
                self.push_error("Expected expression for variable initial value after \"=\".");
            }
            self.variable_mut(variable).0.initializer = init;
            if let Kind::Variable { assignments, .. } = &mut self.tree[variable].kind {
                *assignments += 1;
            }
        }
        if allow_property && self.matches(T::Colon) {
            if self.matches(T::Newline) {
                return self.parse_property(variable, true);
            } else {
                return self.parse_property(variable, false);
            }
        }
        self.complete_extents(variable);
        self.end_statement("variable declaration");
        Some(variable)
    }

    fn parse_property(&mut self, variable: NodeId, need_indent: bool) -> Option<NodeId> {
        if need_indent && !self.consume(T::Indent, "Expected indented block for property after \":\".") {
            self.complete_extents(variable);
            return None;
        }
        if !self.consume(T::Identifier, "Expected \"get\" or \"set\" for property declaration.") {
            self.complete_extents(variable);
            return None;
        }
        let mut function = self.parse_identifier();
        if self.check(T::Equal) {
            *self.variable_mut(variable).1 = PropertyStyle::SetGet;
        } else {
            *self.variable_mut(variable).1 = PropertyStyle::Inline;
            if !need_indent {
                self.push_error("Property with inline code must go to an indented block.");
            }
        }
        let mut getter_used = false;
        let mut setter_used = false;
        for i in 0..2 {
            let name = self.tree.name_of(function);
            if name == "set" {
                if setter_used {
                    self.push_error("Properties can only have one setter.");
                } else {
                    self.parse_property_setter(variable);
                    setter_used = true;
                }
            } else if name == "get" {
                if getter_used {
                    self.push_error("Properties can only have one getter.");
                } else {
                    self.parse_property_getter(variable);
                    getter_used = true;
                }
            } else {
                self.push_error("Expected \"get\" or \"set\" for property declaration.");
            }
            if i == 0 && *self.variable_mut(variable).1 == PropertyStyle::SetGet {
                if self.matches(T::Comma) {
                    if self.matches(T::Newline) && !need_indent {
                        self.push_error("Inline setter/getter setting cannot span across multiple lines (use \"\\\\\"\" if needed).");
                    }
                } else {
                    break;
                }
            }
            if !self.matches(T::Identifier) {
                break;
            }
            function = self.parse_identifier();
        }
        self.complete_extents(variable);
        if *self.variable_mut(variable).1 == PropertyStyle::SetGet {
            self.end_statement("property declaration");
        }
        if need_indent {
            self.consume(T::Dedent, "Expected end of indented block for property.");
        }
        Some(variable)
    }

    fn variable_name(&self, variable: NodeId) -> String {
        match &self.tree[variable].kind {
            Kind::Variable { a, .. } => self.tree.name_of(a.identifier),
            _ => String::new(),
        }
    }

    fn variable_is_static(&self, variable: NodeId) -> bool {
        matches!(&self.tree[variable].kind, Kind::Variable { is_static: true, .. })
    }

    fn parse_property_setter(&mut self, variable: NodeId) {
        match *self.variable_mut(variable).1 {
            PropertyStyle::Inline => {
                let function = self.alloc(Kind::Function(Box::default()));
                let identifier = self.alloc(Kind::Identifier {
                    name: format!("@{}_setter", self.variable_name(variable)),
                    source: IdentifierSource::Undefined,
                    source_node: None,
                    suite: None,
                    source_function: None,
                    usages: 0,
                });
                self.complete_extents(identifier);
                let is_static = self.variable_is_static(variable);
                {
                    let f = self.tree.function_mut(function);
                    f.identifier = Some(identifier);
                    f.is_static = is_static;
                }
                self.consume(T::ParenthesisOpen, "Expected \"(\" after \"set\".");
                let parameter = self.alloc(Kind::Parameter(Self::new_assignable(NodeId(0))));
                let mut setter_parameter = None;
                if self.consume(T::Identifier, "Expected parameter name after \"(\".") {
                    let p = self.previous.clone();
                    self.reset_extents_token(parameter, &p);
                    let id = self.parse_identifier();
                    setter_parameter = Some(id);
                    if let Kind::Parameter(a) = &mut self.tree[parameter].kind {
                        a.identifier = id;
                    }
                    let name = self.tree.name_of(id);
                    let f = self.tree.function_mut(function);
                    f.parameters_indices.insert(name, 0);
                    f.parameters.push(parameter);
                }
                self.complete_extents(parameter);
                self.consume(T::ParenthesisClose, "Expected \")\" after parameter name.");
                self.consume(T::Colon, "Expected \":\" after \")\".");

                let previous_function = self.current_function;
                self.current_function = Some(function);
                if let Some(sp) = setter_parameter {
                    let body = self.alloc(Kind::Suite(Box::default()));
                    let name = self.tree.name_of(sp);
                    let line = self.tree[parameter].start_line;
                    self.tree.suite_mut(body).add_local(Local {
                        kind: LocalKind::Parameter,
                        node: parameter,
                        name,
                        source_function: Some(function),
                        start_line: line,
                    });
                    let body = self.parse_suite("setter declaration", Some(body), false);
                    self.tree.function_mut(function).body = Some(body);
                    if let Kind::Variable { setter, setter_parameter: spp, .. } = &mut self.tree[variable].kind {
                        *setter = Some(function);
                        *spp = Some(sp);
                    }
                }
                self.current_function = previous_function;
                self.complete_extents(function);
            }
            PropertyStyle::SetGet => {
                self.consume(T::Equal, "Expected \"=\" after \"set\"");
                if self.consume(T::Identifier, "Expected setter function name after \"=\".") {
                    let id = self.parse_identifier();
                    if let Kind::Variable { setter, .. } = &mut self.tree[variable].kind {
                        *setter = Some(id);
                    }
                }
            }
            PropertyStyle::None => {}
        }
    }

    fn parse_property_getter(&mut self, variable: NodeId) {
        match *self.variable_mut(variable).1 {
            PropertyStyle::Inline => {
                let function = self.alloc(Kind::Function(Box::default()));
                if self.matches(T::ParenthesisOpen) {
                    self.consume(T::ParenthesisClose, "Expected \")\" after \"get(\".");
                    self.consume(T::Colon, "Expected \":\" after \"get()\".");
                } else {
                    self.consume(T::Colon, "Expected \":\" or \"(\" after \"get\".");
                }
                let identifier = self.alloc(Kind::Identifier {
                    name: format!("@{}_getter", self.variable_name(variable)),
                    source: IdentifierSource::Undefined,
                    source_node: None,
                    suite: None,
                    source_function: None,
                    usages: 0,
                });
                self.complete_extents(identifier);
                let is_static = self.variable_is_static(variable);
                {
                    let f = self.tree.function_mut(function);
                    f.identifier = Some(identifier);
                    f.is_static = is_static;
                }
                let previous_function = self.current_function;
                self.current_function = Some(function);
                let body = self.alloc(Kind::Suite(Box::default()));
                let body = self.parse_suite("getter declaration", Some(body), false);
                self.tree.function_mut(function).body = Some(body);
                if let Kind::Variable { getter, .. } = &mut self.tree[variable].kind {
                    *getter = Some(function);
                }
                self.current_function = previous_function;
                self.complete_extents(function);
            }
            PropertyStyle::SetGet => {
                self.consume(T::Equal, "Expected \"=\" after \"get\"");
                if self.consume(T::Identifier, "Expected getter function name after \"=\".") {
                    let id = self.parse_identifier();
                    if let Kind::Variable { getter, .. } = &mut self.tree[variable].kind {
                        *getter = Some(id);
                    }
                }
            }
            PropertyStyle::None => {}
        }
    }

    fn assignable_mut(&mut self, id: NodeId) -> &mut Assignable {
        match &mut self.tree[id].kind {
            Kind::Constant(a) | Kind::Parameter(a) => a,
            Kind::Variable { a, .. } => a,
            _ => panic!("not assignable"),
        }
    }

    fn parse_constant(&mut self) -> Option<NodeId> {
        let constant = self.alloc(Kind::Constant(Self::new_assignable(NodeId(0))));
        if !self.consume(T::Identifier, "Expected constant name after \"const\".") {
            self.complete_extents(constant);
            return None;
        }
        let id = self.parse_identifier();
        self.assignable_mut(constant).identifier = id;
        if self.matches(T::Colon) {
            if self.check(T::Equal) {
                self.assignable_mut(constant).infer_datatype = true;
            } else {
                let t = self.parse_type(false);
                self.assignable_mut(constant).datatype_specifier = t;
            }
        }
        if self.consume(T::Equal, "Expected initializer after constant name.") {
            let init = self.parse_expression(false);
            self.assignable_mut(constant).initializer = init;
            if init.is_none() {
                self.push_error("Expected initializer expression for constant.");
                self.complete_extents(constant);
                return None;
            }
        } else {
            self.complete_extents(constant);
            return None;
        }
        self.complete_extents(constant);
        self.end_statement("constant declaration");
        Some(constant)
    }

    fn parse_parameter(&mut self) -> Option<NodeId> {
        if !self.consume(T::Identifier, "Expected parameter name.") {
            return None;
        }
        let parameter = self.alloc(Kind::Parameter(Self::new_assignable(NodeId(0))));
        let id = self.parse_identifier();
        self.assignable_mut(parameter).identifier = id;
        if self.matches(T::Colon) {
            if self.check(T::Equal) {
                self.assignable_mut(parameter).infer_datatype = true;
            } else {
                let t = self.parse_type(false);
                self.assignable_mut(parameter).datatype_specifier = t;
            }
        }
        if self.matches(T::Equal) {
            let init = self.parse_expression(false);
            self.assignable_mut(parameter).initializer = init;
        }
        self.complete_extents(parameter);
        Some(parameter)
    }

    fn parse_signal(&mut self) -> Option<NodeId> {
        let signal = self.alloc(Kind::Signal { identifier: NodeId(0), parameters: vec![], parameters_indices: Default::default(), usages: 0 });
        if !self.consume(T::Identifier, "Expected signal name after \"signal\".") {
            self.complete_extents(signal);
            return None;
        }
        let id = self.parse_identifier();
        if let Kind::Signal { identifier, .. } = &mut self.tree[signal].kind {
            *identifier = id;
        }
        if self.check(T::ParenthesisOpen) {
            self.push_multiline(true);
            self.advance();
            loop {
                if self.check(T::ParenthesisClose) {
                    break;
                }
                let Some(parameter) = self.parse_parameter() else {
                    self.push_error("Expected signal parameter name.");
                    break;
                };
                let (has_init, pid) = match &self.tree[parameter].kind {
                    Kind::Parameter(a) => (a.initializer.is_some(), a.identifier),
                    _ => unreachable!(),
                };
                if has_init {
                    self.push_error("Signal parameters cannot have a default value.");
                }
                let name = self.tree.name_of(pid);
                let dup = matches!(&self.tree[signal].kind, Kind::Signal { parameters_indices, .. } if parameters_indices.contains_key(&name));
                if dup {
                    self.push_error(format!("Parameter with name \"{name}\" was already declared for this signal."));
                } else if let Kind::Signal { parameters, parameters_indices, .. } = &mut self.tree[signal].kind {
                    parameters_indices.insert(name, parameters.len());
                    parameters.push(parameter);
                }
                if !(self.matches(T::Comma) && !self.is_at_end()) {
                    break;
                }
            }
            self.pop_multiline();
            self.consume(T::ParenthesisClose, "Expected closing \")\" after signal parameters.");
        }
        self.complete_extents(signal);
        self.end_statement("signal declaration");
        Some(signal)
    }

    fn parse_enum(&mut self) -> Option<NodeId> {
        let enum_node = self.alloc(Kind::Enum { identifier: None, values: vec![] });
        let mut named = false;
        if self.matches(T::Identifier) {
            let id = self.parse_identifier();
            if let Kind::Enum { identifier, .. } = &mut self.tree[enum_node].kind {
                *identifier = Some(id);
            }
            named = true;
        }
        self.push_multiline(true);
        self.consume(T::BraceOpen, format!("Expected \"{{\" after {}.", if named { "enum name" } else { "\"enum\"" }));
        let mut elements: std::collections::HashMap<String, i32> = Default::default();
        loop {
            if self.check(T::BraceClose) {
                break;
            }
            if self.consume(T::Identifier, "Expected identifier for enum key.") {
                let identifier = self.parse_identifier();
                let name = self.tree.name_of(identifier);
                let line = self.previous.start_line;
                if let Some(at) = elements.get(&name) {
                    self.push_error_at(format!("Name \"{name}\" was already in this enum (at line {at})."), identifier);
                } else if !named {
                    let existing = self.class_mut().get_member(&name).map(|m| m.kind);
                    if let Some(existing) = existing {
                        self.push_error(format!("Name \"{name}\" is already used as a class {}.", member_type_name(existing)));
                    }
                }
                elements.insert(name.clone(), line);
                let mut custom_value = None;
                if self.matches(T::Equal) {
                    custom_value = self.parse_expression(false);
                    if custom_value.is_none() {
                        self.push_error("Expected expression value after \"=\".");
                    }
                }
                let index = match &self.tree[enum_node].kind {
                    Kind::Enum { values, .. } => values.len() as i32,
                    _ => 0,
                };
                let item = EnumValue { identifier, custom_value, parent_enum: Some(enum_node), index, resolved: false, value: 0, line };
                if let Kind::Enum { values, .. } = &mut self.tree[enum_node].kind {
                    values.push(item.clone());
                }
                if !named {
                    self.class_mut().add_member(Member { kind: MemberKind::EnumValue, node: identifier, name, enum_value: Some(item) });
                }
            }
            if !self.matches(T::Comma) {
                break;
            }
        }
        self.pop_multiline();
        self.consume(T::BraceClose, "Expected closing \"}\" for enum.");
        self.complete_extents(enum_node);
        self.end_statement("enum");
        Some(enum_node)
    }

    fn add_parameter_local(&mut self, body: NodeId, parameter: NodeId) {
        let pid = match &self.tree[parameter].kind {
            Kind::Parameter(a) => a.identifier,
            _ => return,
        };
        let name = self.tree.name_of(pid);
        let line = self.tree[parameter].start_line;
        let source_function = self.current_function;
        self.tree.suite_mut(body).add_local(Local { kind: LocalKind::Parameter, node: parameter, name, source_function, start_line: line });
    }

    fn parse_function_signature(&mut self, function: NodeId, body: NodeId, ty: &str) -> bool {
        if !self.check(T::ParenthesisClose) && !self.is_at_end() {
            let mut default_used = false;
            loop {
                if self.check(T::ParenthesisClose) {
                    break;
                }
                let is_rest = self.matches(T::PeriodPeriodPeriod);
                let Some(parameter) = self.parse_parameter() else { break };
                'body: {
                    if self.tree.function(function).rest_parameter.is_some() {
                        self.push_error("Cannot have parameters after the rest parameter.");
                        break 'body;
                    }
                    let (has_init, pid) = match &self.tree[parameter].kind {
                        Kind::Parameter(a) => (a.initializer.is_some(), a.identifier),
                        _ => unreachable!(),
                    };
                    if has_init {
                        if is_rest {
                            self.push_error("The rest parameter cannot have a default value.");
                            break 'body;
                        }
                        default_used = true;
                    } else if default_used && !is_rest {
                        self.push_error("Cannot have mandatory parameters after optional parameters.");
                        break 'body;
                    }
                    let name = self.tree.name_of(pid);
                    if self.tree.function(function).parameters_indices.contains_key(&name) {
                        self.push_error(format!("Parameter with name \"{name}\" was already declared for this {ty}."));
                    } else if is_rest {
                        self.tree.function_mut(function).rest_parameter = Some(parameter);
                        self.add_parameter_local(body, parameter);
                    } else {
                        let f = self.tree.function_mut(function);
                        f.parameters_indices.insert(name, f.parameters.len());
                        f.parameters.push(parameter);
                        self.add_parameter_local(body, parameter);
                    }
                }
                if !self.matches(T::Comma) {
                    break;
                }
            }
        }
        self.pop_multiline();
        self.consume(T::ParenthesisClose, format!("Expected closing \")\" after {ty} parameters."));
        if self.matches(T::ForwardArrow) {
            let rt = self.parse_type(true);
            self.tree.function_mut(function).return_type = rt;
            if rt.is_none() {
                self.push_error("Expected return type or \"void\" after \"->\".");
            }
        }
        let f = self.tree.function(function);
        if f.source_lambda.is_none() && f.identifier.is_some_and(|i| self.tree.name_of(i) == "_static_init") {
            if !f.is_static {
                self.push_error("Static constructor must be declared static.");
            }
            let f = self.tree.function(function);
            if !f.parameters.is_empty() || f.rest_parameter.is_some() {
                self.push_error("Static constructor cannot have parameters.");
            }
            self.class_mut().has_static_data = true;
        }
        if ty == "lambda" {
            return self.consume(T::Colon, "Expected \":\" after lambda declaration.");
        }
        self.matches(T::Colon)
    }

    fn parse_function(&mut self, is_static: bool) -> Option<NodeId> {
        let function = self.alloc(Kind::Function(Box::default()));
        self.tree.function_mut(function).is_static = is_static;
        if !self.consume(T::Identifier, "Expected function name after \"func\".") {
            self.complete_extents(function);
            return None;
        }
        let previous_function = self.current_function;
        self.current_function = Some(function);
        let id = self.parse_identifier();
        self.tree.function_mut(function).identifier = Some(id);

        let body = self.alloc(Kind::Suite(Box::default()));
        let previous_suite = self.current_suite;
        self.current_suite = Some(body);

        self.push_multiline(true);
        self.consume(T::ParenthesisOpen, "Expected opening \"(\" after function name.");
        let has_body = self.parse_function_signature(function, body, "function");
        self.current_suite = previous_suite;

        if !has_body {
            self.end_statement("bodyless function declaration");
            let c = self.current.clone();
            self.reset_extents_token(body, &c);
            self.complete_extents(body);
            self.tree.function_mut(function).body = Some(body);
        } else {
            let body = self.parse_suite("function declaration", Some(body), false);
            self.tree.function_mut(function).body = Some(body);
        }
        self.current_function = previous_function;
        self.complete_extents(function);
        Some(function)
    }

    fn parse_annotation(&mut self, valid_targets: u32) -> Option<NodeId> {
        let name = self.previous.identifier();
        let annotation = self.alloc(Kind::Annotation { name: name.clone(), arguments: vec![] });
        let mut valid = true;
        if annotation_info(&name).is_none() {
            match name.as_str() {
                "@deprecated" => self.push_error("\"@deprecated\" annotation does not exist. Use \"## @deprecated: Reason here.\" instead."),
                "@experimental" => self.push_error("\"@experimental\" annotation does not exist. Use \"## @experimental: Reason here.\" instead."),
                "@tutorial" => self.push_error("\"@tutorial\" annotation does not exist. Use \"## @tutorial(Title): https://example.com\" instead."),
                _ => self.push_error(format!("Unrecognized annotation: \"{name}\".")),
            }
            valid = false;
        }
        if valid && !annotation_applies_to(&name, valid_targets) {
            if annotation_applies_to(&name, AT_SCRIPT) {
                self.push_error(format!("Annotation \"{name}\" must be at the top of the script, before \"extends\" and \"class_name\"."));
            } else {
                self.push_error(format!("Annotation \"{name}\" is not allowed in this level."));
            }
            valid = false;
        }
        if self.check(T::ParenthesisOpen) {
            self.push_multiline(true);
            self.advance();
            loop {
                if self.check(T::ParenthesisClose) {
                    break;
                }
                match self.parse_expression(false) {
                    None => {
                        self.push_error("Expected expression as the annotation argument.");
                        valid = false;
                    }
                    Some(argument) => {
                        if let Kind::Annotation { arguments, .. } = &mut self.tree[annotation].kind {
                            arguments.push(argument);
                        }
                    }
                }
                if !self.matches(T::Comma) {
                    break;
                }
            }
            self.pop_multiline();
            self.consume(T::ParenthesisClose, "Expected \")\" after annotation arguments.");
        }
        self.complete_extents(annotation);
        self.matches(T::Newline);
        if valid {
            valid = self.validate_annotation_arguments(annotation);
        }
        if valid { Some(annotation) } else { None }
    }

    fn clear_unused_annotations(&mut self) {
        for annotation in std::mem::take(&mut self.annotation_stack) {
            let name = self.annotation_name(annotation);
            self.push_error_at(format!("Annotation \"{name}\" does not precede a valid target, so it will have no effect."), annotation);
        }
    }

    fn validate_annotation_arguments(&mut self, annotation: NodeId) -> bool {
        let (name, arguments) = match &self.tree[annotation].kind {
            Kind::Annotation { name, arguments } => (name.clone(), arguments.clone()),
            _ => return false,
        };
        let Some(&(_, nargs, ndefaults, vararg, _)) = annotation_info(&name) else { return false };
        if !vararg && arguments.len() > nargs {
            self.push_error(format!("Annotation \"{name}\" requires at most {nargs} arguments, but {} were given.", arguments.len()));
            return false;
        }
        if arguments.len() < nargs - ndefaults {
            self.push_error(format!("Annotation \"{name}\" requires at least {} arguments, but {} were given.", nargs - ndefaults, arguments.len()));
            return false;
        }
        if name == "@icon" || name == "@warning_ignore_start" || name == "@warning_ignore_restore" {
            for (i, argument) in arguments.iter().enumerate() {
                let ok = matches!(&self.tree[*argument].kind, Kind::Literal { value: Variant::String(_) });
                if !ok {
                    self.push_error_at(format!("Argument {} of annotation \"{}\" must be a string literal.", i + 1, name), *argument);
                    return false;
                }
            }
        }
        true
    }

    /// What the parser itself checks when it applies an annotation.
    pub fn apply_annotation(&mut self, annotation: NodeId, target: Option<NodeId>) {
        let name = self.annotation_name(annotation);
        match name.as_str() {
            "@tool" => {
                if self.is_tool {
                    self.push_error_at("\"@tool\" annotation can only be used once.", annotation);
                }
                self.is_tool = true;
                let head = self.head();
                self.tree.class_mut(head).is_tool = true;
            }
            "@icon" => {
                if self.has_icon {
                    self.push_error_at("\"@icon\" annotation can only be used once.", annotation);
                } else if self.string_arguments(annotation).first().is_some_and(|p| p.is_empty()) {
                    let arg = match &self.tree[annotation].kind {
                        Kind::Annotation { arguments, .. } => arguments[0],
                        _ => annotation,
                    };
                    self.push_error_at("\"@icon\" annotation argument must contain the path to the icon.", arg);
                } else {
                    self.has_icon = true;
                }
            }
            "@static_unload" => {
                let head = self.head();
                if self.tree.class(head).annotated_static_unload {
                    self.push_error_at("\"@static_unload\" annotation can only be used once per script.", annotation);
                }
                self.tree.class_mut(head).annotated_static_unload = true;
            }
            "@abstract" => {
                if let Some(target) = target {
                    match &mut self.tree[target].kind {
                        Kind::Class(c) => {
                            if c.is_abstract {
                                self.push_error_at("\"@abstract\" annotation can only be used once per class.", annotation);
                            } else {
                                c.is_abstract = true;
                            }
                        }
                        Kind::Function(f) => {
                            if f.is_static {
                                self.push_error_at("\"@abstract\" annotation cannot be applied to static functions.", annotation);
                            } else if f.is_abstract {
                                self.push_error_at("\"@abstract\" annotation can only be used once per function.", annotation);
                            } else {
                                f.is_abstract = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    // ---- Statements ----

    fn suite(&mut self) -> &mut SuiteData {
        let s = self.current_suite.unwrap();
        self.tree.suite_mut(s)
    }

    fn get_local(&self, suite: Option<NodeId>, name: &str) -> Option<Local> {
        let mut s = suite;
        while let Some(id) = s {
            let data = self.tree.suite(id);
            if let Some(i) = data.locals_indices.get(name) {
                return Some(data.locals[*i].clone());
            }
            s = data.parent_block;
        }
        None
    }

    pub fn parse_suite(&mut self, context: &str, suite: Option<NodeId>, for_lambda: bool) -> NodeId {
        let suite = suite.unwrap_or_else(|| self.alloc(Kind::Suite(Box::default())));
        let parent = self.current_suite;
        let parent_in_loop = parent.is_some_and(|p| self.tree.suite(p).is_in_loop);
        {
            let cf = self.current_function;
            let s = self.tree.suite_mut(suite);
            s.parent_block = parent;
            s.parent_function = cf;
            if !for_lambda && parent_in_loop {
                s.is_in_loop = true;
            }
        }
        self.current_suite = Some(suite);

        let multiline = self.matches(T::Newline);
        if multiline && !self.consume(T::Indent, format!("Expected indented block after {context}.")) {
            self.current_suite = parent;
            self.complete_extents(suite);
            return suite;
        }
        let c = self.current.clone();
        self.reset_extents_token(suite, &c);

        let mut error_count = 0;
        loop {
            if self.is_at_end() || (!multiline && self.previous.ty == T::Semicolon && self.check(T::Newline)) {
                break;
            }
            let statement = self.parse_statement();
            match statement {
                None => {
                    error_count += 1;
                    if error_count > 101 {
                        self.push_error_at("Too many statement errors.", suite);
                        break;
                    }
                }
                Some(statement) => {
                    self.suite().statements.push(statement);
                    let declared = match &self.tree[statement].kind {
                        Kind::Variable { a, .. } => Some((LocalKind::Variable, a.identifier)),
                        Kind::Constant(a) => Some((LocalKind::Constant, a.identifier)),
                        _ => None,
                    };
                    if let Some((kind, identifier)) = declared {
                        let name = self.tree.name_of(identifier);
                        if let Some(local) = self.get_local(self.current_suite, &name) {
                            let what = if kind == LocalKind::Constant {
                                if local.kind == LocalKind::Constant { "constant" } else { "variable" }
                            } else {
                                local_kind_name(local.kind)
                            };
                            self.push_error_at(format!("There is already a {what} named \"{name}\" declared in this scope."), identifier);
                        }
                        let line = self.tree[statement].start_line;
                        let source_function = self.current_function;
                        self.suite().add_local(Local { kind, node: statement, name, source_function, start_line: line });
                    }
                }
            }
            let continue_loop = (multiline || self.previous.ty == T::Semicolon) && !self.check(T::Dedent) && !self.lambda_ended && !self.is_at_end();
            if !continue_loop {
                break;
            }
        }
        self.complete_extents(suite);
        if multiline {
            if !self.lambda_ended {
                self.consume(T::Dedent, format!("Missing unindent at the end of {context}."));
            } else {
                self.matches(T::Dedent);
            }
        } else if self.previous.ty == T::Semicolon {
            self.consume(T::Newline, format!("Expected newline after \";\" at the end of {context}."));
        }
        if for_lambda {
            self.lambda_ended = true;
        }
        self.current_suite = self.tree.suite(suite).parent_block;
        suite
    }

    fn function_name(&self, function: Option<NodeId>) -> Option<String> {
        let f = function?;
        let id = self.tree.function(f).identifier?;
        Some(self.tree.name_of(id))
    }

    fn parse_statement(&mut self) -> Option<NodeId> {
        let unreachable = {
            let s = self.suite();
            s.has_return && !s.has_unreachable_code
        };
        let mut annotations = Vec::new();
        if self.current.ty != T::Annotation {
            while let Some(last) = self.annotation_stack.last().copied() {
                let name = self.annotation_name(last);
                if annotation_applies_to(&name, AT_STATEMENT) {
                    annotations.insert(0, last);
                    self.annotation_stack.pop();
                } else {
                    self.push_error(format!("Annotation \"{name}\" cannot be applied to a statement."));
                    self.clear_unused_annotations();
                }
            }
        }
        let result: Option<NodeId> = match self.current.ty {
            T::Pass => {
                self.advance();
                let r = self.alloc(Kind::Pass);
                self.complete_extents(r);
                self.end_statement("\"pass\"");
                Some(r)
            }
            T::Var => {
                self.advance();
                self.parse_variable(false, false)
            }
            T::Const => {
                self.advance();
                self.parse_constant()
            }
            T::If => {
                self.advance();
                Some(self.parse_if("if"))
            }
            T::For => {
                self.advance();
                Some(self.parse_for())
            }
            T::While => {
                self.advance();
                Some(self.parse_while())
            }
            T::Match => {
                self.advance();
                Some(self.parse_match())
            }
            T::Break => {
                self.advance();
                if !self.can_break {
                    self.push_error("Cannot use \"break\" outside of a loop.");
                }
                let r = self.alloc(Kind::Break);
                self.complete_extents(r);
                self.end_statement("\"break\"");
                Some(r)
            }
            T::Continue => {
                self.advance();
                if !self.can_continue {
                    self.push_error("Cannot use \"continue\" outside of a loop.");
                }
                self.suite().has_continue = true;
                let r = self.alloc(Kind::Continue);
                self.complete_extents(r);
                self.end_statement("\"continue\"");
                Some(r)
            }
            T::Return => {
                self.advance();
                let n_return = self.alloc(Kind::Return { value: None, void_return: false });
                let mut value = None;
                if !self.is_statement_end() {
                    let fname = self.function_name(self.current_function);
                    if fname.as_deref() == Some("_init") || fname.as_deref() == Some("_static_init") {
                        self.push_error("Constructor cannot return a value.");
                    }
                    value = self.parse_expression(false);
                } else if self.in_lambda && !self.is_statement_end_token() {
                    value = self.parse_expression(false);
                }
                if let Kind::Return { value: v, .. } = &mut self.tree[n_return].kind {
                    *v = value;
                }
                self.complete_extents(n_return);
                self.suite().has_return = true;
                self.end_statement("return statement");
                Some(n_return)
            }
            T::Breakpoint => {
                self.advance();
                let r = self.alloc(Kind::Breakpoint);
                self.complete_extents(r);
                self.end_statement("\"breakpoint\"");
                Some(r)
            }
            T::Assert => {
                self.advance();
                self.parse_assert()
            }
            T::Annotation => {
                self.advance();
                if let Some(annotation) = self.parse_annotation(AT_STATEMENT | AT_STANDALONE) {
                    let name = self.annotation_name(annotation);
                    if annotation_applies_to(&name, AT_STANDALONE) {
                        if self.previous.ty != T::Newline {
                            self.push_error("Expected newline after a standalone annotation.");
                        }
                        if name == "@warning_ignore_start" || name == "@warning_ignore_restore" {
                            self.warning_ignore_region(annotation);
                        } else {
                            self.push_error("Unexpected standalone annotation.");
                        }
                    } else {
                        self.annotation_stack.push(annotation);
                    }
                }
                None
            }
            _ => {
                let expression = self.parse_expression(true);
                let mut has_ended_lambda = false;
                if expression.is_none() {
                    if self.in_lambda {
                        self.lambda_ended = true;
                        has_ended_lambda = true;
                    } else {
                        self.advance();
                        self.push_error(format!("Expected statement, found \"{}\" instead.", self.previous.ty.name()));
                    }
                } else {
                    self.end_statement("expression");
                }
                self.lambda_ended = self.lambda_ended || has_ended_lambda;
                if let Some(e) = expression {
                    match &self.tree[e].kind {
                        Kind::Assignment { .. } | Kind::Await { .. } | Kind::Call { .. } => {}
                        Kind::Preload { .. } => self.push_warning(e, "RETURN_VALUE_DISCARDED", vec!["preload".into()]),
                        Kind::Lambda { .. } => self.push_error_at("Standalone lambdas cannot be accessed. Consider assigning it to a variable.", e),
                        Kind::Literal { value } => {
                            if !matches!(value, Variant::String(_)) {
                                self.push_warning(e, "STANDALONE_EXPRESSION", vec![]);
                            }
                        }
                        Kind::TernaryOp { .. } => self.push_warning(e, "STANDALONE_TERNARY", vec![]),
                        _ => self.push_warning(e, "STANDALONE_EXPRESSION", vec![]),
                    }
                }
                expression
            }
        };
        if let Some(r) = result {
            self.tree[r].annotations.extend(annotations);
            self.apply_warning_ignores(r);
            if unreachable {
                self.suite().has_unreachable_code = true;
                if self.current_function.is_some() {
                    let name = self.function_name(self.current_function).unwrap_or_else(|| "<anonymous lambda>".into());
                    self.push_warning(r, "UNREACHABLE_CODE", vec![name]);
                }
            }
        }
        if self.panic_mode {
            self.synchronize();
        }
        result
    }

    fn parse_assert(&mut self) -> Option<NodeId> {
        let assert = self.alloc(Kind::Assert { condition: None, message: None });
        self.push_multiline(true);
        self.consume(T::ParenthesisOpen, "Expected \"(\" after \"assert\".");
        let condition = self.parse_expression(false);
        if condition.is_none() {
            self.push_error("Expected expression to assert.");
            self.pop_multiline();
            self.complete_extents(assert);
            return None;
        }
        let mut message = None;
        if self.matches(T::Comma) && !self.check(T::ParenthesisClose) {
            message = self.parse_expression(false);
            if message.is_none() {
                self.push_error("Expected error message for assert after \",\".");
                self.pop_multiline();
                self.complete_extents(assert);
                return None;
            }
            self.matches(T::Comma);
        }
        self.tree[assert].kind = Kind::Assert { condition, message };
        self.pop_multiline();
        self.consume(T::ParenthesisClose, "Expected \")\" after assert expression.");
        self.complete_extents(assert);
        self.end_statement("\"assert\"");
        Some(assert)
    }

    fn parse_for(&mut self) -> NodeId {
        let n_for = self.alloc(Kind::For { variable: None, datatype_specifier: None, list: None, loop_body: None });
        let mut variable = None;
        if self.consume(T::Identifier, "Expected loop variable name after \"for\".") {
            variable = Some(self.parse_identifier());
        }
        let mut datatype_specifier = None;
        if self.matches(T::Colon) {
            datatype_specifier = self.parse_type(false);
            if datatype_specifier.is_none() {
                self.push_error("Expected type specifier after \":\".");
            }
        }
        if datatype_specifier.is_none() {
            self.consume(T::In, "Expected \"in\" or \":\" after \"for\" variable name.");
        } else {
            self.consume(T::In, "Expected \"in\" after \"for\" variable type specifier.");
        }
        let list = self.parse_expression(false);
        if list.is_none() {
            self.push_error("Expected iterable after \"in\".");
        }
        self.consume(T::Colon, "Expected \":\" after \"for\" condition.");
        let (could_break, could_continue) = (self.can_break, self.can_continue);
        self.can_break = true;
        self.can_continue = true;
        let suite = self.alloc(Kind::Suite(Box::default()));
        if let Some(v) = variable {
            let name = self.tree.name_of(v);
            if let Some(local) = self.get_local(self.current_suite, &name) {
                self.push_error_at(format!("There is already a {} named \"{}\" declared in this scope.", local_kind_name(local.kind), name), v);
            }
            let line = self.tree[v].start_line;
            let source_function = self.current_function;
            self.tree.suite_mut(suite).add_local(Local { kind: LocalKind::ForVariable, node: v, name, source_function, start_line: line });
        }
        self.tree.suite_mut(suite).is_in_loop = true;
        let loop_body = self.parse_suite("\"for\" block", Some(suite), false);
        self.tree[n_for].kind = Kind::For { variable, datatype_specifier, list, loop_body: Some(loop_body) };
        self.complete_extents(n_for);
        self.can_break = could_break;
        self.can_continue = could_continue;
        n_for
    }

    fn parse_if(&mut self, token: &str) -> NodeId {
        let n_if = self.alloc(Kind::If { condition: None, true_block: None, false_block: None });
        let condition = self.parse_expression(false);
        if condition.is_none() {
            self.push_error(format!("Expected conditional expression after \"{token}\"."));
        }
        self.consume(T::Colon, format!("Expected \":\" after \"{token}\" condition."));
        let true_block = self.parse_suite(&format!("\"{token}\" block"), None, false);
        self.tree.suite_mut(true_block).parent_if = Some(n_if);
        if self.tree.suite(true_block).has_continue {
            self.suite().has_continue = true;
        }
        let mut false_block = None;
        if self.matches(T::Elif) {
            let else_block = self.alloc(Kind::Suite(Box::default()));
            {
                let (cf, cs) = (self.current_function, self.current_suite);
                let s = self.tree.suite_mut(else_block);
                s.parent_function = cf;
                s.parent_block = cs;
            }
            let previous_suite = self.current_suite;
            self.current_suite = Some(else_block);
            let elif = self.parse_if("elif");
            self.tree.suite_mut(else_block).statements.push(elif);
            self.complete_extents(else_block);
            false_block = Some(else_block);
            self.current_suite = previous_suite;
        } else if self.matches(T::Else) {
            self.consume(T::Colon, "Expected \":\" after \"else\".");
            false_block = Some(self.parse_suite("\"else\" block", None, false));
        }
        self.tree[n_if].kind = Kind::If { condition, true_block: Some(true_block), false_block };
        self.complete_extents(n_if);
        if let Some(fb) = false_block {
            if self.tree.suite(fb).has_return && self.tree.suite(true_block).has_return {
                self.suite().has_return = true;
            }
            if self.tree.suite(fb).has_continue {
                self.suite().has_continue = true;
            }
        }
        n_if
    }

    fn parse_match(&mut self) -> NodeId {
        let match_node = self.alloc(Kind::Match { test: None, branches: vec![] });
        let test = self.parse_expression(false);
        if test.is_none() {
            self.push_error("Expected expression to test after \"match\".");
        }
        self.tree[match_node].kind = Kind::Match { test, branches: vec![] };
        self.consume(T::Colon, "Expected \":\" after \"match\" expression.");
        self.consume(T::Newline, "Expected a newline after \"match\" statement.");
        if !self.consume(T::Indent, "Expected an indented block after \"match\" statement.") {
            self.complete_extents(match_node);
            return match_node;
        }
        let mut all_have_return = true;
        let mut have_wildcard = false;
        let mut branch_annotations: Vec<NodeId> = Vec::new();
        while !self.check(T::Dedent) && !self.is_at_end() {
            if self.matches(T::Pass) {
                self.consume(T::Newline, "Expected newline after \"pass\".");
                continue;
            }
            if self.matches(T::Annotation) {
                let Some(annotation) = self.parse_annotation(AT_STATEMENT) else { continue };
                let name = self.annotation_name(annotation);
                if name != "@warning_ignore" {
                    self.push_error_at(format!("Annotation \"{name}\" is not allowed in this level."), annotation);
                    continue;
                }
                branch_annotations.push(annotation);
                continue;
            }
            let Some(branch) = self.parse_match_branch() else {
                self.advance();
                continue;
            };
            self.tree[branch].annotations.append(&mut branch_annotations);
            self.apply_warning_ignores(branch);
            let (patterns, has_wc, block) = match &self.tree[branch].kind {
                Kind::MatchBranch { patterns, has_wildcard, block, .. } => (patterns.clone(), *has_wildcard, *block),
                _ => unreachable!(),
            };
            if have_wildcard && !patterns.is_empty() {
                self.push_warning(patterns[0], "UNREACHABLE_PATTERN", vec![]);
            }
            have_wildcard = have_wildcard || has_wc;
            all_have_return = all_have_return && block.is_some_and(|b| self.tree.suite(b).has_return);
            if let Kind::Match { branches, .. } = &mut self.tree[match_node].kind {
                branches.push(branch);
            }
        }
        self.complete_extents(match_node);
        self.consume(T::Dedent, "Expected an indented block after \"match\" statement.");
        if all_have_return && have_wildcard {
            self.suite().has_return = true;
        }
        for annotation in branch_annotations {
            let name = self.annotation_name(annotation);
            self.push_error_at(format!("Annotation \"{name}\" does not precede a valid target, so it will have no effect."), annotation);
        }
        match_node
    }

    fn pattern_binds(&self, pattern: NodeId) -> Vec<(String, NodeId)> {
        match &self.tree[pattern].kind {
            Kind::Pattern { binds, .. } => binds.clone(),
            _ => vec![],
        }
    }

    fn parse_match_branch(&mut self) -> Option<NodeId> {
        let branch = self.alloc(Kind::MatchBranch { patterns: vec![], block: None, has_wildcard: false, guard_body: None });
        let c = self.current.clone();
        self.reset_extents_token(branch, &c);
        let mut has_bind = false;
        let mut patterns: Vec<NodeId> = vec![];
        let mut has_wildcard = false;
        loop {
            if let Some(pattern) = self.parse_match_pattern(None) {
                if !self.pattern_binds(pattern).is_empty() {
                    has_bind = true;
                }
                if !patterns.is_empty() && has_bind {
                    self.push_error("Cannot use a variable bind with multiple patterns.");
                }
                match &self.tree[pattern].kind {
                    Kind::Pattern { kind: PatternKind::Rest, .. } => {
                        self.push_error("Rest pattern can only be used inside array and dictionary patterns.");
                    }
                    Kind::Pattern { kind: PatternKind::Bind | PatternKind::Wildcard, .. } => has_wildcard = true,
                    _ => {}
                }
                patterns.push(pattern);
            }
            if !self.matches(T::Comma) {
                break;
            }
        }
        if patterns.is_empty() {
            self.push_error("No pattern found for \"match\" branch.");
        }
        let mut has_guard = false;
        let mut guard_body = None;
        if self.matches(T::When) {
            let gb = self.alloc(Kind::Suite(Box::default()));
            if let Some(p) = patterns.first() {
                for (name, id) in self.pattern_binds(*p) {
                    let line = self.tree[id].start_line;
                    let sf = self.current_function;
                    self.tree.suite_mut(gb).add_local(Local { kind: LocalKind::PatternBind, node: id, name, source_function: sf, start_line: line });
                }
            }
            let parent_block = self.current_suite;
            self.tree.suite_mut(gb).parent_block = parent_block;
            self.current_suite = Some(gb);
            match self.parse_expression(false) {
                None => self.push_error("Expected expression for pattern guard after \"when\"."),
                Some(guard) => self.tree.suite_mut(gb).statements.push(guard),
            }
            self.current_suite = parent_block;
            self.complete_extents(gb);
            has_guard = true;
            has_wildcard = false;
            guard_body = Some(gb);
        }
        let message = format!(
            "Expected \":\"{} after \"match\" {}.",
            if has_guard { "" } else { " or \"when\"" },
            if has_guard { "pattern guard" } else { "patterns" }
        );
        if !self.consume(T::Colon, message) {
            let block = self.alloc_recovery(Kind::Suite(Box::default()));
            self.tree[branch].kind = Kind::MatchBranch { patterns, block: Some(block), has_wildcard, guard_body };
            self.complete_extents(branch);
            while self.current.ty != T::Newline && !self.is_at_end() {
                self.advance();
            }
            if !self.is_at_end() {
                self.advance();
            }
            return Some(branch);
        }
        let suite = self.alloc(Kind::Suite(Box::default()));
        if let Some(p) = patterns.first() {
            for (name, id) in self.pattern_binds(*p) {
                let line = self.tree[id].start_line;
                let sf = self.current_function;
                self.tree.suite_mut(suite).add_local(Local { kind: LocalKind::PatternBind, node: id, name, source_function: sf, start_line: line });
            }
        }
        let block = self.parse_suite("match pattern block", Some(suite), false);
        self.tree[branch].kind = Kind::MatchBranch { patterns, block: Some(block), has_wildcard, guard_body };
        self.complete_extents(branch);
        Some(branch)
    }

    fn new_pattern() -> Kind {
        Kind::Pattern { kind: PatternKind::Literal, node: None, array: vec![], dictionary: vec![], binds: vec![] }
    }

    fn parse_match_pattern(&mut self, root: Option<NodeId>) -> Option<NodeId> {
        let pattern = self.alloc(Self::new_pattern());
        let c = self.current.clone();
        self.reset_extents_token(pattern, &c);
        match self.current.ty {
            T::Var => {
                self.advance();
                if !self.consume(T::Identifier, "Expected bind name after \"var\".") {
                    self.complete_extents(pattern);
                    return None;
                }
                let bind = self.parse_identifier();
                let name = self.tree.name_of(bind);
                if let Kind::Pattern { kind, node, .. } = &mut self.tree[pattern].kind {
                    *kind = PatternKind::Bind;
                    *node = Some(bind);
                }
                let root_pattern = root.unwrap_or(pattern);
                if root.is_some() && self.pattern_binds(root_pattern).iter().any(|(n, _)| *n == name) {
                    self.push_error(format!("Bind variable name \"{name}\" was already used in this pattern."));
                    self.complete_extents(pattern);
                    return None;
                }
                if let Some(local) = self.get_local(self.current_suite, &name) {
                    self.push_error(format!("There's already a {} named \"{}\" in this scope.", local_kind_name(local.kind), name));
                    self.complete_extents(pattern);
                    return None;
                }
                if let Kind::Pattern { binds, .. } = &mut self.tree[root_pattern].kind {
                    binds.push((name, bind));
                }
            }
            T::Underscore => {
                self.advance();
                self.set_pattern_kind(pattern, PatternKind::Wildcard);
            }
            T::PeriodPeriod => {
                self.advance();
                self.set_pattern_kind(pattern, PatternKind::Rest);
            }
            T::BracketOpen => {
                self.push_multiline(true);
                self.advance();
                self.set_pattern_kind(pattern, PatternKind::Array);
                let mut rest_used = false;
                loop {
                    if self.is_at_end() || self.check(T::BracketClose) {
                        break;
                    }
                    if let Some(sub) = self.parse_match_pattern(Some(root.unwrap_or(pattern))) {
                        if rest_used {
                            self.push_error("The \"..\" pattern must be the last element in the pattern array.");
                        } else if matches!(self.tree[sub].kind, Kind::Pattern { kind: PatternKind::Rest, .. }) {
                            rest_used = true;
                        }
                        if let Kind::Pattern { array, .. } = &mut self.tree[pattern].kind {
                            array.push(sub);
                        }
                    }
                    if !self.matches(T::Comma) {
                        break;
                    }
                }
                self.consume(T::BracketClose, "Expected \"]\" to close the array pattern.");
                self.pop_multiline();
            }
            T::BraceOpen => {
                self.push_multiline(true);
                self.advance();
                self.set_pattern_kind(pattern, PatternKind::Dictionary);
                let mut rest_used = false;
                loop {
                    if self.check(T::BraceClose) || self.is_at_end() {
                        break;
                    }
                    if self.matches(T::PeriodPeriod) {
                        if rest_used {
                            self.push_error("The \"..\" pattern must be the last element in the pattern dictionary.");
                        } else {
                            let sub = self.alloc(Self::new_pattern());
                            self.complete_extents(sub);
                            self.set_pattern_kind(sub, PatternKind::Rest);
                            if let Kind::Pattern { dictionary, .. } = &mut self.tree[pattern].kind {
                                dictionary.push((None, Some(sub)));
                            }
                            rest_used = true;
                        }
                    } else {
                        let key = self.parse_expression(false);
                        if key.is_none() {
                            self.push_error("Expected expression as key for dictionary pattern.");
                        }
                        if self.matches(T::Colon) {
                            if let Some(sub) = self.parse_match_pattern(Some(root.unwrap_or(pattern))) {
                                if rest_used {
                                    self.push_error("The \"..\" pattern must be the last element in the pattern dictionary.");
                                } else if matches!(self.tree[sub].kind, Kind::Pattern { kind: PatternKind::Rest, .. }) {
                                    self.push_error("The \"..\" pattern cannot be used as a value.");
                                } else if let Kind::Pattern { dictionary, .. } = &mut self.tree[pattern].kind {
                                    dictionary.push((key, Some(sub)));
                                }
                            }
                        } else if let Kind::Pattern { dictionary, .. } = &mut self.tree[pattern].kind {
                            dictionary.push((key, None));
                        }
                    }
                    if !self.matches(T::Comma) {
                        break;
                    }
                }
                self.consume(T::BraceClose, "Expected \"}\" to close the dictionary pattern.");
                self.pop_multiline();
            }
            _ => {
                let Some(expression) = self.parse_expression(false) else {
                    self.push_error("Expected expression for match pattern.");
                    self.complete_extents(pattern);
                    return None;
                };
                let kind = if matches!(self.tree[expression].kind, Kind::Literal { .. }) { PatternKind::Literal } else { PatternKind::Expression };
                if let Kind::Pattern { kind: k, node, .. } = &mut self.tree[pattern].kind {
                    *k = kind;
                    *node = Some(expression);
                }
            }
        }
        self.complete_extents(pattern);
        Some(pattern)
    }

    fn set_pattern_kind(&mut self, pattern: NodeId, k: PatternKind) {
        if let Kind::Pattern { kind, .. } = &mut self.tree[pattern].kind {
            *kind = k;
        }
    }

    fn parse_while(&mut self) -> NodeId {
        let n_while = self.alloc(Kind::While { condition: None, loop_body: None });
        let condition = self.parse_expression(false);
        if condition.is_none() {
            self.push_error("Expected conditional expression after \"while\".");
        }
        self.consume(T::Colon, "Expected \":\" after \"while\" condition.");
        let (could_break, could_continue) = (self.can_break, self.can_continue);
        self.can_break = true;
        self.can_continue = true;
        let suite = self.alloc(Kind::Suite(Box::default()));
        self.tree.suite_mut(suite).is_in_loop = true;
        let loop_body = self.parse_suite("\"while\" block", Some(suite), false);
        self.tree[n_while].kind = Kind::While { condition, loop_body: Some(loop_body) };
        self.complete_extents(n_while);
        self.can_break = could_break;
        self.can_continue = could_continue;
        n_while
    }

    // ---- Expressions ----

    fn parse_precedence(&mut self, precedence: Prec, can_assign: bool, stop_on_assign: bool) -> Expr {
        if matches!(self.current.ty, T::ParenthesisOpen | T::BraceOpen | T::BracketOpen) {
            self.push_multiline(true);
        }
        let token_type = if self.current.is_identifier() { T::Identifier } else { self.current.ty };
        let (prefix, _, _) = get_rule(token_type);
        let prefix = prefix?;
        self.advance();
        let mut previous_operand = self.run_rule(prefix, None, can_assign);

        while precedence <= get_rule(self.current.ty).2 {
            if previous_operand.is_none() || (stop_on_assign && self.current.ty == T::Equal) || self.lambda_ended {
                return previous_operand;
            }
            if matches!(self.current.ty, T::ParenthesisOpen | T::BracketOpen) {
                self.push_multiline(true);
            }
            let token = self.advance();
            let infix = get_rule(token.ty).1.unwrap();
            previous_operand = self.run_rule(infix, previous_operand, can_assign);
        }
        previous_operand
    }

    fn run_rule(&mut self, rule: Rule, prev: Expr, can_assign: bool) -> Expr {
        match rule {
            Rule::Identifier => Some(self.parse_identifier_node()),
            Rule::Literal => self.parse_literal(prev),
            Rule::Binary => self.parse_binary_operator(prev),
            Rule::Unary => self.parse_unary_operator(),
            Rule::NotIn => self.parse_binary_not_in_operator(prev, can_assign),
            Rule::GetNode => self.parse_get_node(),
            Rule::Assignment => self.parse_assignment(prev, can_assign),
            Rule::Ternary => self.parse_ternary_operator(prev),
            Rule::Cast => self.parse_cast(prev),
            Rule::Await => self.parse_await(),
            Rule::Lambda => self.parse_lambda(),
            Rule::TypeTest => self.parse_type_test(prev),
            Rule::Preload => self.parse_preload(),
            Rule::SelfRule => self.parse_self(),
            Rule::Call => self.parse_call(prev),
            Rule::Yield => {
                self.push_error("\"yield\" was removed in Godot 4. Use \"await\" instead.");
                None
            }
            Rule::Array => self.parse_array(),
            Rule::Subscript => self.parse_subscript(prev),
            Rule::Dictionary => self.parse_dictionary(),
            Rule::Grouping => self.parse_grouping(),
            Rule::Attribute => self.parse_attribute(prev),
            Rule::BuiltinConstant => self.parse_builtin_constant(),
            Rule::InvalidToken => {
                self.push_error("Unexpected \"?\" in source. If you want a ternary operator, use \"truthy_value if true_condition else falsy_value\".");
                prev
            }
        }
    }

    pub fn parse_expression(&mut self, can_assign: bool) -> Expr {
        self.parse_precedence(Prec::Assignment, can_assign, false)
    }

    /// `parse_identifier()` without arguments.
    fn parse_identifier(&mut self) -> NodeId {
        self.parse_identifier_node()
    }

    fn parse_identifier_node(&mut self) -> NodeId {
        let name = self.previous.identifier();
        let identifier = self.alloc(Kind::Identifier {
            name: name.clone(),
            source: IdentifierSource::Undefined,
            source_node: None,
            suite: self.current_suite,
            source_function: None,
            usages: 0,
        });
        self.complete_extents(identifier);
        if let Some(local) = self.get_local(self.current_suite, &name) {
            let source = match local.kind {
                LocalKind::Constant => IdentifierSource::LocalConstant,
                LocalKind::Variable => IdentifierSource::LocalVariable,
                LocalKind::Parameter => IdentifierSource::FunctionParameter,
                LocalKind::ForVariable => IdentifierSource::LocalIterator,
                LocalKind::PatternBind => IdentifierSource::LocalBind,
            };
            if let Kind::Identifier { source: s, source_node, source_function, .. } = &mut self.tree[identifier].kind {
                *s = source;
                *source_node = Some(local.node);
                *source_function = local.source_function;
            }
            self.add_usage(local.node, 1);
        }
        identifier
    }

    fn add_usage(&mut self, node: NodeId, delta: i32) {
        match &mut self.tree[node].kind {
            Kind::Variable { a, .. } => a.usages += delta,
            Kind::Constant(a) | Kind::Parameter(a) => a.usages += delta,
            Kind::Identifier { usages, .. } => *usages += delta,
            _ => {}
        }
    }

    fn parse_literal(&mut self, prev: Expr) -> Expr {
        if self.previous.ty != T::Literal {
            self.push_error("Parser bug: parsing literal node without literal token.");
            return None;
        }
        let literal = self.alloc(Kind::Literal { value: self.previous.literal.clone() });
        self.reset_extents_node(literal, prev);
        self.update_extents(literal);
        self.complete_extents(literal);
        Some(literal)
    }

    fn parse_self(&mut self) -> Expr {
        if self.current_function.is_some_and(|f| self.tree.function(f).is_static) {
            self.push_error("Cannot use \"self\" inside a static function.");
        }
        let s = self.alloc(Kind::SelfNode { current_class: self.current_class });
        self.complete_extents(s);
        Some(s)
    }

    fn parse_builtin_constant(&mut self) -> Expr {
        let value = match self.previous.ty {
            T::ConstPi => std::f64::consts::PI,
            T::ConstTau => std::f64::consts::TAU,
            T::ConstInf => f64::INFINITY,
            _ => f64::NAN,
        };
        let c = self.alloc(Kind::Literal { value: Variant::Float(value) });
        self.complete_extents(c);
        Some(c)
    }

    fn parse_unary_operator(&mut self) -> Expr {
        let op_type = self.previous.ty;
        let operation = self.alloc(Kind::UnaryOp { operation: UnaryOp::Positive, operand: None });
        let (op, prec, sym) = match op_type {
            T::Minus => (UnaryOp::Negative, Prec::Sign, "-"),
            T::Plus => (UnaryOp::Positive, Prec::Sign, "+"),
            T::Tilde => (UnaryOp::Complement, Prec::BitNot, "~"),
            T::Not => (UnaryOp::LogicNot, Prec::LogicNot, "not"),
            _ => (UnaryOp::LogicNot, Prec::LogicNot, "!"),
        };
        let operand = self.parse_precedence(prec, false, false);
        if operand.is_none() {
            self.push_error(format!("Expected expression after \"{sym}\" operator."));
        }
        self.tree[operation].kind = Kind::UnaryOp { operation: op, operand };
        self.complete_extents(operation);
        Some(operation)
    }

    fn parse_binary_not_in_operator(&mut self, prev: Expr, can_assign: bool) -> Expr {
        let operation = self.alloc(Kind::UnaryOp { operation: UnaryOp::LogicNot, operand: None });
        self.reset_extents_node(operation, prev);
        self.update_extents(operation);
        self.consume(T::In, "Expected \"in\" after \"not\" in content-test operator.");
        let in_operation = self.parse_binary_operator(prev);
        let _ = can_assign;
        self.tree[operation].kind = Kind::UnaryOp { operation: UnaryOp::LogicNot, operand: in_operation };
        self.complete_extents(operation);
        Some(operation)
    }

    fn parse_binary_operator(&mut self, prev: Expr) -> Expr {
        let op = self.previous.clone();
        let operation = self.alloc(Kind::BinaryOp { operation: BinaryOp::Addition, left: prev, right: None });
        self.reset_extents_node(operation, prev);
        self.update_extents(operation);
        let precedence = get_rule(op.ty).2.next();
        let right = self.parse_precedence(precedence, false, false);
        self.complete_extents(operation);
        if right.is_none() {
            self.push_error(format!("Expected expression after \"{}\" operator.", op.ty.name()));
        }
        let kind = match op.ty {
            T::Plus => BinaryOp::Addition,
            T::Minus => BinaryOp::Subtraction,
            T::Star => BinaryOp::Multiplication,
            T::Slash => BinaryOp::Division,
            T::Percent => BinaryOp::Modulo,
            T::StarStar => BinaryOp::Power,
            T::LessLess => BinaryOp::BitLeftShift,
            T::GreaterGreater => BinaryOp::BitRightShift,
            T::Ampersand => BinaryOp::BitAnd,
            T::Pipe => BinaryOp::BitOr,
            T::Caret => BinaryOp::BitXor,
            T::And | T::AmpersandAmpersand => BinaryOp::LogicAnd,
            T::Or | T::PipePipe => BinaryOp::LogicOr,
            T::In => BinaryOp::ContentTest,
            T::EqualEqual => BinaryOp::CompEqual,
            T::BangEqual => BinaryOp::CompNotEqual,
            T::Less => BinaryOp::CompLess,
            T::LessEqual => BinaryOp::CompLessEqual,
            T::Greater => BinaryOp::CompGreater,
            T::GreaterEqual => BinaryOp::CompGreaterEqual,
            _ => return None,
        };
        self.tree[operation].kind = Kind::BinaryOp { operation: kind, left: prev, right };
        Some(operation)
    }

    fn parse_ternary_operator(&mut self, prev: Expr) -> Expr {
        let operation = self.alloc(Kind::TernaryOp { condition: None, true_expr: prev, false_expr: None });
        self.reset_extents_node(operation, prev);
        self.update_extents(operation);
        let condition = self.parse_precedence(Prec::Ternary, false, false);
        if condition.is_none() {
            self.push_error("Expected expression as ternary condition after \"if\".");
        }
        self.consume(T::Else, "Expected \"else\" after ternary operator condition.");
        let false_expr = self.parse_precedence(Prec::Ternary, false, false);
        if false_expr.is_none() {
            self.push_error("Expected expression after \"else\".");
        }
        self.tree[operation].kind = Kind::TernaryOp { condition, true_expr: prev, false_expr };
        self.complete_extents(operation);
        Some(operation)
    }

    fn parse_assignment(&mut self, prev: Expr, can_assign: bool) -> Expr {
        if !can_assign {
            self.push_error("Assignment is not allowed inside an expression.");
            return self.parse_expression(false);
        }
        let Some(prev_id) = prev else { return self.parse_expression(false) };
        match &self.tree[prev_id].kind {
            Kind::Identifier { source, source_node, .. } => {
                if *source != IdentifierSource::Undefined {
                    if let Some(n) = *source_node {
                        self.add_usage(n, -1);
                    }
                }
            }
            Kind::Subscript { .. } => {}
            _ => {
                self.push_error("Only identifier, attribute access, and subscription access can be used as assignment target.");
                return self.parse_expression(false);
            }
        }
        let operation = match self.previous.ty {
            T::PlusEqual => AssignOp::Addition,
            T::MinusEqual => AssignOp::Subtraction,
            T::StarEqual => AssignOp::Multiplication,
            T::StarStarEqual => AssignOp::Power,
            T::SlashEqual => AssignOp::Division,
            T::PercentEqual => AssignOp::Modulo,
            T::LessLessEqual => AssignOp::BitShiftLeft,
            T::GreaterGreaterEqual => AssignOp::BitShiftRight,
            T::AmpersandEqual => AssignOp::BitAnd,
            T::PipeEqual => AssignOp::BitOr,
            T::CaretEqual => AssignOp::BitXor,
            _ => AssignOp::None,
        };
        let assignment = self.alloc(Kind::Assignment { operation, assignee: prev, assigned_value: None, use_conversion_assign: false });
        self.reset_extents_node(assignment, prev);
        self.update_extents(assignment);
        let value = self.parse_expression(false);
        if value.is_none() {
            self.push_error("Expected an expression after \"=\".");
        }
        if let Kind::Assignment { assigned_value, .. } = &mut self.tree[assignment].kind {
            *assigned_value = value;
        }
        self.complete_extents(assignment);
        Some(assignment)
    }

    fn parse_await(&mut self) -> Expr {
        let await_node = self.alloc(Kind::Await { to_await: None });
        let element = self.parse_precedence(Prec::Await, false, false);
        if element.is_none() {
            self.push_error("Expected signal or coroutine after \"await\".");
        }
        self.tree[await_node].kind = Kind::Await { to_await: element };
        self.complete_extents(await_node);
        if let Some(f) = self.current_function {
            self.tree.function_mut(f).is_coroutine = true;
        }
        Some(await_node)
    }

    fn parse_array(&mut self) -> Expr {
        let array = self.alloc(Kind::Array { elements: vec![] });
        if !self.check(T::BracketClose) {
            loop {
                if self.check(T::BracketClose) {
                    break;
                }
                match self.parse_expression(false) {
                    None => self.push_error("Expected expression as array element."),
                    Some(e) => {
                        if let Kind::Array { elements } = &mut self.tree[array].kind {
                            elements.push(e);
                        }
                    }
                }
                if !(self.matches(T::Comma) && !self.is_at_end()) {
                    break;
                }
            }
        }
        self.pop_multiline();
        self.consume(T::BracketClose, "Expected closing \"]\" after array elements.");
        self.complete_extents(array);
        Some(array)
    }

    fn parse_dictionary(&mut self) -> Expr {
        let dictionary = self.alloc(Kind::Dictionary { elements: vec![], lua_style: false });
        let mut decided_style = false;
        let mut lua_style = false;
        if !self.check(T::BraceClose) {
            loop {
                if self.check(T::BraceClose) {
                    break;
                }
                let key = self.parse_precedence(Prec::Assignment, false, true);
                if key.is_none() {
                    self.push_error("Expected expression as dictionary key.");
                }
                if !decided_style {
                    match self.current.ty {
                        T::Colon => lua_style = false,
                        T::Equal => lua_style = true,
                        _ => self.push_error("Expected \":\" or \"=\" after dictionary key."),
                    }
                    decided_style = true;
                }
                if lua_style {
                    if let Some(k) = key {
                        let bad = match &self.tree[k].kind {
                            Kind::Identifier { .. } => false,
                            Kind::Literal { value } => !matches!(value, Variant::String(_)),
                            _ => true,
                        };
                        if bad {
                            self.push_error("Expected identifier or string as Lua-style dictionary key (e.g \"{ key = value }\").");
                        }
                    }
                    if !self.matches(T::Equal) {
                        if self.matches(T::Colon) {
                            self.push_error("Expected \"=\" after dictionary key. Mixing dictionary styles is not allowed.");
                            self.advance();
                        } else {
                            self.push_error("Expected \"=\" after dictionary key.");
                        }
                    }
                    if let Some(k) = key {
                        self.tree[k].is_constant = true;
                        let v = match &self.tree[k].kind {
                            Kind::Identifier { name, .. } => Some(Variant::StringName(name.clone())),
                            Kind::Literal { value } => Some(Variant::StringName(value.as_str().unwrap_or_default().to_string())),
                            _ => None,
                        };
                        if let Some(v) = v {
                            self.tree[k].reduced_value = v;
                        }
                    }
                } else if !self.matches(T::Colon) {
                    if self.matches(T::Equal) {
                        self.push_error("Expected \":\" after dictionary key. Mixing dictionary styles is not allowed.");
                        self.advance();
                    } else {
                        self.push_error("Expected \":\" after dictionary key.");
                    }
                }
                let value = self.parse_expression(false);
                if value.is_none() {
                    self.push_error("Expected expression as dictionary value.");
                }
                let pair = match (key, value) {
                    (Some(k), Some(v)) => Some((Some(k), Some(v))),
                    (Some(k), None) => Some((Some(k), Some(self.alloc_recovery(Kind::Literal { value: Variant::Nil })))),
                    (None, Some(v)) => Some((Some(self.alloc_recovery(Kind::Literal { value: Variant::Nil })), Some(v))),
                    _ => None,
                };
                if let Some(pair) = pair {
                    if let Kind::Dictionary { elements, .. } = &mut self.tree[dictionary].kind {
                        elements.push(pair);
                    }
                }
                if !(self.matches(T::Comma) && !self.is_at_end()) {
                    break;
                }
            }
        }
        if let Kind::Dictionary { lua_style: l, .. } = &mut self.tree[dictionary].kind {
            *l = lua_style;
        }
        self.pop_multiline();
        self.consume(T::BraceClose, "Expected closing \"}\" after dictionary elements.");
        self.complete_extents(dictionary);
        Some(dictionary)
    }

    fn parse_grouping(&mut self) -> Expr {
        let grouped = self.parse_expression(false);
        self.pop_multiline();
        if grouped.is_none() {
            self.push_error("Expected grouping expression.");
        } else {
            self.consume(T::ParenthesisClose, "Expected closing \")\" after grouping expression.");
        }
        grouped
    }

    fn parse_attribute(&mut self, prev: Expr) -> Expr {
        let attribute = self.alloc(Kind::Subscript { base: prev, index: None, is_attribute: false });
        self.reset_extents_node(attribute, prev);
        self.update_extents(attribute);
        if self.current.is_node_name() {
            self.current.ty = T::Identifier;
        }
        if !self.consume(T::Identifier, "Expected identifier after \".\" for attribute access.") {
            self.complete_extents(attribute);
            return Some(attribute);
        }
        let id = self.parse_identifier();
        self.tree[attribute].kind = Kind::Subscript { base: prev, index: Some(id), is_attribute: true };
        self.complete_extents(attribute);
        Some(attribute)
    }

    fn parse_subscript(&mut self, prev: Expr) -> Expr {
        let subscript = self.alloc(Kind::Subscript { base: prev, index: None, is_attribute: false });
        self.reset_extents_node(subscript, prev);
        self.update_extents(subscript);
        let index = self.parse_expression(false);
        if index.is_none() {
            self.push_error("Expected expression after \"[\".");
        }
        self.tree[subscript].kind = Kind::Subscript { base: prev, index, is_attribute: false };
        self.pop_multiline();
        self.consume(T::BracketClose, "Expected \"]\" after subscription index.");
        self.complete_extents(subscript);
        Some(subscript)
    }

    fn parse_cast(&mut self, prev: Expr) -> Expr {
        let cast = self.alloc(Kind::Cast { operand: prev, cast_type: None });
        self.reset_extents_node(cast, prev);
        self.update_extents(cast);
        let cast_type = self.parse_type(false);
        self.complete_extents(cast);
        if cast_type.is_none() {
            self.push_error("Expected type specifier after \"as\".");
            return prev;
        }
        self.tree[cast].kind = Kind::Cast { operand: prev, cast_type };
        Some(cast)
    }

    fn parse_call(&mut self, prev: Expr) -> Expr {
        let call = self.alloc(Kind::Call { callee: None, arguments: vec![], function_name: String::new(), is_super: false, is_static: false });
        self.reset_extents_node(call, prev);
        let mut callee = None;
        let mut function_name = String::new();
        let mut is_super = false;
        if self.previous.ty == T::Super {
            is_super = true;
            if self.check(T::ParenthesisOpen) {
                self.push_multiline(true);
                self.advance();
                let Some(cf) = self.current_function else {
                    self.push_error("Cannot use implicit \"super\" call outside of a function.");
                    self.pop_multiline();
                    self.complete_extents(call);
                    return None;
                };
                function_name = self.function_name(Some(cf)).unwrap_or_else(|| "<anonymous>".into());
            } else {
                self.consume(T::Period, "Expected \".\" or \"(\" after \"super\".");
                if !self.consume(T::Identifier, "Expected function name after \".\".") {
                    self.complete_extents(call);
                    return None;
                }
                let identifier = self.parse_identifier();
                callee = Some(identifier);
                function_name = self.tree.name_of(identifier);
                if self.check(T::ParenthesisOpen) {
                    self.push_multiline(true);
                    self.advance();
                } else {
                    self.push_error("Expected \"(\" after function name.");
                    self.complete_extents(call);
                    return None;
                }
            }
        } else {
            callee = prev;
            match prev.map(|p| &self.tree[p].kind) {
                None => self.push_error("Cannot call on an expression. Use \".call()\" if it's a Callable."),
                Some(Kind::Identifier { name, .. }) => function_name = name.clone(),
                Some(Kind::Subscript { is_attribute: true, index, .. }) => {
                    if let Some(i) = index {
                        function_name = self.tree.name_of(*i);
                    }
                }
                Some(_) => self.push_error("Cannot call on an expression. Use \".call()\" if it's a Callable."),
            }
        }
        let mut arguments = vec![];
        loop {
            if self.check(T::ParenthesisClose) {
                break;
            }
            match self.parse_expression(false) {
                None => self.push_error("Expected expression as the function argument."),
                Some(a) => arguments.push(a),
            }
            if !self.matches(T::Comma) {
                break;
            }
        }
        self.tree[call].kind = Kind::Call { callee, arguments, function_name, is_super, is_static: false };
        self.pop_multiline();
        self.consume(T::ParenthesisClose, "Expected closing \")\" after call arguments.");
        self.complete_extents(call);
        Some(call)
    }

    fn parse_get_node(&mut self) -> Expr {
        let prev_name = self.previous.ty.name();
        if !self.current.is_node_name() && !self.check(T::Literal) && !self.check(T::Slash) && !self.check(T::Percent) {
            self.push_error(format!("Expected node path as string or identifier after \"{prev_name}\"."));
            return None;
        }
        if self.check(T::Literal) && !matches!(self.current.literal, Variant::String(_)) {
            self.push_error(format!("Expected node path as string or identifier after \"{prev_name}\"."));
            return None;
        }
        let get_node = self.alloc(Kind::GetNode { full_path: String::new(), use_dollar: true });
        #[derive(PartialEq)]
        enum S {
            Start,
            Slash,
            Percent,
            NodeName,
        }
        let mut state = S::Start;
        let mut full_path = String::new();
        let mut use_dollar = true;
        if self.previous.ty == T::Dollar {
            self.matches(T::Slash);
        } else {
            use_dollar = false;
        }
        loop {
            if self.previous.ty == T::Percent {
                if state != S::Start && state != S::Slash {
                    self.push_error("\"%\" is only valid in the beginning of a node name (either after \"$\" or after \"/\")");
                    self.complete_extents(get_node);
                    return None;
                }
                full_path.push('%');
                state = S::Percent;
            } else if self.previous.ty == T::Slash {
                if state != S::Start && state != S::NodeName {
                    self.push_error("\"/\" is only valid at the beginning of the path or after a node name.");
                    self.complete_extents(get_node);
                    return None;
                }
                full_path.push('/');
                state = S::Slash;
            }
            if self.matches(T::Literal) {
                match &self.previous.literal {
                    Variant::String(s) => {
                        full_path.push_str(&s.clone());
                        state = S::NodeName;
                    }
                    _ => {
                        let pt = match state {
                            S::Start => "$",
                            S::Percent => "%",
                            S::Slash => "/",
                            S::NodeName => "",
                        };
                        self.push_error(format!("Expected node path as string or identifier after \"{pt}\"."));
                        self.complete_extents(get_node);
                        return None;
                    }
                }
            } else if self.current.is_node_name() {
                self.advance();
                full_path.push_str(&self.previous.identifier());
                state = S::NodeName;
            } else if !self.check(T::Slash) && !self.check(T::Percent) {
                self.push_error(format!("Unexpected \"{}\" in node path.", self.current.ty.name()));
                self.complete_extents(get_node);
                return None;
            }
            if !(self.matches(T::Slash) || self.matches(T::Percent)) {
                break;
            }
        }
        self.tree[get_node].kind = Kind::GetNode { full_path, use_dollar };
        self.complete_extents(get_node);
        Some(get_node)
    }

    fn parse_preload(&mut self) -> Expr {
        let preload = self.alloc(Kind::Preload { path: None, resolved_path: "<missing path>".into() });
        self.push_multiline(true);
        self.consume(T::ParenthesisOpen, "Expected \"(\" after \"preload\".");
        let path = self.parse_expression(false);
        if path.is_none() {
            self.push_error("Expected resource path after \"(\".");
        }
        if let Kind::Preload { path: p, .. } = &mut self.tree[preload].kind {
            *p = path;
        }
        self.matches(T::Comma);
        self.pop_multiline();
        self.consume(T::ParenthesisClose, "Expected \")\" after preload path.");
        self.complete_extents(preload);
        Some(preload)
    }

    fn parse_lambda(&mut self) -> Expr {
        let function = NodeId(0);
        let lambda = self.alloc(Kind::Lambda { function, parent_function: self.current_function, parent_lambda: self.current_lambda, captures: vec![], use_self: false });
        let function = self.alloc(Kind::Function(Box::default()));
        let is_static = self.current_function.is_some_and(|f| self.tree.function(f).is_static);
        {
            let f = self.tree.function_mut(function);
            f.source_lambda = Some(lambda);
            f.is_static = is_static;
        }
        if self.matches(T::Identifier) {
            let id = self.parse_identifier();
            self.tree.function_mut(function).identifier = Some(id);
        }
        let multiline_context = self.multiline_stack.last().copied().unwrap_or(false);
        self.push_multiline(false);
        if multiline_context {
            self.tokenizer.push_expression_indented_block();
        }
        self.push_multiline(true);
        if self.tree.function(function).identifier.is_some() {
            self.consume(T::ParenthesisOpen, "Expected opening \"(\" after lambda name.");
        } else {
            self.consume(T::ParenthesisOpen, "Expected opening \"(\" after \"func\".");
        }
        let previous_function = self.current_function;
        self.current_function = Some(function);
        let previous_lambda = self.current_lambda;
        self.current_lambda = Some(lambda);

        let body = self.alloc(Kind::Suite(Box::default()));
        {
            let (cf, cs) = (self.current_function, self.current_suite);
            let s = self.tree.suite_mut(body);
            s.parent_function = cf;
            s.parent_block = cs;
        }
        let previous_suite = self.current_suite;
        self.current_suite = Some(body);
        self.parse_function_signature(function, body, "lambda");
        self.current_suite = previous_suite;

        let previous_in_lambda = self.in_lambda;
        self.in_lambda = true;
        let (could_break, could_continue) = (self.can_break, self.can_continue);
        self.can_break = false;
        self.can_continue = false;

        let body = self.parse_suite("lambda declaration", Some(body), true);
        self.tree.function_mut(function).body = Some(body);
        self.complete_extents(function);
        self.complete_extents(lambda);
        self.pop_multiline();
        if multiline_context {
            while self.check(T::Dedent) || self.check(T::Indent) || self.check(T::Newline) {
                self.current = self.tokenizer.scan();
            }
            self.tokenizer.pop_expression_indented_block();
        }
        self.current_function = previous_function;
        self.current_lambda = previous_lambda;
        self.in_lambda = previous_in_lambda;
        if let Kind::Lambda { function: f, .. } = &mut self.tree[lambda].kind {
            *f = function;
        }
        self.can_break = could_break;
        self.can_continue = could_continue;
        Some(lambda)
    }

    fn parse_type_test(&mut self, prev: Expr) -> Expr {
        let mut not_node = None;
        if self.matches(T::Not) {
            let n = self.alloc(Kind::UnaryOp { operation: UnaryOp::LogicNot, operand: None });
            self.reset_extents_node(n, prev);
            self.update_extents(n);
            not_node = Some(n);
        }
        let type_test = self.alloc(Kind::TypeTest { operand: prev, test_type: None });
        self.reset_extents_node(type_test, prev);
        self.update_extents(type_test);
        let test_type = self.parse_type(false);
        self.tree[type_test].kind = Kind::TypeTest { operand: prev, test_type };
        self.complete_extents(type_test);
        if let Some(n) = not_node {
            self.tree[n].kind = Kind::UnaryOp { operation: UnaryOp::LogicNot, operand: Some(type_test) };
            self.complete_extents(n);
        }
        if test_type.is_none() {
            if not_node.is_none() {
                self.push_error("Expected type specifier after \"is\".");
            } else {
                self.push_error("Expected type specifier after \"is not\".");
            }
        }
        Some(not_node.unwrap_or(type_test))
    }

    pub fn parse_type(&mut self, allow_void: bool) -> Option<NodeId> {
        let ty = self.alloc(Kind::Type { type_chain: vec![], container_types: vec![] });
        if !self.matches(T::Identifier) {
            if self.matches(T::Void) {
                if allow_void {
                    self.complete_extents(ty);
                    return Some(ty);
                } else {
                    self.push_error("\"void\" is only allowed for a function return type.");
                }
            }
            self.complete_extents(ty);
            return None;
        }
        let element = self.parse_identifier();
        let mut chain = vec![element];
        let mut containers = vec![];
        if self.matches(T::BracketOpen) {
            let mut first_pass = true;
            let mut result = Some(ty);
            loop {
                let container = self.parse_type(false);
                match container {
                    None => {
                        self.push_error(format!("Expected type for collection after \"{}\".", if first_pass { "[" } else { "," }));
                        self.complete_extents(ty);
                        result = None;
                        break;
                    }
                    Some(c) => {
                        let nested = matches!(&self.tree[c].kind, Kind::Type { container_types, .. } if !container_types.is_empty());
                        if nested {
                            self.push_error("Nested typed collections are not supported.");
                        } else {
                            containers.push(c);
                        }
                    }
                }
                first_pass = false;
                if !self.matches(T::Comma) {
                    break;
                }
            }
            self.tree[ty].kind = Kind::Type { type_chain: chain, container_types: containers };
            self.consume(T::BracketClose, "Expected closing \"]\" after collection type.");
            if result.is_some() {
                self.complete_extents(ty);
            }
            return result;
        }
        while self.matches(T::Period) {
            if self.consume(T::Identifier, "Expected inner type name after \".\".") {
                chain.push(self.parse_identifier());
            }
        }
        self.tree[ty].kind = Kind::Type { type_chain: chain, container_types: containers };
        self.complete_extents(ty);
        Some(ty)
    }
}

impl Node {
    fn clone_extents(&self) -> (i32, i32, i32, i32) {
        (self.start_line, self.end_line, self.start_column, self.end_column)
    }
}
