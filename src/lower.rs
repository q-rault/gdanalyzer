//! Lowering: from gdsyntax's lossless tree to the parse tree of
//! `gdscript_parser.h` that the analyzer works on.
//!
//! gdsyntax ports Godot's tokenizer and parser for syntax only. What Godot's
//! parser does beyond syntax is done here, in the order Godot does it, so
//! that the tree, the errors and the warnings are the ones Godot's parser
//! produces:
//!
//! - scopes: the locals of each block, identifiers resolved to them, usages;
//! - names declared twice (members, locals, parameters, enum keys, binds);
//! - `@tool`, `@icon`, `@static_unload` and `@warning_ignore*` bookkeeping;
//! - the parser's warnings (standalone expressions, unreachable code...);
//! - Godot's node extents (lines and columns), which differ from the tree's
//!   ranges: a binary operator starts at its left operand, a declaration
//!   ends before its newline, a type starts at the token before it...
//!
//! Only trees without syntax errors are lowered: Godot doesn't analyze a
//! script that doesn't parse either.

use crate::ast::*;
use crate::script::{
    AT_CLASS, AT_SCRIPT, AT_STANDALONE, ParsedScript, ParserError, annotation_applies_to,
    annotation_info, capitalize, local_kind_name, member_type_name,
};
use crate::variant::Variant;
use gdsyntax::SyntaxKind::{self, *};
use gdsyntax::SyntaxTree;

mod flat;
use flat::{CElement, CNode, CToken, Flat};

/// (start_line, start_column, end_line, end_column), as Godot's tokens.
type Ext = (i32, i32, i32, i32);

/// Where a syntax node starts and ends.
#[derive(Default)]
struct Bounds {
    /// Its first code token (not trivia, a newline or indentation).
    start: Ext,
    /// The last token Godot's parser advanced over inside it: dedents don't
    /// move extents.
    end: Ext,
    /// The end of a declaration or simple statement: Godot completes it
    /// before `end_statement()` reads its newline or semicolon.
    end_stmt: Ext,
    /// From its first code token to its last, without the semicolons that
    /// end statements.
    span: TextRange,
}

/// Parse `source` with gdsyntax and lower it: the tree, errors and warnings
/// Godot's parser leaves.
pub fn parse(source: &str, script_path: &str) -> ParsedScript {
    lower(&gdsyntax::parse(source), script_path)
}

/// Lower a tree gdsyntax has parsed. Keep `syntax` to go from a node's
/// [`span`](crate::ast::Node::span) back to the syntax tree:
///
/// ```
/// let syntax = gdsyntax::parse("var speed := 2 * 3\n");
/// let script = gdanalyzer::lower::lower(&syntax, "res://a.gd");
/// let product = script.tree.nodes.iter().find(|n| matches!(n.kind, gdanalyzer::ast::Kind::BinaryOp { .. })).unwrap();
/// assert_eq!(&syntax.source()[product.span], "2 * 3");
/// let element = syntax.root().covering_element(product.span);
/// assert_eq!(element.kind(), gdsyntax::SyntaxKind::BINARY_EXPR);
/// ```
pub fn lower(syntax: &SyntaxTree, script_path: &str) -> ParsedScript {
    let source = syntax.source();
    let mut p = ParsedScript::new(script_path);
    let syntax_errors: Vec<(u32, ParserError)> = syntax
        .errors()
        .into_iter()
        .map(|e| {
            let error = ParserError {
                message: e.message,
                start_line: e.start.line as i32,
                start_column: e.start.column as i32,
            };
            (e.range.start as u32, error)
        })
        .collect();
    let eof = (
        source.len(),
        source.bytes().filter(|&b| b == b'\n').count() as i32 + 2,
    );
    let flat = Flat::new(syntax);
    let mut syntax_errors = syntax_errors;
    // Godot's tokenizer refuses identifiers that look like a keyword.
    for t in flat.root().tokens().filter(|t| t.kind() == IDENTIFIER) {
        if let Some(keyword) = crate::confusable::confusable_keyword(t.text()) {
            let (line, column, _, _) = t.position();
            let error = ParserError {
                message: format!(
                    "Identifier \"{}\" is visually similar to the GDScript keyword \"{keyword}\" and thus not allowed.",
                    t.text()
                ),
                start_line: line as i32,
                start_column: column as i32,
            };
            let at = u32::from(t.text_range().start());
            let i = syntax_errors.partition_point(|(s, _)| *s <= at);
            syntax_errors.insert(i, (at, error));
        }
    }
    // Where Godot 4.6 reports its tokenizer's errors: the token before.
    let positioned: Vec<(u32, (i32, i32))> = flat
        .root()
        .tokens()
        .filter(|t| is_godot_token(t) && !matches!(t.kind(), INDENT | DEDENT))
        .map(|t| {
            let (line, column, _, _) = t.position();
            (
                u32::from(t.text_range().end()),
                (line as i32, column as i32),
            )
        })
        .collect();
    for (at, e) in &syntax_errors {
        if !is_tokenizer_error(&e.message) {
            continue;
        }
        let i = positioned.partition_point(|(end, _)| end <= at);
        if let Some((_, before)) = i.checked_sub(1).map(|i| positioned[i]) {
            p.tokenizer_errors
                .push(((e.start_line, e.start_column, e.message.clone()), before));
        }
    }
    // About one of Godot's nodes for every three syntax elements.
    p.tree.nodes.reserve(flat.len() / 3);
    let mut l = Lowerer {
        p: &mut p,
        f: &flat,
        eof,
        pending_annotations: vec![],
        current_class: None,
        current_function: None,
        current_suite: None,
        current_lambda: None,
        cursor: 0,
        cursors: vec![],
    };
    l.program();
    l.reached(TextSize::from(source.len() as u32));
    let cursors = std::mem::take(&mut l.cursors);
    p.has_syntax_errors = !syntax_errors.is_empty();
    p.eof_line = eof.1;
    merge_errors(&mut p, syntax_errors, cursors);
    p
}

/// Whether `message` is one of Godot's tokenizer errors (`make_error` in
/// `gdscript_tokenizer.cpp`).
fn is_tokenizer_error(message: &str) -> bool {
    const PREFIXES: [&str; 18] = [
        "Cannot use a decimal point ",
        "Expected new line after \"\\\".",
        "Invalid UTF-16 sequence in string",
        "Invalid escape in string.",
        "Invalid hexadecimal digit in unicode escape sequence.",
        "Invisible text direction control character present in the string",
        "Mixed use of tabs and spaces for indentation.",
        "Unexpected carriage return character.",
        "Unindent doesn't match the previous indentation level.",
        "Unterminated string.",
        "Expected exponent value after \"e\".",
        "Multiple underscores cannot be adjacent in a numeric literal.",
        "Unexpected underscore after ",
        "Closing \"",
        "Expected hexadecimal digit after \"0",
        "Expected binary digit after \"0",
        "Invalid character \"",
        "Invalid white space character U+",
    ];
    PREFIXES.iter().any(|prefix| message.starts_with(prefix))
        || message.starts_with("Used ")
            && message.contains(" character for indentation instead of ")
        || message.starts_with("Identifier \"")
            && message.contains("\" is visually similar to the GDScript keyword \"")
}

/// Put gdsyntax's errors among the lowering's in the order Godot reports
/// them. Godot's parser reports both as it reads the script: an error of
/// the lowering (a name declared twice...) goes after the syntax errors
/// found before the point it is raised at (`cursors`), and before the
/// others.
fn merge_errors(p: &mut ParsedScript, syntax: Vec<(u32, ParserError)>, cursors: Vec<u32>) {
    if syntax.is_empty() {
        return;
    }
    let lowering = std::mem::take(&mut p.errors);
    let mut syntax = syntax.into_iter().peekable();
    for (error, cursor) in lowering.into_iter().zip(cursors) {
        while let Some((_, e)) = syntax.next_if(|(at, _)| *at < cursor) {
            p.errors.push(e);
        }
        p.errors.push(error);
    }
    p.errors.extend(syntax.map(|(_, e)| e));
}

struct Lowerer<'a> {
    p: &'a mut ParsedScript,
    f: &'a Flat<'a>,
    /// The source length, and the line of Godot's end-of-file token: its
    /// tokenizer adds a newline when it reaches the end, so that line is
    /// one past the last one, two if the file ends with a newline.
    eof: (usize, i32),
    /// Godot's annotation stack: a statement annotation that ends its block
    /// goes to the next statement or member, even outside that block.
    pending_annotations: Vec<NodeId>,
    current_class: Option<NodeId>,
    current_function: Option<NodeId>,
    current_suite: Option<NodeId>,
    current_lambda: Option<NodeId>,
    /// How far Godot's parser would be: the end of the last construct
    /// lowered, as a byte offset.
    cursor: u32,
    /// Where the parser was when each of the lowering's errors was raised,
    /// to put them among the syntax errors (`merge_errors`).
    cursors: Vec<u32>,
}

// ---- Tokens of the lossless tree ----

/// A token Godot's parser sees (not trivia).
fn is_godot_token(t: &CToken) -> bool {
    !t.kind().is_trivia()
}

fn is_code(t: &CToken) -> bool {
    is_godot_token(t) && !matches!(t.kind(), NEWLINE | INDENT | DEDENT)
}

fn child_token<'a>(node: &CNode<'a>, kind: SyntaxKind) -> Option<CToken<'a>> {
    node.children_with_tokens()
        .filter_map(|e| e.into_token())
        .find(|t| t.kind() == kind)
}

fn has_child_token(node: &CNode, kind: SyntaxKind) -> bool {
    child_token(node, kind).is_some()
}

/// The name declared after the keyword `after` (or first, if `after` is
/// `None`): an identifier, or a keyword allowed as one (`match`, `PI`...).
fn name_after<'a>(node: &CNode<'a>, after: Option<SyntaxKind>) -> Option<CToken<'a>> {
    let mut seen = after.is_none();
    for e in node.children_with_tokens() {
        match e {
            CElement::Token(t) if t.kind().is_trivia() => {}
            CElement::Token(t) if seen => {
                return is_name(t.kind()).then_some(t);
            }
            CElement::Token(t) if Some(t.kind()) == after => seen = true,
            CElement::Node(_) if seen => return None,
            _ => {}
        }
    }
    None
}

/// An identifier, or a keyword allowed as a name (`match`, `PI`...).
fn is_name(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        IDENTIFIER | MATCH_KW | WHEN_KW | CONST_PI | CONST_TAU | CONST_INF | CONST_NAN
    )
}

fn child_node<'a>(node: &CNode<'a>, kind: SyntaxKind) -> Option<CNode<'a>> {
    node.children().find(|n| n.kind() == kind)
}

fn is_expression(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        LITERAL
            | NAME_REF
            | SELF_EXPR
            | UNARY_EXPR
            | BINARY_EXPR
            | TERNARY_EXPR
            | ASSIGNMENT
            | AWAIT_EXPR
            | ARRAY
            | DICT
            | PAREN_EXPR
            | ATTRIBUTE
            | SUBSCRIPT
            | CAST
            | CALL
            | GET_NODE
            | PRELOAD
            | LAMBDA
            | TYPE_TEST
    )
}

fn is_pattern(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        BIND_PATTERN
            | WILDCARD_PATTERN
            | REST_PATTERN
            | ARRAY_PATTERN
            | DICT_PATTERN
            | EXPR_PATTERN
    )
}

fn expressions<'a>(node: &CNode<'a>) -> Vec<CNode<'a>> {
    node.children()
        .filter(|n| is_expression(n.kind()))
        .collect()
}

/// The expressions in `node` that aren't in another expression, nor in a
/// type, a block or an `ERROR` node.
fn expressions_inside<'a>(node: &CNode<'a>, out: &mut Vec<CNode<'a>>) {
    for child in node.children() {
        if is_expression(child.kind()) {
            out.push(child);
        } else if !matches!(child.kind(), ERROR | TYPE | SUITE) {
            expressions_inside(&child, out);
        }
    }
}

/// Whether an expression node has what its lowering needs: syntax errors
/// can leave it without (then it is also broken, see `CNode::is_broken`).
fn well_formed(node: &CNode) -> bool {
    let code = || {
        node.children_with_tokens()
            .filter_map(|e| e.into_token())
            .filter(is_code)
    };
    match node.kind() {
        LITERAL | NAME_REF | UNARY_EXPR | GET_NODE => code().next().is_some(),
        PAREN_EXPR | ATTRIBUTE | CAST | TYPE_TEST | SUBSCRIPT | TERNARY_EXPR => {
            first_expression(node).is_some()
        }
        BINARY_EXPR => first_expression(node).is_some() && code().any(|t| t.kind() != NOT_KW),
        ASSIGNMENT => first_expression(node).is_some() && code().next().is_some(),
        CALL => has_child_token(node, SUPER_KW) || first_expression(node).is_some(),
        _ => true,
    }
}

fn first_expression<'a>(node: &CNode<'a>) -> Option<CNode<'a>> {
    node.children().find(|n| is_expression(n.kind()))
}

/// The expression right after a token of `kind`, among `node`'s children.
fn expression_after<'a>(node: &CNode<'a>, kind: SyntaxKind) -> Option<CNode<'a>> {
    let mut seen = false;
    for e in node.children_with_tokens() {
        match e {
            CElement::Token(t) if t.kind() == kind => seen = true,
            CElement::Node(n) if seen && is_expression(n.kind()) => {
                return Some(n);
            }
            _ => {}
        }
    }
    None
}

/// `var x: = 1` and `const C := 1`: a colon followed by `=`.
fn infers_type(node: &CNode) -> bool {
    let code: Vec<SyntaxKind> = node
        .children_with_tokens()
        .filter(|e| e.as_token().is_none_or(|t| !t.kind().is_trivia()))
        .map(|e| e.kind())
        .collect();
    code.windows(2).any(|w| w[0] == COLON && w[1] == EQUAL)
}

/// The value of a number token, as gdanalyzer's tokenizer computes it.
fn number_value(text: &str, is_float: bool) -> Variant {
    let number: String = text.chars().filter(|c| *c != '_').collect();
    let negative = number.starts_with('-');
    let unsigned = number.trim_start_matches(['+', '-']);
    let lower = unsigned.to_ascii_lowercase();
    if lower.starts_with("0x") || lower.starts_with("0b") {
        let base = if lower.starts_with("0x") { 16 } else { 2 };
        let v = i64::from_str_radix(&unsigned[2..], base).unwrap_or(0);
        Variant::Int(if negative { -v } else { v })
    } else if is_float {
        Variant::Float(number.parse::<f64>().unwrap_or_else(|_| {
            let fixed = if number.ends_with('.') {
                format!("{number}0")
            } else {
                number.clone()
            };
            fixed.parse().unwrap_or(0.0)
        }))
    } else {
        Variant::Int(number.parse::<i64>().unwrap_or(0))
    }
}

fn string_value(t: &CToken) -> String {
    gdsyntax::literal::string_value(t.text()).unwrap_or_default()
}

impl Lowerer<'_> {
    // ---- Extents ----

    fn ext(&self, t: &CToken) -> Ext {
        let r = t.text_range();
        let (line, column, end_line, end_column) = t.position();
        let (line, column) = (line as i32, column as i32);
        if t.kind() == NEWLINE {
            // Godot's newline token is one column wide, on its own line; the
            // one added at the end of a file without a final newline sits on
            // the last character.
            let c = column - if t.text().is_empty() { 1 } else { 0 };
            return (line, c, line, c + 1);
        }
        let (len, eof_line) = self.eof;
        if usize::from(r.start()) == len {
            // Dedents and the end of the file, after Godot's added newline.
            return (eof_line, 1, eof_line, 1);
        }
        if usize::from(r.end()) == len {
            // A token on the last character: the newline Godot adds while
            // reading it moves its end to the start of the next line.
            return (line, column, eof_line, 1);
        }
        (line, column, end_line as i32, end_column as i32)
    }

    /// The first code token that isn't part of an annotation.
    fn first_ext_after_annotations(&self, node: &CNode) -> Ext {
        node.tokens()
            .filter(is_code)
            .find(|t| {
                !t.parent_ancestors()
                    .take_while(|a| a != node)
                    .any(|a| a.kind() == ANNOTATION_NODE)
            })
            .map(|t| self.ext(&t))
            .unwrap_or_default()
    }

    /// Where `node` starts and ends, for Godot and in the source, from one
    /// look at its first tokens and one at its last ones.
    fn bounds(&self, node: &CNode) -> Bounds {
        let first = node.tokens().find(is_code);
        let (mut last, mut last_stmt, mut last_code) = (None, None, None);
        for t in node.tokens().rev() {
            if !is_godot_token(&t) || matches!(t.kind(), DEDENT | INDENT) {
                continue;
            }
            last.get_or_insert(t);
            if last_stmt.is_none() {
                let ends_statement = matches!(t.kind(), NEWLINE | SEMICOLON) && {
                    let parent = t.parent();
                    &parent == node || parent.kind() == PROPERTY
                };
                if !ends_statement {
                    last_stmt = Some(t);
                }
            }
            if last_code.is_none() && is_code(&t) && t.kind() != SEMICOLON {
                last_code = Some(t);
            }
            if last_stmt.is_some() && last_code.is_some() {
                break;
            }
        }
        let ext = |t: Option<CToken>| t.map(|t| self.ext(&t)).unwrap_or_default();
        Bounds {
            start: ext(first),
            end: ext(last),
            end_stmt: ext(last_stmt),
            span: match (first, last_code) {
                (Some(first), Some(last)) => {
                    TextRange::new(first.text_range().start(), last.text_range().end())
                }
                _ => TextRange::empty(node.text_range().start()),
            },
        }
    }

    /// Godot's parser is past `offset`: the errors raised so far were
    /// raised before it got there.
    fn reached(&mut self, offset: TextSize) {
        self.cursors
            .resize(self.p.errors.len().max(self.cursors.len()), self.cursor);
        self.cursor = self.cursor.max(offset.into());
    }

    /// An expression a syntax error breaks: an unknown value holding the
    /// expressions inside it that could be lowered.
    fn error_expression(&mut self, node: &CNode) -> NodeId {
        let mut children = vec![];
        if node.kind() == LAMBDA {
            children.push(self.lambda(node));
        } else {
            let mut inside = vec![];
            expressions_inside(node, &mut inside);
            for e in inside {
                children.push(self.expression(&e));
            }
        }
        let bounds = self.bounds(node);
        let error = self.add(Kind::Error { children });
        self.set_ext(error, bounds.start, bounds.end);
        self.p.tree[error].span = bounds.span;
        error
    }

    /// Whether identifier `id` names something a syntax error may have
    /// swallowed or moved: it isn't a local in scope, and the name is one
    /// of `Flat::lost_names`, or (`by_position`) it is past the first
    /// syntax error, where blocks and classes may not be the ones meant.
    fn is_lost(&self, id: NodeId, by_position: bool) -> bool {
        let n = &self.p.tree[id];
        let Kind::Identifier { name, source, .. } = &n.kind else {
            return false;
        };
        let past = by_position && self.f.after_first_error(n.span.start());
        self.f.has_errors()
            && match source {
                IdentifierSource::Undefined => past || self.f.is_lost_name(name),
                // A local of a block recovery may have changed: the name may
                // be meant for a declaration it moved (a function turned
                // into a lambda declares its parameters there).
                _ => past && self.f.is_lost_name(name),
            }
    }

    /// An identifier that may name something a syntax error swallowed is
    /// unknown, rather than not declared.
    fn unless_lost(&mut self, id: NodeId) -> NodeId {
        let lost = self.is_lost(id, true);
        self.wrap_if(lost, id)
    }

    /// `expression` in a statement or declaration a syntax error breaks:
    /// unknown.
    fn wrap_if(&mut self, broken: bool, expression: NodeId) -> NodeId {
        if !broken || matches!(self.p.tree[expression].kind, Kind::Error { .. }) {
            return expression;
        }
        let error = self.add(Kind::Error {
            children: vec![expression],
        });
        let n = &self.p.tree[expression];
        let (start, end, span) = (
            (n.start_line, n.start_column, 0, 0),
            (0, 0, n.end_line, n.end_column),
            n.span,
        );
        self.set_ext(error, start, end);
        self.p.tree[error].span = span;
        error
    }

    /// The expression a broken statement or declaration lacks (`var x =`,
    /// `if:`): unknown, where it would start.
    fn missing_expression(&mut self, bounds: &Bounds) -> NodeId {
        let error = self.add(Kind::Error { children: vec![] });
        self.set_ext(error, bounds.end, bounds.end);
        self.p.tree[error].span = TextRange::empty(bounds.span.end());
        error
    }

    /// The expression after `kind` in `node`, unknown if `node` is broken.
    fn expression_after_in(
        &mut self,
        node: &CNode,
        kind: SyntaxKind,
        bounds: &Bounds,
    ) -> Option<NodeId> {
        let broken = node.is_broken();
        match expression_after(node, kind) {
            Some(e) => {
                let e = self.expression(&e);
                Some(self.wrap_if(broken, e))
            }
            None if broken && has_child_token(node, kind) => Some(self.missing_expression(bounds)),
            None => None,
        }
    }

    /// The first expression of `node` (a condition...), unknown if `node`
    /// is broken.
    fn first_expression_in(&mut self, node: &CNode, bounds: &Bounds) -> Option<NodeId> {
        let broken = node.is_broken();
        match first_expression(node) {
            Some(e) => {
                let e = self.expression(&e);
                Some(self.wrap_if(broken, e))
            }
            None if broken => Some(self.missing_expression(bounds)),
            None => None,
        }
    }

    /// The block of `node` (an `if`, a loop, a function...), or an empty
    /// one where a syntax error left none.
    fn block_of(&mut self, node: &CNode, existing: Option<NodeId>, for_lambda: bool) -> NodeId {
        if let Some(suite) = child_node(node, SUITE) {
            return self.block(&suite, existing, for_lambda);
        }
        let suite = existing.unwrap_or_else(|| self.add(Kind::Suite(Box::default())));
        let parent = self.current_suite;
        let parent_in_loop = parent.is_some_and(|p| self.p.tree.suite(p).is_in_loop);
        let cf = self.current_function;
        let s = self.p.tree.suite_mut(suite);
        s.parent_block = parent;
        s.parent_function = cf;
        if !for_lambda && parent_in_loop {
            s.is_in_loop = true;
        }
        let bounds = self.bounds(node);
        self.set_ext(suite, bounds.end, bounds.end);
        self.p.tree[suite].span = TextRange::empty(bounds.span.end());
        suite
    }

    fn set_ext(&mut self, id: NodeId, start: Ext, end: Ext) {
        let n = &mut self.p.tree[id];
        n.start_line = start.0;
        n.start_column = start.1;
        n.end_line = end.2;
        n.end_column = end.3;
    }

    fn start_of(&self, id: NodeId) -> Ext {
        let n = &self.p.tree[id];
        (n.start_line, n.start_column, n.end_line, n.end_column)
    }

    fn add(&mut self, kind: Kind) -> NodeId {
        self.p.tree.add(kind)
    }

    fn error(&mut self, message: impl Into<String>, at: Ext) {
        self.p.errors.push(ParserError {
            message: message.into(),
            start_line: at.0,
            start_column: at.1,
        });
    }

    // ---- Scopes ----

    fn get_local(&self, suite: Option<NodeId>, name: &str) -> Option<Local> {
        self.find_local(suite, name).cloned()
    }

    fn find_local(&self, suite: Option<NodeId>, name: &str) -> Option<&Local> {
        let mut s = suite;
        while let Some(id) = s {
            let data = self.p.tree.suite(id);
            if let Some(i) = data.locals_indices.get(name) {
                return Some(&data.locals[*i]);
            }
            s = data.parent_block;
        }
        None
    }

    fn suite(&mut self) -> &mut SuiteData {
        let s = self.current_suite.unwrap();
        self.p.tree.suite_mut(s)
    }

    fn class_mut(&mut self) -> &mut ClassData {
        let c = self.current_class.unwrap();
        self.p.tree.class_mut(c)
    }

    fn add_usage(&mut self, node: NodeId, delta: i32) {
        match &mut self.p.tree[node].kind {
            Kind::Variable { a, .. } => a.usages += delta,
            Kind::Constant(a) | Kind::Parameter(a) => a.usages += delta,
            Kind::Identifier { usages, .. } => *usages += delta,
            _ => {}
        }
    }

    fn function_name(&self, function: Option<NodeId>) -> Option<String> {
        let id = self.p.tree.function(function?).identifier?;
        Some(self.p.tree.name_of(id))
    }

    fn annotation_name(&self, id: NodeId) -> String {
        match &self.p.tree[id].kind {
            Kind::Annotation { name, .. } => name.clone(),
            _ => String::new(),
        }
    }

    /// `parse_identifier()`: every identifier, declared names and attribute
    /// names included, is looked up among the locals in scope.
    fn identifier(&mut self, t: &CToken) -> NodeId {
        let id = self.identifier_ref(t);
        if crate::confusable::spoof_check(t.text()) {
            self.p.push_warning(
                id,
                crate::script::PARSER_CONFUSABLE_IDENTIFIER,
                vec![t.text().to_string()],
            );
        }
        id
    }

    /// An identifier in an expression or a Lua-style key: Godot reads it
    /// without the check for misleading characters.
    fn identifier_ref(&mut self, t: &CToken) -> NodeId {
        let name = t.text();
        let id = self.add(Kind::Identifier {
            name: name.to_string(),
            source: IdentifierSource::Undefined,
            source_node: None,
            suite: self.current_suite,
            source_function: None,
            usages: 0,
        });
        let e = self.ext(t);
        self.set_ext(id, e, e);
        self.p.tree[id].span = t.text_range();
        if let Some(local) = self.find_local(self.current_suite, name) {
            let (kind, node, function) = (local.kind, local.node, local.source_function);
            let source = match kind {
                LocalKind::Constant => IdentifierSource::LocalConstant,
                LocalKind::Variable => IdentifierSource::LocalVariable,
                LocalKind::Parameter => IdentifierSource::FunctionParameter,
                LocalKind::ForVariable => IdentifierSource::LocalIterator,
                LocalKind::PatternBind => IdentifierSource::LocalBind,
            };
            if let Kind::Identifier {
                source: s,
                source_node,
                source_function,
                ..
            } = &mut self.p.tree[id].kind
            {
                *s = source;
                *source_node = Some(node);
                *source_function = function;
            }
            self.add_usage(node, 1);
        }
        id
    }

    // ---- Program and classes ----

    fn program(&mut self) {
        let root = self.f.root();
        let head = self.add(Kind::Class(Box::default()));
        self.p.head = Some(head);
        {
            let n = &mut self.p.tree[head];
            (n.start_line, n.start_column, n.end_line, n.end_column) = (1, 1, 1, 1);
        }
        self.p.tree.class_mut(head).fqcn = self.p.script_path.clone();
        self.current_class = Some(head);

        if !root.tokens().any(|t| is_code(&t)) {
            let nd = self.add(Kind::Pass);
            self.p.tree[nd].start_line = 1;
            self.p.push_warning(nd, "EMPTY_FILE", vec![]);
        }

        // The script's prologue: annotations, doc strings, class_name, extends.
        let children: Vec<CNode> = root.children().collect();
        let mut pending: Vec<NodeId> = Vec::new();
        let mut i = 0;
        let mut seen_class_or_extends = false;
        while i < children.len() {
            let child = &children[i];
            match child.kind() {
                ANNOTATION_NODE if !seen_class_or_extends => {
                    let annotation = self.annotation(child);
                    let name = self.annotation_name(annotation);
                    if annotation_applies_to(&name, AT_CLASS) {
                        pending.push(annotation);
                    } else if annotation_applies_to(&name, AT_SCRIPT) {
                        self.p.tree[head].annotations.append(&mut pending);
                        if name == "@tool" || name == "@icon" || name == "@static_unload" {
                            self.p.apply_annotation(annotation, Some(head));
                        } else {
                            self.p.tree[head].annotations.push(annotation);
                        }
                    } else if annotation_applies_to(&name, AT_STANDALONE) {
                        if name == "@warning_ignore_start" || name == "@warning_ignore_restore" {
                            self.p.warning_ignore_region(annotation);
                        } else {
                            // Groups end the prologue.
                            self.add_member_group(annotation);
                            i += 1;
                            break;
                        }
                    } else {
                        break;
                    }
                }
                STRING_STATEMENT => self.standalone_string(child),
                CLASS_NAME | EXTENDS => {
                    if !seen_class_or_extends {
                        let kw = child
                            .children_with_tokens()
                            .filter_map(|e| e.into_token())
                            .find(is_code)
                            .unwrap();
                        let e = self.ext(&kw);
                        let n = &mut self.p.tree[head];
                        (n.start_line, n.start_column, n.end_line, n.end_column) = e;
                        seen_class_or_extends = true;
                    }
                    for a in child.children().filter(|n| n.kind() == ANNOTATION_NODE) {
                        let annotation = self.annotation(&a);
                        pending.push(annotation);
                    }
                    self.p.tree[head].annotations.append(&mut pending);
                    if child.kind() == CLASS_NAME {
                        if let Some(t) = child_token(child, IDENTIFIER) {
                            let id = self.identifier(&t);
                            let c = self.p.tree.class_mut(head);
                            c.identifier = Some(id);
                            c.fqcn = t.text().to_string();
                        }
                        if let Some(extends) = child_node(child, EXTENDS) {
                            self.extends(&extends);
                        }
                    } else {
                        self.extends(child);
                    }
                }
                _ => break,
            }
            i += 1;
        }
        if i >= children.len() {
            self.p.tree[head].annotations.append(&mut pending);
        }
        for annotation in self.p.tree[head].annotations.clone() {
            if self.annotation_name(annotation) == "@abstract" {
                self.p.apply_annotation(annotation, Some(head));
            }
        }
        self.base_may_be_lost();
        self.p.apply_warning_ignores(head);
        self.class_body(&children[i.min(children.len())..], pending);

        // Godot ends the script's class at the end-of-file token.
        let end_line = if self.eof.0 == 0 { 1 } else { self.eof.1 };
        let span = self.bounds(&root).span;
        let n = &mut self.p.tree[head];
        n.end_line = end_line;
        n.end_column = 1;
        n.span = span;
    }

    fn add_member_group(&mut self, annotation: NodeId) {
        let c = self.class_mut();
        let name = format!("@group_{}", c.members.len());
        c.add_member(Member {
            kind: MemberKind::Group,
            node: annotation,
            name,
            enum_value: None,
        });
    }

    fn extends(&mut self, node: &CNode) {
        self.class_mut().extends_used = true;
        let mut broken = node.is_broken();
        let before = {
            let c = self.class_mut();
            (c.extends.len(), c.extends_path.clone())
        };
        for t in node.children_with_tokens().filter_map(|e| e.into_token()) {
            match t.kind() {
                STRING => {
                    let s = string_value(&t);
                    self.class_mut().extends_path = s;
                }
                IDENTIFIER => {
                    let id = self.identifier(&t);
                    let lost = self.is_lost(id, false);
                    self.class_mut().extends.push(id);
                    if lost {
                        broken = true;
                    }
                }
                _ => {}
            }
        }
        if broken {
            // A base a syntax error breaks, or that may be a class one
            // swallowed: unknown, unless an `extends` before it names one.
            let c = self.class_mut();
            c.extends.truncate(before.0);
            c.extends_path = before.1;
        }
    }

    /// A class without `extends` in a script where a syntax error may have
    /// swallowed one: its base is unknown rather than `RefCounted`.
    fn base_may_be_lost(&mut self) {
        if self.f.extends_lost() && !self.class_mut().extends_used {
            self.class_mut().extends_used = true;
        }
    }

    fn class_body(&mut self, members: &[CNode], pending: Vec<NodeId>) {
        self.pending_annotations.extend(pending);
        for member in members {
            match member.kind() {
                VAR => {
                    let annotations = std::mem::take(&mut self.pending_annotations);
                    self.class_member(member, "variable", annotations)
                }
                CONST => {
                    let annotations = std::mem::take(&mut self.pending_annotations);
                    self.class_member(member, "constant", annotations)
                }
                SIGNAL => {
                    let annotations = std::mem::take(&mut self.pending_annotations);
                    self.class_member(member, "signal", annotations)
                }
                FUNC => {
                    let annotations = std::mem::take(&mut self.pending_annotations);
                    self.class_member(member, "function", annotations)
                }
                CLASS => {
                    let annotations = std::mem::take(&mut self.pending_annotations);
                    self.class_member(member, "class", annotations)
                }
                ENUM => {
                    let annotations = std::mem::take(&mut self.pending_annotations);
                    self.class_member(member, "enum", annotations)
                }
                EXTENDS => self.extends(member),
                ANNOTATION_NODE => {
                    let annotation = self.annotation(member);
                    let name = self.annotation_name(annotation);
                    if name == "@export_category"
                        || name == "@export_group"
                        || name == "@export_subgroup"
                    {
                        self.add_member_group(annotation);
                    } else if name == "@warning_ignore_start" || name == "@warning_ignore_restore" {
                        self.p.warning_ignore_region(annotation);
                    } else {
                        self.pending_annotations.push(annotation);
                    }
                }
                STRING_STATEMENT => self.standalone_string(member),
                _ => {}
            }
        }
    }

    /// A string alone on a line at class level (Godot's
    /// `parse_standalone_string`).
    fn standalone_string(&mut self, node: &CNode) {
        if let Some(t) = node
            .children_with_tokens()
            .filter_map(|e| e.into_token())
            .find(is_code)
        {
            let (line, column, ..) = self.ext(&t);
            self.p
                .push_warning_at(crate::script::STANDALONE_STRING, line, column);
        }
    }

    fn class_member(&mut self, node: &CNode, member_kind: &str, mut annotations: Vec<NodeId>) {
        for a in node.children().filter(|n| n.kind() == ANNOTATION_NODE) {
            let annotation = self.annotation(&a);
            annotations.push(annotation);
        }
        let is_static = has_child_token(node, STATIC_KW);
        let member = match node.kind() {
            VAR => {
                if is_static {
                    self.class_mut().has_static_data = true;
                }
                self.variable(node, is_static, true)
            }
            CONST => self.constant(node),
            SIGNAL => self.signal(node),
            FUNC => Some(self.function(node, is_static)),
            CLASS => Some(self.class(node)),
            _ => Some(self.enumeration(node)),
        };
        self.reached(node.text_range().end());
        // Without a name, Godot's parser drops the member (a syntax error).
        let Some(member) = member else { return };
        self.p.tree[member].annotations.extend(annotations);
        self.p.apply_warning_ignores(member);

        let (kind, identifier) = match &self.p.tree[member].kind {
            Kind::Variable { a, .. } => (MemberKind::Variable, Some(a.identifier)),
            Kind::Constant(a) => (MemberKind::Constant, Some(a.identifier)),
            Kind::Signal { identifier, .. } => (MemberKind::Signal, Some(*identifier)),
            Kind::Function(f) => (MemberKind::Function, f.identifier),
            Kind::Class(c) => (MemberKind::Class, c.identifier),
            Kind::Enum { identifier, .. } => (MemberKind::Enum, *identifier),
            _ => return,
        };
        if let Some(identifier) = identifier {
            let name = self.p.tree.name_of(identifier);
            let existing = self.class_mut().get_member(&name).map(|m| m.kind);
            if let Some(existing) = existing {
                let message = format!(
                    "{} \"{}\" has the same name as a previously declared {}.",
                    capitalize(member_kind),
                    name,
                    member_type_name(existing)
                );
                self.p.push_error_at(message, identifier);
            } else {
                self.class_mut().add_member(Member {
                    kind,
                    node: member,
                    name,
                    enum_value: None,
                });
            }
        }
    }

    fn class(&mut self, node: &CNode) -> NodeId {
        let bounds = self.bounds(node);
        let n_class = self.add(Kind::Class(Box::default()));
        let start = self.ext(&child_token(node, CLASS_KW).unwrap());
        let previous_class = self.current_class;
        self.current_class = Some(n_class);
        self.p.tree.class_mut(n_class).outer = previous_class;
        if let Some(t) = name_after(node, Some(CLASS_KW)) {
            let id = self.identifier(&t);
            let name = t.text().to_string();
            let outer_fqcn = previous_class.map(|o| self.p.tree.class(o).fqcn.clone());
            let script_path = self.p.script_path.clone();
            let c = self.p.tree.class_mut(n_class);
            c.identifier = Some(id);
            c.fqcn = match outer_fqcn {
                Some(f) => format!("{}::{}", if f.is_empty() { script_path } else { f }, name),
                None => name,
            };
        }
        if let Some(extends) = child_node(node, EXTENDS) {
            self.extends(&extends);
        }
        if let Some(body) = child_node(node, CLASS_BODY) {
            let members: Vec<CNode> = body.children().collect();
            self.class_body(&members, vec![]);
        }
        self.base_may_be_lost();
        let end = bounds.end;
        self.set_ext(n_class, start, end);
        self.p.tree[n_class].span = bounds.span;
        self.current_class = previous_class;
        n_class
    }

    // ---- Members ----

    fn variable(&mut self, node: &CNode, is_static: bool, allow_property: bool) -> Option<NodeId> {
        let bounds = self.bounds(node);
        let start = self.ext(&child_token(node, VAR_KW)?);
        let ident = name_after(node, Some(VAR_KW))?;
        let identifier = self.identifier(&ident);
        let mut a = ParsedScript::new_assignable(identifier);
        a.infer_datatype = infers_type(node);
        let variable = self.add(Kind::Variable {
            a,
            property: PropertyStyle::None,
            setter: None,
            getter: None,
            setter_parameter: None,
            exported: false,
            onready: false,
            assignments: 0,
            is_static,
        });
        let ty = child_node(node, TYPE).and_then(|t| self.type_(&t, false));
        let initializer = self.expression_after_in(node, EQUAL, &bounds);
        if let Kind::Variable { a, assignments, .. } = &mut self.p.tree[variable].kind {
            a.datatype_specifier = ty;
            a.initializer = initializer;
            if initializer.is_some() {
                *assignments += 1;
            }
        }
        let end = match child_node(node, PROPERTY).filter(|_| allow_property) {
            Some(property) => {
                let style = self.property(variable, &property);
                if style == PropertyStyle::SetGet {
                    bounds.end_stmt
                } else {
                    bounds.end
                }
            }
            None => bounds.end_stmt,
        };
        self.set_ext(variable, start, end);
        self.p.tree[variable].span = bounds.span;
        Some(variable)
    }

    fn property(&mut self, variable: NodeId, property: &CNode) -> PropertyStyle {
        let accessors: Vec<CNode> = property
            .children()
            .filter(|n| matches!(n.kind(), SETTER | GETTER))
            .collect();
        let style = if accessors.first().is_some_and(|a| has_child_token(a, EQUAL)) {
            PropertyStyle::SetGet
        } else {
            PropertyStyle::Inline
        };
        if let Kind::Variable { property, .. } = &mut self.p.tree[variable].kind {
            *property = style;
        }
        let var_name = match &self.p.tree[variable].kind {
            Kind::Variable { a, .. } => self.p.tree.name_of(a.identifier),
            _ => String::new(),
        };
        let is_static = matches!(
            self.p.tree[variable].kind,
            Kind::Variable {
                is_static: true,
                ..
            }
        );
        for accessor in accessors {
            let is_setter = accessor.kind() == SETTER;
            if style == PropertyStyle::SetGet {
                let name = accessor
                    .children_with_tokens()
                    .filter_map(|e| e.into_token())
                    .filter(|t| t.kind() == IDENTIFIER)
                    .nth(1);
                if let Some(t) = name {
                    let id = self.identifier(&t);
                    if let Kind::Variable { setter, getter, .. } = &mut self.p.tree[variable].kind {
                        if is_setter {
                            *setter = Some(id);
                        } else {
                            *getter = Some(id);
                        }
                    }
                }
                continue;
            }
            let keyword = self.ext(&child_token(&accessor, IDENTIFIER).unwrap());
            let function = self.add(Kind::Function(Box::default()));
            let identifier = self.add(Kind::Identifier {
                name: format!(
                    "@{var_name}_{}",
                    if is_setter { "setter" } else { "getter" }
                ),
                source: IdentifierSource::Undefined,
                source_node: None,
                suite: None,
                source_function: None,
                usages: 0,
            });
            // The setter's name sits on "set"; the getter's on the token
            // before its body, as Godot allocates it after reading those.
            let id_ext = if is_setter {
                keyword
            } else {
                let colon = accessor
                    .children_with_tokens()
                    .filter_map(|e| e.into_token())
                    .filter(|t| t.kind() == COLON)
                    .last();
                colon.map_or(keyword, |c| self.ext(&c))
            };
            self.set_ext(identifier, id_ext, id_ext);
            self.p.tree[identifier].span = child_token(&accessor, IDENTIFIER).unwrap().text_range();
            {
                let f = self.p.tree.function_mut(function);
                f.identifier = Some(identifier);
                f.is_static = is_static;
                f.body_may_be_cut = accessor.may_be_cut();
            }
            let previous_function = self.current_function;
            self.current_function = Some(function);
            let body = self.add(Kind::Suite(Box::default()));
            let mut ok = true;
            if is_setter {
                ok = false;
                let param = accessor.descendants().find(|n| n.kind() == PARAM);
                if let Some(pt) = param.as_ref().and_then(|p| child_token(p, IDENTIFIER)) {
                    let parameter =
                        self.add(Kind::Parameter(ParsedScript::new_assignable(NodeId(0))));
                    let id = self.identifier(&pt);
                    let e = self.ext(&pt);
                    self.set_ext(parameter, e, e);
                    self.p.tree[parameter].span = pt.text_range();
                    if let Kind::Parameter(a) = &mut self.p.tree[parameter].kind {
                        a.identifier = id;
                    }
                    let name = pt.text().to_string();
                    let f = self.p.tree.function_mut(function);
                    f.parameters_indices.insert(name.clone(), 0);
                    f.parameters.push(parameter);
                    self.p.tree.suite_mut(body).add_local(Local {
                        kind: LocalKind::Parameter,
                        node: parameter,
                        name,
                        source_function: Some(function),
                        start_line: e.0,
                    });
                    if let Kind::Variable {
                        setter_parameter, ..
                    } = &mut self.p.tree[variable].kind
                    {
                        *setter_parameter = Some(id);
                    }
                    ok = true;
                }
            }
            if ok {
                let body = self.block_of(&accessor, Some(body), false);
                self.p.tree.function_mut(function).body = Some(body);
                if let Kind::Variable { setter, getter, .. } = &mut self.p.tree[variable].kind {
                    if is_setter {
                        *setter = Some(function);
                    } else {
                        *getter = Some(function);
                    }
                }
            }
            self.current_function = previous_function;
            let bounds = self.bounds(&accessor);
            self.set_ext(function, keyword, bounds.end);
            self.p.tree[function].span = bounds.span;
        }
        style
    }

    fn constant(&mut self, node: &CNode) -> Option<NodeId> {
        let bounds = self.bounds(node);
        let start = self.ext(&child_token(node, CONST_KW)?);
        let identifier = self.identifier(&name_after(node, Some(CONST_KW))?);
        let mut a = ParsedScript::new_assignable(identifier);
        a.infer_datatype = infers_type(node);
        let constant = self.add(Kind::Constant(a));
        let ty = child_node(node, TYPE).and_then(|t| self.type_(&t, false));
        let initializer = self.expression_after_in(node, EQUAL, &bounds);
        if let Kind::Constant(a) = &mut self.p.tree[constant].kind {
            a.datatype_specifier = ty;
            a.initializer = initializer;
        }
        let end = bounds.end_stmt;
        self.set_ext(constant, start, end);
        self.p.tree[constant].span = bounds.span;
        Some(constant)
    }

    fn parameter(&mut self, node: &CNode) -> Option<NodeId> {
        let bounds = self.bounds(node);
        let ident = node
            .children_with_tokens()
            .filter_map(|e| e.into_token())
            .find(|t| is_code(t) && t.kind() != PERIOD_PERIOD_PERIOD)
            .filter(|t| is_name(t.kind()))?;
        let start = self.ext(&ident);
        let identifier = self.identifier(&ident);
        let mut a = ParsedScript::new_assignable(identifier);
        a.infer_datatype = infers_type(node);
        let parameter = self.add(Kind::Parameter(a));
        let ty = child_node(node, TYPE).and_then(|t| self.type_(&t, false));
        let initializer = self.expression_after_in(node, EQUAL, &bounds);
        if let Kind::Parameter(a) = &mut self.p.tree[parameter].kind {
            a.datatype_specifier = ty;
            a.initializer = initializer;
        }
        let end = bounds.end;
        self.set_ext(parameter, start, end);
        self.p.tree[parameter].span = bounds.span;
        Some(parameter)
    }

    fn signal(&mut self, node: &CNode) -> Option<NodeId> {
        let bounds = self.bounds(node);
        let start = self.ext(&child_token(node, SIGNAL_KW)?);
        let identifier = self.identifier(&name_after(node, Some(SIGNAL_KW))?);
        let signal = self.add(Kind::Signal {
            identifier,
            parameters: vec![],
            parameters_indices: Default::default(),
            usages: 0,
        });
        if let Some(list) = child_node(node, PARAM_LIST) {
            for param in list.children().filter(|n| n.kind() == PARAM) {
                let parameter = self.parameter(&param);
                self.reached(param.text_range().end());
                let Some(parameter) = parameter else { continue };
                let name = match &self.p.tree[parameter].kind {
                    Kind::Parameter(a) => self.p.tree.name_of(a.identifier),
                    _ => unreachable!(),
                };
                let dup = matches!(&self.p.tree[signal].kind, Kind::Signal { parameters_indices, .. } if parameters_indices.contains_key(&name));
                if dup {
                    let at = self.bounds(&param).end;
                    self.error(
                        format!(
                            "Parameter with name \"{name}\" was already declared for this signal."
                        ),
                        (at.2, at.3 - 1, 0, 0),
                    );
                } else if let Kind::Signal {
                    parameters,
                    parameters_indices,
                    ..
                } = &mut self.p.tree[signal].kind
                {
                    parameters_indices.insert(name, parameters.len());
                    parameters.push(parameter);
                }
            }
        }
        let end = bounds.end_stmt;
        self.set_ext(signal, start, end);
        self.p.tree[signal].span = bounds.span;
        Some(signal)
    }

    fn enumeration(&mut self, node: &CNode) -> NodeId {
        let bounds = self.bounds(node);
        let start = self.ext(&child_token(node, ENUM_KW).unwrap());
        let enum_node = self.add(Kind::Enum {
            identifier: None,
            values: vec![],
        });
        let named = match name_after(node, Some(ENUM_KW)) {
            Some(t) => {
                let id = self.identifier(&t);
                if let Kind::Enum { identifier, .. } = &mut self.p.tree[enum_node].kind {
                    *identifier = Some(id);
                }
                true
            }
            None => false,
        };
        let mut elements: std::collections::HashMap<String, i32> = Default::default();
        for value in node.children().filter(|n| n.kind() == ENUM_VALUE) {
            let Some(t) = name_after(&value, None) else {
                continue;
            };
            let identifier = self.identifier(&t);
            self.reached(t.text_range().end());
            let name = t.text().to_string();
            let at = self.ext(&t);
            let line = at.0;
            if let Some(first) = elements.get(&name) {
                let first = *first;
                self.p.push_error_at(
                    format!("Name \"{name}\" was already in this enum (at line {first})."),
                    identifier,
                );
            } else if !named {
                let existing = self.class_mut().get_member(&name).map(|m| m.kind);
                if let Some(existing) = existing {
                    self.error(
                        format!(
                            "Name \"{name}\" is already used as a class {}.",
                            member_type_name(existing)
                        ),
                        at,
                    );
                }
            }
            elements.insert(name.clone(), line);
            let custom_value = first_expression(&value).map(|e| {
                let e = self.expression(&e);
                self.wrap_if(value.is_broken(), e)
            });
            let index = match &self.p.tree[enum_node].kind {
                Kind::Enum { values, .. } => values.len() as i32,
                _ => 0,
            };
            let item = EnumValue {
                identifier,
                custom_value,
                parent_enum: Some(enum_node),
                index,
                resolved: false,
                value: 0,
                line,
            };
            if let Kind::Enum { values, .. } = &mut self.p.tree[enum_node].kind {
                values.push(item.clone());
            }
            if !named {
                self.class_mut().add_member(Member {
                    kind: MemberKind::EnumValue,
                    node: identifier,
                    name,
                    enum_value: Some(item),
                });
            }
        }
        let end = bounds.end_stmt;
        self.set_ext(enum_node, start, end);
        self.p.tree[enum_node].span = bounds.span;
        enum_node
    }

    fn function(&mut self, node: &CNode, is_static: bool) -> NodeId {
        let bounds = self.bounds(node);
        let start = self.ext(&child_token(node, FUNC_KW).unwrap());
        let function = self.add(Kind::Function(Box::default()));
        self.p.tree.function_mut(function).is_static = is_static;
        let previous_function = self.current_function;
        self.current_function = Some(function);
        if let Some(name) = name_after(node, Some(FUNC_KW)) {
            let id = self.identifier(&name);
            self.p.tree.function_mut(function).identifier = Some(id);
        }

        let body = self.add(Kind::Suite(Box::default()));
        let previous_suite = self.current_suite;
        self.current_suite = Some(body);
        self.signature(function, body, node, "function");
        self.current_suite = previous_suite;

        match child_node(node, SUITE) {
            Some(suite) => {
                let body = self.block(&suite, Some(body), false);
                self.p.tree.function_mut(function).body = Some(body);
            }
            None => {
                // A bodyless function: Godot puts its empty body on the
                // token after the declaration.
                let next = node
                    .tokens_after()
                    .find(|x| is_godot_token(x) && x.kind() != NEWLINE);
                let e = match next {
                    // Godot's indent and dedent tokens are one column wide.
                    Some(t) if matches!(t.kind(), INDENT | DEDENT) => {
                        let (l, c, _, _) = self.ext(&t);
                        (l, c, l, c + 1)
                    }
                    Some(t) => self.ext(&t),
                    // At the end of the file: Godot's end-of-file token.
                    None => (self.eof.1, 1, self.eof.1, 1),
                };
                self.set_ext(body, e, e);
                self.p.tree[body].span = TextRange::empty(bounds.span.end());
                self.p.tree.function_mut(function).body = Some(body);
            }
        }
        self.current_function = previous_function;
        let end = bounds.end;
        self.set_ext(function, start, end);
        self.p.tree[function].span = bounds.span;
        function
    }

    fn signature(&mut self, function: NodeId, body: NodeId, node: &CNode, ty: &str) {
        if let Some(list) = child_node(node, PARAM_LIST) {
            for param in list.children().filter(|n| n.kind() == PARAM) {
                let is_rest = has_child_token(&param, PERIOD_PERIOD_PERIOD);
                let parameter = self.parameter(&param);
                self.reached(param.text_range().end());
                let Some(parameter) = parameter else { continue };
                let name = match &self.p.tree[parameter].kind {
                    Kind::Parameter(a) => self.p.tree.name_of(a.identifier),
                    _ => unreachable!(),
                };
                if self
                    .p
                    .tree
                    .function(function)
                    .parameters_indices
                    .contains_key(&name)
                {
                    let at = self.bounds(&param).end;
                    self.error(
                        format!(
                            "Parameter with name \"{name}\" was already declared for this {ty}."
                        ),
                        (at.2, at.3 - 1, 0, 0),
                    );
                } else {
                    if is_rest {
                        self.p.tree.function_mut(function).rest_parameter = Some(parameter);
                    } else {
                        let f = self.p.tree.function_mut(function);
                        f.parameters_indices
                            .insert(name.clone(), f.parameters.len());
                        f.parameters.push(parameter);
                    }
                    let line = self.p.tree[parameter].start_line;
                    let source_function = self.current_function;
                    self.p.tree.suite_mut(body).add_local(Local {
                        kind: LocalKind::Parameter,
                        node: parameter,
                        name,
                        source_function,
                        start_line: line,
                    });
                }
            }
        }
        self.p.tree.function_mut(function).broken_signature = node.is_broken();
        self.p.tree.function_mut(function).body_may_be_cut = node.may_be_cut();
        if let Some(rt) = child_node(node, RETURN_TYPE).and_then(|r| child_node(&r, TYPE)) {
            let t = self.type_(&rt, true);
            self.p.tree.function_mut(function).return_type = t;
        }
        let f = self.p.tree.function(function);
        if f.source_lambda.is_none()
            && f.identifier
                .is_some_and(|i| self.p.tree.name_of(i) == "_static_init")
        {
            self.class_mut().has_static_data = true;
        }
    }

    fn annotation(&mut self, node: &CNode) -> NodeId {
        let bounds = self.bounds(node);
        let t = child_token(node, ANNOTATION).unwrap();
        let start = self.ext(&t);
        let annotation = self.add(Kind::Annotation {
            name: t.text().to_string(),
            arguments: vec![],
        });
        let mut arguments = vec![];
        if let Some(args) = child_node(node, ANNOTATION_ARGS) {
            for e in expressions(&args) {
                let e = self.expression(&e);
                arguments.push(self.wrap_if(node.is_broken(), e));
            }
        }
        // `validate_annotation_arguments()`, at the last token read.
        if !node.is_broken()
            && let Some((name, count, defaults, vararg, _)) = annotation_info(t.text())
        {
            let given = arguments.len();
            let message = if !vararg && given > *count {
                Some(format!(
                    "Annotation \"{name}\" requires at most {count} arguments, but {given} were given."
                ))
            } else if given < count - defaults {
                Some(format!(
                    "Annotation \"{name}\" requires at least {} arguments, but {given} were given.",
                    count - defaults
                ))
            } else {
                None
            };
            if let Some(message) = message {
                self.error(message, bounds.end);
            }
        }
        if let Kind::Annotation { arguments: a, .. } = &mut self.p.tree[annotation].kind {
            *a = arguments;
        }
        let end = bounds.end_stmt;
        self.set_ext(annotation, start, end);
        self.p.tree[annotation].span = bounds.span;
        self.reached(node.text_range().end());
        annotation
    }

    // ---- Statements ----

    fn block(&mut self, node: &CNode, existing: Option<NodeId>, for_lambda: bool) -> NodeId {
        let bounds = self.bounds(node);
        let suite = existing.unwrap_or_else(|| self.add(Kind::Suite(Box::default())));
        let parent = self.current_suite;
        let parent_in_loop = parent.is_some_and(|p| self.p.tree.suite(p).is_in_loop);
        {
            let cf = self.current_function;
            let s = self.p.tree.suite_mut(suite);
            s.parent_block = parent;
            s.parent_function = cf;
            if !for_lambda && parent_in_loop {
                s.is_in_loop = true;
            }
        }
        self.current_suite = Some(suite);
        let (mut start, mut end) = (bounds.start, bounds.end);
        if bounds.span.is_empty() {
            // An empty block (`func(): pass` missing its body is an analyzer
            // error): Godot puts it on the token that follows.
            if let Some(t) = node.tokens_after().find(is_code) {
                (start, end) = (self.ext(&t), self.ext(&t));
            }
        }
        self.set_ext(suite, start, end);
        self.p.tree[suite].span = bounds.span;
        for child in node.children() {
            let statement = self.statement(&child);
            self.reached(child.text_range().end());
            let Some(statement) = statement else {
                continue;
            };
            self.suite().statements.push(statement);
            let declared = match &self.p.tree[statement].kind {
                Kind::Variable { a, .. } => Some((LocalKind::Variable, a.identifier)),
                Kind::Constant(a) => Some((LocalKind::Constant, a.identifier)),
                _ => None,
            };
            if let Some((kind, identifier)) = declared {
                let name = self.p.tree.name_of(identifier);
                if let Some(local) = self.get_local(self.current_suite, &name) {
                    let what = if kind == LocalKind::Constant {
                        if local.kind == LocalKind::Constant {
                            "constant"
                        } else {
                            "variable"
                        }
                    } else {
                        local_kind_name(local.kind)
                    };
                    self.p.push_error_at(
                        format!(
                            "There is already a {what} named \"{name}\" declared in this scope."
                        ),
                        identifier,
                    );
                }
                let line = self.p.tree[statement].start_line;
                let source_function = self.current_function;
                self.suite().add_local(Local {
                    kind,
                    node: statement,
                    name,
                    source_function,
                    start_line: line,
                });
            }
        }
        self.current_suite = self.p.tree.suite(suite).parent_block;
        suite
    }

    fn statement(&mut self, node: &CNode) -> Option<NodeId> {
        let unreachable = {
            let s = self.suite();
            s.has_return && !s.has_unreachable_code
        };
        if node.kind() == ANNOTATION_NODE {
            let annotation = self.annotation(node);
            let name = self.annotation_name(annotation);
            if name == "@warning_ignore_start" || name == "@warning_ignore_restore" {
                self.p.warning_ignore_region(annotation);
            } else if !annotation_applies_to(&name, AT_STANDALONE) {
                self.pending_annotations.push(annotation);
            }
            return None;
        }
        let mut annotations = std::mem::take(&mut self.pending_annotations);
        for a in node.children().filter(|n| n.kind() == ANNOTATION_NODE) {
            annotations.push(self.annotation(&a));
        }
        let keyword = |kind| {
            node.children_with_tokens()
                .filter_map(|e| e.into_token())
                .find(|t| t.kind() == kind)
        };
        let result = match node.kind() {
            PASS_STMT | BREAK_STMT | CONTINUE_STMT | BREAKPOINT_STMT => {
                let (kind, kw) = match node.kind() {
                    PASS_STMT => (Kind::Pass, PASS_KW),
                    BREAK_STMT => (Kind::Break, BREAK_KW),
                    CONTINUE_STMT => (Kind::Continue, CONTINUE_KW),
                    _ => (Kind::Breakpoint, BREAKPOINT_KW),
                };
                if node.kind() == CONTINUE_STMT {
                    self.suite().has_continue = true;
                }
                let r = self.add(kind);
                let e = self.ext(&keyword(kw).unwrap());
                self.set_ext(r, e, e);
                self.p.tree[r].span = self.bounds(node).span;
                Some(r)
            }
            // Without a name (a syntax error), what is in the declaration.
            VAR => self
                .variable(node, false, false)
                .or_else(|| Some(self.error_expression(node))),
            CONST => self
                .constant(node)
                .or_else(|| Some(self.error_expression(node))),
            IF_STMT => Some(self.if_statement(node)),
            FOR_STMT => Some(self.for_statement(node)),
            WHILE_STMT => Some(self.while_statement(node)),
            MATCH_STMT => Some(self.match_statement(node)),
            RETURN_STMT => {
                let start = self.ext(&keyword(RETURN_KW).unwrap());
                let n_return = self.add(Kind::Return {
                    value: None,
                    void_return: false,
                });
                let bounds = self.bounds(node);
                let value = self.first_expression_in(node, &bounds);
                if let Kind::Return { value: v, .. } = &mut self.p.tree[n_return].kind {
                    *v = value;
                }
                let end = bounds.end_stmt;
                self.set_ext(n_return, start, end);
                self.p.tree[n_return].span = bounds.span;
                self.suite().has_return = true;
                Some(n_return)
            }
            ASSERT_STMT => {
                let start = self.ext(&keyword(ASSERT_KW).unwrap());
                let assert = self.add(Kind::Assert {
                    condition: None,
                    message: None,
                });
                let exprs = child_node(node, ARG_LIST)
                    .map(|a| expressions(&a))
                    .unwrap_or_default();
                let broken = node.is_broken();
                let condition = exprs.first().map(|e| {
                    let e = self.expression(e);
                    self.wrap_if(broken, e)
                });
                let message = exprs.get(1).map(|e| {
                    let e = self.expression(e);
                    self.wrap_if(broken, e)
                });
                self.p.tree[assert].kind = Kind::Assert { condition, message };
                let bounds = self.bounds(node);
                let end = bounds.end_stmt;
                self.set_ext(assert, start, end);
                self.p.tree[assert].span = bounds.span;
                Some(assert)
            }
            EXPR_STMT => {
                let e = self.expression(&first_expression(node)?);
                let e = self.wrap_if(node.is_broken(), e);
                self.reached(node.text_range().end());
                match &self.p.tree[e].kind {
                    Kind::Assignment { .. }
                    | Kind::Await { .. }
                    | Kind::Call { .. }
                    | Kind::Error { .. } => {}
                    Kind::Preload { .. } => self.p.push_warning(e, "RETURN_VALUE_DISCARDED", vec!["preload".into()]),
                    Kind::Lambda { .. } => self.p.push_error_at("Standalone lambdas cannot be accessed. Consider assigning it to a variable.", e),
                    Kind::Literal { value } => {
                        let code = if matches!(value, Variant::String(_)) {
                            crate::script::STANDALONE_STRING
                        } else {
                            "STANDALONE_EXPRESSION"
                        };
                        self.p.push_warning(e, code, vec![]);
                    }
                    Kind::TernaryOp { .. } => self.p.push_warning(e, "STANDALONE_TERNARY", vec![]),
                    _ => self.p.push_warning(e, "STANDALONE_EXPRESSION", vec![]),
                }
                Some(e)
            }
            _ => None,
        };
        if let Some(r) = result {
            self.p.tree[r].annotations.extend(annotations);
            self.p.apply_warning_ignores(r);
            if unreachable {
                self.suite().has_unreachable_code = true;
                if self.current_function.is_some() {
                    let name = self
                        .function_name(self.current_function)
                        .unwrap_or_else(|| "<anonymous lambda>".into());
                    self.p.push_warning(r, "UNREACHABLE_CODE", vec![name]);
                }
            }
        }
        result
    }

    fn if_statement(&mut self, node: &CNode) -> NodeId {
        let kw = child_token(node, IF_KW).unwrap();
        let clauses: Vec<CNode> = node
            .children()
            .filter(|n| matches!(n.kind(), ELIF_CLAUSE | ELSE_CLAUSE))
            .collect();
        self.if_chain(&kw, node, &clauses)
    }

    /// An `if` or `elif` with the clauses after it: Godot nests each `elif`
    /// in the `else` block of the one before.
    fn if_chain(&mut self, kw: &CToken, node: &CNode, rest: &[CNode]) -> NodeId {
        let start = self.ext(kw);
        let n_if = self.add(Kind::If {
            condition: None,
            true_block: None,
            false_block: None,
        });
        let bounds = self.bounds(node);
        let condition = self.first_expression_in(node, &bounds);
        let true_block = self.block_of(node, None, false);
        self.p.tree.suite_mut(true_block).parent_if = Some(n_if);
        if self.p.tree.suite(true_block).has_continue {
            self.suite().has_continue = true;
        }
        let mut false_block = None;
        if let Some(next) = rest.first() {
            if next.kind() == ELIF_CLAUSE {
                let elif_kw = child_token(next, ELIF_KW).unwrap();
                let else_block = self.add(Kind::Suite(Box::default()));
                {
                    let (cf, cs) = (self.current_function, self.current_suite);
                    let s = self.p.tree.suite_mut(else_block);
                    s.parent_function = cf;
                    s.parent_block = cs;
                }
                let previous_suite = self.current_suite;
                self.current_suite = Some(else_block);
                let elif = self.if_chain(&elif_kw, next, &rest[1..]);
                self.p.tree.suite_mut(else_block).statements.push(elif);
                let (s, e) = (self.ext(&elif_kw), self.start_of(elif));
                self.set_ext(else_block, s, e);
                self.p.tree[else_block].span = self.p.tree[elif].span;
                false_block = Some(else_block);
                self.current_suite = previous_suite;
            } else {
                false_block = Some(self.block_of(next, None, false));
            }
        }
        self.p.tree[n_if].kind = Kind::If {
            condition,
            true_block: Some(true_block),
            false_block,
        };
        let last = self.bounds(rest.last().unwrap_or(node));
        let end = last.end;
        self.set_ext(n_if, start, end);
        self.p.tree[n_if].span = TextRange::new(kw.text_range().start(), last.span.end());
        if let Some(fb) = false_block {
            if self.p.tree.suite(fb).has_return && self.p.tree.suite(true_block).has_return {
                self.suite().has_return = true;
            }
            if self.p.tree.suite(fb).has_continue {
                self.suite().has_continue = true;
            }
        }
        n_if
    }

    fn for_statement(&mut self, node: &CNode) -> NodeId {
        let bounds = self.bounds(node);
        let start = self.ext(&child_token(node, FOR_KW).unwrap());
        let n_for = self.add(Kind::For {
            variable: None,
            datatype_specifier: None,
            list: None,
            loop_body: None,
        });
        let variable = name_after(node, Some(FOR_KW)).map(|t| self.identifier(&t));
        let datatype_specifier = child_node(node, TYPE).and_then(|t| self.type_(&t, false));
        let list = self.expression_after_in(node, IN_KW, &bounds);
        // Godot checks the variable's name once it reaches the block.
        let block_start =
            child_node(node, SUITE).map_or(node.text_range().end(), |b| b.text_range().start());
        self.reached(block_start);
        let suite = self.add(Kind::Suite(Box::default()));
        if let Some(v) = variable {
            let name = self.p.tree.name_of(v);
            if let Some(local) = self.get_local(self.current_suite, &name) {
                self.p.push_error_at(
                    format!(
                        "There is already a {} named \"{}\" declared in this scope.",
                        local_kind_name(local.kind),
                        name
                    ),
                    v,
                );
            }
            let line = self.p.tree[v].start_line;
            let source_function = self.current_function;
            self.p.tree.suite_mut(suite).add_local(Local {
                kind: LocalKind::ForVariable,
                node: v,
                name,
                source_function,
                start_line: line,
            });
        }
        self.p.tree.suite_mut(suite).is_in_loop = true;
        let loop_body = self.block_of(node, Some(suite), false);
        self.p.tree[n_for].kind = Kind::For {
            variable,
            datatype_specifier,
            list,
            loop_body: Some(loop_body),
        };
        let end = bounds.end;
        self.set_ext(n_for, start, end);
        self.p.tree[n_for].span = bounds.span;
        n_for
    }

    fn while_statement(&mut self, node: &CNode) -> NodeId {
        let bounds = self.bounds(node);
        let start = self.ext(&child_token(node, WHILE_KW).unwrap());
        let n_while = self.add(Kind::While {
            condition: None,
            loop_body: None,
        });
        let condition = self.first_expression_in(node, &bounds);
        let suite = self.add(Kind::Suite(Box::default()));
        self.p.tree.suite_mut(suite).is_in_loop = true;
        let loop_body = self.block_of(node, Some(suite), false);
        self.p.tree[n_while].kind = Kind::While {
            condition,
            loop_body: Some(loop_body),
        };
        let end = bounds.end;
        self.set_ext(n_while, start, end);
        self.p.tree[n_while].span = bounds.span;
        n_while
    }

    fn match_statement(&mut self, node: &CNode) -> NodeId {
        let bounds = self.bounds(node);
        let start = self.ext(&child_token(node, MATCH_KW).unwrap());
        let match_node = self.add(Kind::Match {
            test: None,
            branches: vec![],
        });
        let test = self.first_expression_in(node, &bounds);
        self.p.tree[match_node].kind = Kind::Match {
            test,
            branches: vec![],
        };
        let mut all_have_return = true;
        let mut have_wildcard = false;
        for branch_node in node.children().filter(|n| n.kind() == MATCH_BRANCH) {
            let mut annotations = vec![];
            for a in branch_node
                .children()
                .filter(|n| n.kind() == ANNOTATION_NODE)
            {
                annotations.push(self.annotation(&a));
            }
            let branch = self.match_branch(&branch_node);
            self.p.tree[branch].annotations.append(&mut annotations);
            self.p.apply_warning_ignores(branch);
            let (patterns, has_wc, block) = match &self.p.tree[branch].kind {
                Kind::MatchBranch {
                    patterns,
                    has_wildcard,
                    block,
                    ..
                } => (patterns.clone(), *has_wildcard, *block),
                _ => unreachable!(),
            };
            if have_wildcard && !patterns.is_empty() {
                self.p
                    .push_warning(patterns[0], "UNREACHABLE_PATTERN", vec![]);
            }
            have_wildcard = have_wildcard || has_wc;
            all_have_return =
                all_have_return && block.is_some_and(|b| self.p.tree.suite(b).has_return);
            if let Kind::Match { branches, .. } = &mut self.p.tree[match_node].kind {
                branches.push(branch);
            }
        }
        let end = bounds.end;
        self.set_ext(match_node, start, end);
        self.p.tree[match_node].span = bounds.span;
        if all_have_return && have_wildcard {
            self.suite().has_return = true;
        }
        match_node
    }

    fn pattern_binds(&self, pattern: NodeId) -> Vec<(String, NodeId)> {
        match &self.p.tree[pattern].kind {
            Kind::Pattern { binds, .. } => binds.clone(),
            _ => vec![],
        }
    }

    fn add_binds(&mut self, suite: NodeId, pattern: Option<NodeId>) {
        let Some(p) = pattern else { return };
        for (name, id) in self.pattern_binds(p) {
            let line = self.p.tree[id].start_line;
            let sf = self.current_function;
            self.p.tree.suite_mut(suite).add_local(Local {
                kind: LocalKind::PatternBind,
                node: id,
                name,
                source_function: sf,
                start_line: line,
            });
        }
    }

    fn match_branch(&mut self, node: &CNode) -> NodeId {
        let bounds = self.bounds(node);
        let start = self.first_ext_after_annotations(node);
        let branch = self.add(Kind::MatchBranch {
            patterns: vec![],
            block: None,
            has_wildcard: false,
            guard_body: None,
        });
        let mut patterns = vec![];
        let mut has_wildcard = false;
        for p in node.children().filter(|n| is_pattern(n.kind())) {
            if let Some(pattern) = self.pattern(&p, None) {
                if matches!(
                    self.p.tree[pattern].kind,
                    Kind::Pattern {
                        kind: PatternKind::Bind | PatternKind::Wildcard,
                        ..
                    }
                ) {
                    has_wildcard = true;
                }
                patterns.push(pattern);
            }
        }
        if node.is_broken() {
            // A branch a syntax error breaks (`match :` read as a pattern
            // followed by no block): its patterns' values are unknown.
            for p in &patterns {
                if let Kind::Pattern {
                    kind: kind @ (PatternKind::Literal | PatternKind::Expression),
                    node: Some(e),
                    ..
                } = &self.p.tree[*p].kind
                {
                    let (kind, e) = (*kind, *e);
                    let wrapped = self.wrap_if(true, e);
                    if let Kind::Pattern { kind: k, node, .. } = &mut self.p.tree[*p].kind {
                        *k = if wrapped == e {
                            kind
                        } else {
                            PatternKind::Expression
                        };
                        *node = Some(wrapped);
                    }
                }
            }
        }
        let mut guard_body = None;
        if let Some(guard) = child_node(node, PATTERN_GUARD) {
            let gb = self.add(Kind::Suite(Box::default()));
            self.add_binds(gb, patterns.first().copied());
            let parent_block = self.current_suite;
            self.p.tree.suite_mut(gb).parent_block = parent_block;
            self.current_suite = Some(gb);
            let guard_bounds = self.bounds(&guard);
            if let Some(g) = self.first_expression_in(&guard, &guard_bounds) {
                self.p.tree.suite_mut(gb).statements.push(g);
            }
            self.current_suite = parent_block;
            let bounds = self.bounds(&guard);
            let (s, e) = (self.ext(&child_token(&guard, WHEN_KW).unwrap()), bounds.end);
            self.set_ext(gb, s, e);
            self.p.tree[gb].span = bounds.span;
            has_wildcard = false;
            guard_body = Some(gb);
        }
        let suite = self.add(Kind::Suite(Box::default()));
        self.add_binds(suite, patterns.first().copied());
        let block = self.block_of(node, Some(suite), false);
        self.p.tree[branch].kind = Kind::MatchBranch {
            patterns,
            block: Some(block),
            has_wildcard,
            guard_body,
        };
        let end = bounds.end;
        self.set_ext(branch, start, end);
        self.p.tree[branch].span = bounds.span;
        branch
    }

    fn new_pattern(&mut self, kind: PatternKind) -> NodeId {
        self.add(Kind::Pattern {
            kind,
            node: None,
            array: vec![],
            dictionary: vec![],
            binds: vec![],
        })
    }

    fn pattern(&mut self, node: &CNode, root: Option<NodeId>) -> Option<NodeId> {
        let bounds = self.bounds(node);
        let pattern = self.new_pattern(PatternKind::Literal);
        let (start, end) = (bounds.start, bounds.end);
        self.set_ext(pattern, start, end);
        self.p.tree[pattern].span = bounds.span;
        let set_kind = |l: &mut Self, k: PatternKind| {
            if let Kind::Pattern { kind, .. } = &mut l.p.tree[pattern].kind {
                *kind = k;
            }
        };
        match node.kind() {
            BIND_PATTERN => {
                let Some(t) = name_after(node, Some(VAR_KW)) else {
                    // `var` without a name (a syntax error): unknown.
                    let error = self.missing_expression(&bounds);
                    if let Kind::Pattern { kind, node, .. } = &mut self.p.tree[pattern].kind {
                        *kind = PatternKind::Expression;
                        *node = Some(error);
                    }
                    return Some(pattern);
                };
                self.reached(t.text_range().end());
                let bind = self.identifier(&t);
                let name = t.text().to_string();
                if let Kind::Pattern { kind, node, .. } = &mut self.p.tree[pattern].kind {
                    *kind = PatternKind::Bind;
                    *node = Some(bind);
                }
                let root_pattern = root.unwrap_or(pattern);
                let at = self.ext(&t);
                if root.is_some()
                    && self
                        .pattern_binds(root_pattern)
                        .iter()
                        .any(|(n, _)| *n == name)
                {
                    self.error(
                        format!("Bind variable name \"{name}\" was already used in this pattern."),
                        at,
                    );
                    return None;
                }
                if let Some(local) = self.get_local(self.current_suite, &name) {
                    self.error(
                        format!(
                            "There's already a {} named \"{}\" in this scope.",
                            local_kind_name(local.kind),
                            name
                        ),
                        at,
                    );
                    return None;
                }
                if let Kind::Pattern { binds, .. } = &mut self.p.tree[root_pattern].kind {
                    binds.push((name, bind));
                }
            }
            WILDCARD_PATTERN => set_kind(self, PatternKind::Wildcard),
            REST_PATTERN => set_kind(self, PatternKind::Rest),
            ARRAY_PATTERN => {
                set_kind(self, PatternKind::Array);
                for sub in node.children().filter(|n| is_pattern(n.kind())) {
                    if let Some(s) = self.pattern(&sub, Some(root.unwrap_or(pattern)))
                        && let Kind::Pattern { array, .. } = &mut self.p.tree[pattern].kind
                    {
                        array.push(s);
                    }
                }
            }
            DICT_PATTERN => {
                set_kind(self, PatternKind::Dictionary);
                for entry in node.children() {
                    let pair = match entry.kind() {
                        REST_PATTERN => {
                            let sub = self.new_pattern(PatternKind::Rest);
                            let bounds = self.bounds(&entry);
                            self.set_ext(sub, bounds.start, bounds.start);
                            self.p.tree[sub].span = bounds.span;
                            (None, Some(sub))
                        }
                        DICT_PATTERN_ENTRY => {
                            if let Some(rest) = child_node(&entry, REST_PATTERN)
                                .filter(|_| first_expression(&entry).is_none())
                            {
                                let sub = self.new_pattern(PatternKind::Rest);
                                let bounds = self.bounds(&rest);
                                self.set_ext(sub, bounds.start, bounds.start);
                                self.p.tree[sub].span = bounds.span;
                                (None, Some(sub))
                            } else {
                                let key = first_expression(&entry).map(|e| {
                                    let e = self.expression(&e);
                                    self.wrap_if(node.is_broken(), e)
                                });
                                let value = entry.children().find(|n| is_pattern(n.kind()));
                                let value = value
                                    .and_then(|v| self.pattern(&v, Some(root.unwrap_or(pattern))));
                                (key, value)
                            }
                        }
                        _ => continue,
                    };
                    if let Kind::Pattern { dictionary, .. } = &mut self.p.tree[pattern].kind {
                        dictionary.push(pair);
                    }
                }
            }
            _ => {
                let expression = match first_expression(node) {
                    Some(e) => {
                        let e = self.expression(&e);
                        self.wrap_if(node.is_broken(), e)
                    }
                    None => self.missing_expression(&bounds),
                };
                let kind = if matches!(self.p.tree[expression].kind, Kind::Literal { .. }) {
                    PatternKind::Literal
                } else {
                    PatternKind::Expression
                };
                if let Kind::Pattern { kind: k, node, .. } = &mut self.p.tree[pattern].kind {
                    *k = kind;
                    *node = Some(expression);
                }
            }
        }
        Some(pattern)
    }

    // ---- Expressions ----

    fn expression(&mut self, node: &CNode) -> NodeId {
        if node.is_broken() || !well_formed(node) {
            return self.error_expression(node);
        }
        let first_token = || {
            node.children_with_tokens()
                .filter_map(|e| e.into_token())
                .find(is_code)
        };
        // Names, parentheses and lambdas don't need theirs.
        let Bounds {
            start, end, span, ..
        } = if matches!(node.kind(), NAME_REF | PAREN_EXPR | LAMBDA) {
            Bounds::default()
        } else {
            self.bounds(node)
        };
        match node.kind() {
            LITERAL => {
                let t = first_token().unwrap();
                let value = match t.kind() {
                    INT => number_value(t.text(), false),
                    FLOAT => number_value(t.text(), true),
                    STRING => Variant::String(string_value(&t)),
                    STRING_NAME => Variant::StringName(string_value(&t)),
                    NODE_PATH => Variant::NodePath(string_value(&t)),
                    TRUE_KW => Variant::Bool(true),
                    FALSE_KW => Variant::Bool(false),
                    CONST_PI => Variant::Float(std::f64::consts::PI),
                    CONST_TAU => Variant::Float(std::f64::consts::TAU),
                    CONST_INF => Variant::Float(f64::INFINITY),
                    CONST_NAN => Variant::Float(f64::NAN),
                    _ => Variant::Nil,
                };
                let literal = self.add(Kind::Literal { value });
                self.set_ext(literal, start, end);
                self.p.tree[literal].span = span;
                literal
            }
            NAME_REF => {
                let id = self.identifier_ref(&first_token().unwrap());
                self.unless_lost(id)
            }
            SELF_EXPR => {
                let s = self.add(Kind::SelfNode {
                    current_class: self.current_class,
                });
                self.set_ext(s, start, end);
                self.p.tree[s].span = span;
                // Past the first syntax error, `self` may be in another
                // class than meant.
                let moved = self.f.after_first_error(span.start());
                self.wrap_if(moved, s)
            }
            PAREN_EXPR => self.expression(&first_expression(node).unwrap()),
            UNARY_EXPR => {
                let op = first_token().unwrap();
                let operation = self.add(Kind::UnaryOp {
                    operation: UnaryOp::Positive,
                    operand: None,
                });
                let op = match op.kind() {
                    MINUS => UnaryOp::Negative,
                    PLUS => UnaryOp::Positive,
                    TILDE => UnaryOp::Complement,
                    _ => UnaryOp::LogicNot,
                };
                let operand = first_expression(node).map(|e| self.expression(&e));
                self.p.tree[operation].kind = Kind::UnaryOp {
                    operation: op,
                    operand,
                };
                self.set_ext(operation, start, end);
                self.p.tree[operation].span = span;
                operation
            }
            BINARY_EXPR => {
                let exprs = expressions(node);
                let left = self.expression(&exprs[0]);
                let left_start = self.start_of(left);
                let ops: Vec<SyntaxKind> = node
                    .children_with_tokens()
                    .filter_map(|e| e.into_token())
                    .filter(is_code)
                    .map(|t| t.kind())
                    .collect();
                let not_in = ops.contains(&NOT_KW) && ops.contains(&IN_KW);
                let not_node = not_in.then(|| {
                    self.add(Kind::UnaryOp {
                        operation: UnaryOp::LogicNot,
                        operand: None,
                    })
                });
                let operation = self.add(Kind::BinaryOp {
                    operation: BinaryOp::Addition,
                    left: Some(left),
                    right: None,
                });
                let right = exprs.get(1).map(|e| self.expression(e));
                let kind = match *ops.iter().find(|k| **k != NOT_KW).unwrap() {
                    PLUS => BinaryOp::Addition,
                    MINUS => BinaryOp::Subtraction,
                    STAR => BinaryOp::Multiplication,
                    SLASH => BinaryOp::Division,
                    PERCENT => BinaryOp::Modulo,
                    STAR_STAR => BinaryOp::Power,
                    LESS_LESS => BinaryOp::BitLeftShift,
                    GREATER_GREATER => BinaryOp::BitRightShift,
                    AMPERSAND => BinaryOp::BitAnd,
                    PIPE => BinaryOp::BitOr,
                    CARET => BinaryOp::BitXor,
                    AND_KW | AMPERSAND_AMPERSAND => BinaryOp::LogicAnd,
                    OR_KW | PIPE_PIPE => BinaryOp::LogicOr,
                    IN_KW => BinaryOp::ContentTest,
                    EQUAL_EQUAL => BinaryOp::CompEqual,
                    BANG_EQUAL => BinaryOp::CompNotEqual,
                    LESS => BinaryOp::CompLess,
                    LESS_EQUAL => BinaryOp::CompLessEqual,
                    GREATER => BinaryOp::CompGreater,
                    _ => BinaryOp::CompGreaterEqual,
                };
                self.p.tree[operation].kind = Kind::BinaryOp {
                    operation: kind,
                    left: Some(left),
                    right,
                };
                self.set_ext(operation, left_start, end);
                self.p.tree[operation].span = span;
                match not_node {
                    Some(n) => {
                        self.p.tree[n].kind = Kind::UnaryOp {
                            operation: UnaryOp::LogicNot,
                            operand: Some(operation),
                        };
                        self.set_ext(n, left_start, end);
                        self.p.tree[n].span = span;
                        n
                    }
                    None => operation,
                }
            }
            TERNARY_EXPR => {
                let exprs = expressions(node);
                let true_expr = self.expression(&exprs[0]);
                let s = self.start_of(true_expr);
                let operation = self.add(Kind::TernaryOp {
                    condition: None,
                    true_expr: Some(true_expr),
                    false_expr: None,
                });
                let condition = exprs.get(1).map(|e| self.expression(e));
                let false_expr = exprs.get(2).map(|e| self.expression(e));
                self.p.tree[operation].kind = Kind::TernaryOp {
                    condition,
                    true_expr: Some(true_expr),
                    false_expr,
                };
                self.set_ext(operation, s, end);
                self.p.tree[operation].span = span;
                operation
            }
            ASSIGNMENT => {
                let exprs = expressions(node);
                let assignee = self.expression(&exprs[0]);
                if let Kind::Identifier {
                    source,
                    source_node: Some(n),
                    ..
                } = &self.p.tree[assignee].kind
                    && *source != IdentifierSource::Undefined
                {
                    let n = *n;
                    self.add_usage(n, -1);
                }
                let op = node
                    .children_with_tokens()
                    .filter_map(|e| e.into_token())
                    .find(is_code)
                    .unwrap();
                let operation = match op.kind() {
                    PLUS_EQUAL => AssignOp::Addition,
                    MINUS_EQUAL => AssignOp::Subtraction,
                    STAR_EQUAL => AssignOp::Multiplication,
                    STAR_STAR_EQUAL => AssignOp::Power,
                    SLASH_EQUAL => AssignOp::Division,
                    PERCENT_EQUAL => AssignOp::Modulo,
                    LESS_LESS_EQUAL => AssignOp::BitShiftLeft,
                    GREATER_GREATER_EQUAL => AssignOp::BitShiftRight,
                    AMPERSAND_EQUAL => AssignOp::BitAnd,
                    PIPE_EQUAL => AssignOp::BitOr,
                    CARET_EQUAL => AssignOp::BitXor,
                    _ => AssignOp::None,
                };
                let s = self.start_of(assignee);
                let assignment = self.add(Kind::Assignment {
                    operation,
                    assignee: Some(assignee),
                    assigned_value: None,
                    use_conversion_assign: false,
                });
                let value = exprs.get(1).map(|e| self.expression(e));
                if let Kind::Assignment { assigned_value, .. } = &mut self.p.tree[assignment].kind {
                    *assigned_value = value;
                }
                self.set_ext(assignment, s, end);
                self.p.tree[assignment].span = span;
                assignment
            }
            AWAIT_EXPR => {
                let await_node = self.add(Kind::Await { to_await: None });
                let element = first_expression(node).map(|e| self.expression(&e));
                self.p.tree[await_node].kind = Kind::Await { to_await: element };
                self.set_ext(await_node, start, end);
                self.p.tree[await_node].span = span;
                if let Some(f) = self.current_function {
                    self.p.tree.function_mut(f).is_coroutine = true;
                }
                await_node
            }
            ARRAY => {
                let array = self.add(Kind::Array { elements: vec![] });
                let elements = expressions(node)
                    .iter()
                    .map(|e| self.expression(e))
                    .collect();
                self.p.tree[array].kind = Kind::Array { elements };
                self.set_ext(array, start, end);
                self.p.tree[array].span = span;
                array
            }
            DICT => {
                let dictionary = self.add(Kind::Dictionary {
                    elements: vec![],
                    lua_style: false,
                });
                let entries: Vec<CNode> =
                    node.children().filter(|n| n.kind() == DICT_ENTRY).collect();
                let lua_style = entries.first().is_some_and(|e| has_child_token(e, EQUAL));
                let mut elements = vec![];
                for entry in entries {
                    let exprs = expressions(&entry);
                    // A Lua-style key is a name, not a reference: never lost.
                    let key = exprs.first().map(|e| match e.tokens().next() {
                        Some(t) if lua_style && e.kind() == NAME_REF && !e.is_broken() => {
                            self.identifier_ref(&t)
                        }
                        _ => self.expression(e),
                    });
                    if lua_style && let Some(k) = key {
                        self.p.tree[k].is_constant = true;
                        let v = match &self.p.tree[k].kind {
                            Kind::Identifier { name, .. } => {
                                Some(Variant::StringName(name.clone()))
                            }
                            Kind::Literal { value } => Some(Variant::StringName(
                                value.as_str().unwrap_or_default().to_string(),
                            )),
                            _ => None,
                        };
                        if let Some(v) = v {
                            self.p.tree[k].reduced_value = v;
                        }
                    }
                    let value = exprs.get(1).map(|e| self.expression(e));
                    elements.push((key, value));
                }
                self.p.tree[dictionary].kind = Kind::Dictionary {
                    elements,
                    lua_style,
                };
                self.set_ext(dictionary, start, end);
                self.p.tree[dictionary].span = span;
                dictionary
            }
            ATTRIBUTE => {
                let base = self.expression(&first_expression(node).unwrap());
                let s = self.start_of(base);
                let attribute = self.add(Kind::Subscript {
                    base: Some(base),
                    index: None,
                    is_attribute: true,
                });
                let name = node
                    .children_with_tokens()
                    .filter_map(|e| e.into_token())
                    .filter(is_code)
                    .last()
                    .unwrap();
                let id = self.identifier(&name);
                self.p.tree[attribute].kind = Kind::Subscript {
                    base: Some(base),
                    index: Some(id),
                    is_attribute: true,
                };
                self.set_ext(attribute, s, end);
                self.p.tree[attribute].span = span;
                // A member of `self` past the first syntax error may be in
                // another class than meant.
                let on_self = matches!(self.p.tree[base].kind, Kind::SelfNode { .. });
                if self.is_lost(id, on_self) {
                    return self.wrap_if(true, attribute);
                }
                attribute
            }
            SUBSCRIPT => {
                let exprs = expressions(node);
                let base = self.expression(&exprs[0]);
                let s = self.start_of(base);
                let subscript = self.add(Kind::Subscript {
                    base: Some(base),
                    index: None,
                    is_attribute: false,
                });
                let index = exprs.get(1).map(|e| self.expression(e));
                self.p.tree[subscript].kind = Kind::Subscript {
                    base: Some(base),
                    index,
                    is_attribute: false,
                };
                self.set_ext(subscript, s, end);
                self.p.tree[subscript].span = span;
                subscript
            }
            CAST => {
                let operand = self.expression(&first_expression(node).unwrap());
                let s = self.start_of(operand);
                let cast = self.add(Kind::Cast {
                    operand: Some(operand),
                    cast_type: None,
                });
                let cast_type = child_node(node, TYPE).and_then(|t| self.type_(&t, false));
                self.p.tree[cast].kind = Kind::Cast {
                    operand: Some(operand),
                    cast_type,
                };
                self.set_ext(cast, s, end);
                self.p.tree[cast].span = span;
                cast
            }
            TYPE_TEST => {
                let operand = self.expression(&first_expression(node).unwrap());
                let s = self.start_of(operand);
                let not_node = has_child_token(node, NOT_KW).then(|| {
                    self.add(Kind::UnaryOp {
                        operation: UnaryOp::LogicNot,
                        operand: None,
                    })
                });
                let type_test = self.add(Kind::TypeTest {
                    operand: Some(operand),
                    test_type: None,
                });
                let test_type = child_node(node, TYPE).and_then(|t| self.type_(&t, false));
                self.p.tree[type_test].kind = Kind::TypeTest {
                    operand: Some(operand),
                    test_type,
                };
                self.set_ext(type_test, s, end);
                self.p.tree[type_test].span = span;
                match not_node {
                    Some(n) => {
                        self.p.tree[n].kind = Kind::UnaryOp {
                            operation: UnaryOp::LogicNot,
                            operand: Some(type_test),
                        };
                        self.set_ext(n, s, end);
                        self.p.tree[n].span = span;
                        n
                    }
                    None => type_test,
                }
            }
            CALL => {
                let mut callee = None;
                let mut function_name = String::new();
                let is_super = has_child_token(node, SUPER_KW);
                let mut s = start;
                if is_super {
                    match child_token(node, IDENTIFIER) {
                        Some(t) => {
                            let id = self.identifier(&t);
                            callee = Some(id);
                            function_name = t.text().to_string();
                        }
                        None => {
                            function_name = self
                                .function_name(self.current_function)
                                .unwrap_or_else(|| "<anonymous>".into())
                        }
                    }
                } else {
                    let c = self.expression(&first_expression(node).unwrap());
                    s = self.start_of(c);
                    callee = Some(c);
                    match &self.p.tree[c].kind {
                        Kind::Identifier { name, .. } => function_name = name.clone(),
                        Kind::Subscript {
                            is_attribute: true,
                            index: Some(i),
                            ..
                        } => function_name = self.p.tree.name_of(*i),
                        _ => {}
                    }
                }
                let call = self.add(Kind::Call {
                    callee,
                    arguments: vec![],
                    function_name: function_name.clone(),
                    is_super,
                    is_static: false,
                });
                let arguments = child_node(node, ARG_LIST)
                    .map(|a| expressions(&a))
                    .unwrap_or_default();
                let arguments = arguments.iter().map(|e| self.expression(e)).collect();
                self.p.tree[call].kind = Kind::Call {
                    callee,
                    arguments,
                    function_name,
                    is_super,
                    is_static: false,
                };
                self.set_ext(call, s, end);
                self.p.tree[call].span = span;
                // A callee that may be in code a syntax error swallowed; a
                // `super` call past the first syntax error may be in another
                // class or function than meant.
                let lost = callee
                    .is_some_and(|c| matches!(self.p.tree[c].kind, Kind::Error { .. }))
                    || is_super && self.f.after_first_error(span.start());
                if lost {
                    return self.wrap_if(true, call);
                }
                call
            }
            GET_NODE => {
                let toks: Vec<CToken> = node
                    .children_with_tokens()
                    .filter_map(|e| e.into_token())
                    .filter(is_code)
                    .collect();
                let use_dollar = toks[0].kind() == DOLLAR;
                let mut full_path = String::new();
                for t in &toks[if use_dollar { 1 } else { 0 }..] {
                    match t.kind() {
                        SLASH => full_path.push('/'),
                        PERCENT => full_path.push('%'),
                        STRING => full_path.push_str(&string_value(t)),
                        _ => full_path.push_str(t.text()),
                    }
                }
                let get_node = self.add(Kind::GetNode {
                    full_path,
                    use_dollar,
                });
                self.set_ext(get_node, start, end);
                self.p.tree[get_node].span = span;
                for t in &toks {
                    if t.kind() == IDENTIFIER && crate::confusable::spoof_check(t.text()) {
                        self.p.push_warning(
                            get_node,
                            "CONFUSABLE_IDENTIFIER",
                            vec![t.text().to_string()],
                        );
                    }
                }
                get_node
            }
            PRELOAD => {
                let preload = self.add(Kind::Preload {
                    path: None,
                    resolved_path: "<missing path>".into(),
                });
                let path = child_node(node, ARG_LIST)
                    .and_then(|a| first_expression(&a))
                    .map(|e| self.expression(&e));
                if let Kind::Preload { path: p, .. } = &mut self.p.tree[preload].kind {
                    *p = path;
                }
                self.set_ext(preload, start, end);
                self.p.tree[preload].span = span;
                preload
            }
            LAMBDA => self.lambda(node),
            _ => self.error_expression(node),
        }
    }

    fn lambda(&mut self, node: &CNode) -> NodeId {
        let bounds = self.bounds(node);
        let (start, end) = (bounds.start, bounds.end);
        let lambda = self.add(Kind::Lambda {
            function: NodeId(0),
            parent_function: self.current_function,
            parent_lambda: self.current_lambda,
            captures: vec![],
            use_self: false,
        });
        let function = self.add(Kind::Function(Box::default()));
        let is_static = self
            .current_function
            .is_some_and(|f| self.p.tree.function(f).is_static);
        {
            let f = self.p.tree.function_mut(function);
            f.source_lambda = Some(lambda);
            f.is_static = is_static;
        }
        if let Some(t) = name_after(node, Some(FUNC_KW)) {
            let id = self.identifier(&t);
            self.p.tree.function_mut(function).identifier = Some(id);
        }
        let previous_function = self.current_function;
        self.current_function = Some(function);
        let previous_lambda = self.current_lambda;
        self.current_lambda = Some(lambda);
        let body = self.add(Kind::Suite(Box::default()));
        {
            let (cf, cs) = (self.current_function, self.current_suite);
            let s = self.p.tree.suite_mut(body);
            s.parent_function = cf;
            s.parent_block = cs;
        }
        let previous_suite = self.current_suite;
        self.current_suite = Some(body);
        self.signature(function, body, node, "lambda");
        self.current_suite = previous_suite;
        let body = self.block_of(node, Some(body), true);
        self.p.tree.function_mut(function).body = Some(body);
        self.set_ext(function, start, end);
        self.p.tree[function].span = bounds.span;
        self.set_ext(lambda, start, end);
        self.p.tree[lambda].span = bounds.span;
        self.current_function = previous_function;
        self.current_lambda = previous_lambda;
        if let Kind::Lambda { function: f, .. } = &mut self.p.tree[lambda].kind {
            *f = function;
        }
        lambda
    }

    /// `parse_type()`. Godot allocates the type node before reading it, so
    /// it starts at the token before the type (`:`, `->`, `as`, `[`...).
    fn type_(&mut self, node: &CNode, allow_void: bool) -> Option<NodeId> {
        let bounds = self.bounds(node);
        let before = node.tokens_before().find(is_code);
        let start = before.map(|t| self.ext(&t)).unwrap_or_default();
        let end = bounds.end;
        let ty = self.add(Kind::Type {
            type_chain: vec![],
            container_types: vec![],
        });
        self.set_ext(ty, start, end);
        self.p.tree[ty].span = bounds.span;
        if has_child_token(node, VOID_KW) {
            return allow_void.then_some(ty);
        }
        // A type a syntax error breaks, or that may name a class one
        // swallowed, is unknown (not absent, which would make the
        // declaration untyped).
        let lost = || {
            node.tokens()
                .any(|t| t.kind() == IDENTIFIER && self.f.is_lost_name(t.text()))
        };
        if node.is_broken() || self.f.has_errors() && lost() {
            self.p.tree[ty].kind = Kind::Error { children: vec![] };
            return Some(ty);
        }
        let mut chain = vec![];
        for t in node
            .children_with_tokens()
            .filter_map(|e| e.into_token())
            .filter(|t| t.kind() == IDENTIFIER)
        {
            chain.push(self.identifier(&t));
        }
        let mut containers = vec![];
        if let Some(args) = child_node(node, TYPE_ARGS) {
            for arg in args.children().filter(|n| n.kind() == TYPE) {
                if let Some(c) = self.type_(&arg, false) {
                    containers.push(c);
                }
            }
        }
        self.p.tree[ty].kind = Kind::Type {
            type_chain: chain,
            container_types: containers,
        };
        Some(ty)
    }
}
