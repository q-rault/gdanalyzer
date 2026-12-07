//! gdsyntax's tree, flattened for the lowering: every node and token in one
//! array, in the order of the source, built in one walk of rowan's green
//! tree.
//!
//! Walking rowan's tree allocates a cursor for each node or token visited,
//! and its `first_token`, `next_token` and friends stop at empty nodes. The
//! lowering looks at most tokens several times (the extents of a node, of
//! its parent, the token before a type...), so it works on this array
//! instead: a node is an index, its tokens are the tokens between it and
//! the end of its subtree, and each token knows its line and column.

use gdsyntax::SyntaxKind;
use gdsyntax::rowan::{Language, NodeOrToken, TextRange, TextSize};
use gdsyntax::{GDScript, SyntaxTree};

struct Elem {
    kind: SyntaxKind,
    start: u32,
    end: u32,
    /// The node containing this one (the root's is itself).
    parent: u32,
    /// The last element of the subtree (itself for a token).
    last: u32,
    /// For a token: where it starts and ends, as `SyntaxTree::position`.
    line: u32,
    column: u32,
    end_line: u32,
    end_column: u32,
}

pub(crate) struct Flat<'s> {
    source: &'s str,
    elems: Vec<Elem>,
    /// Per element: whether it is broken, that is the node a syntax error
    /// falls in, or one of the nodes up to the expression, statement or
    /// declaration it is part of. Empty if the tree has no errors.
    broken: Vec<bool>,
    /// The names a syntax error may have swallowed the declaration of, or
    /// moved out of their scope (see `mark_errors`).
    lost_names: std::collections::HashSet<&'s str>,
    /// Whether an `ERROR` node holds `extends`.
    extends_lost: bool,
    /// Where the syntax errors and `ERROR` nodes start, in order.
    error_starts: Vec<u32>,
    /// Where the first syntax error is: past it, Godot's recovery may have
    /// moved code out of its block or class.
    first_error: u32,
}

/// Nodes a syntax error in them breaks the parent of: what the lowering
/// reads as part of an expression, a statement or a declaration.
fn is_part(kind: SyntaxKind) -> bool {
    use SyntaxKind::*;
    matches!(
        kind,
        ERROR
            | ANNOTATION_ARGS
            | ENUM_VALUE
            | PARAM_LIST
            | PARAM
            | RETURN_TYPE
            | TYPE
            | TYPE_ARGS
            | PROPERTY
            | SETTER
            | GETTER
            | PATTERN_GUARD
            | DICT_PATTERN_ENTRY
            | DICT_ENTRY
            | ARG_LIST
    )
}

impl<'s> Flat<'s> {
    pub(crate) fn new(syntax: &'s SyntaxTree) -> Self {
        let source = syntax.source();
        let root = syntax.root();
        let green = root.green();
        let mut elems: Vec<Elem> = Vec::with_capacity(source.len() / 2 + 2);
        let (mut line, mut column) = (1u32, 1u32);
        let mut offset = 0u32;
        let node = |kind, start, parent| Elem {
            kind,
            start,
            end: start,
            parent,
            last: 0,
            line: 0,
            column: 0,
            end_line: 0,
            end_column: 0,
        };
        elems.push(node(GDScript::kind_from_raw(green.kind()), 0, 0));
        // The open nodes: their index and their children still to visit.
        let mut stack = vec![(0u32, green.children())];
        while let Some((index, children)) = stack.last_mut() {
            let parent = *index;
            match children.next() {
                Some(NodeOrToken::Node(n)) => {
                    let i = elems.len() as u32;
                    elems.push(node(GDScript::kind_from_raw(n.kind()), offset, parent));
                    stack.push((i, n.children()));
                }
                Some(NodeOrToken::Token(t)) => {
                    let text = t.text();
                    let (start_line, start_column) = (line, column);
                    // Columns count characters: every byte but UTF-8's
                    // continuation bytes.
                    for b in text.bytes() {
                        if b == b'\n' {
                            line += 1;
                            column = 1;
                        } else if b & 0xC0 != 0x80 {
                            column += 1;
                        }
                    }
                    let i = elems.len() as u32;
                    let end = offset + text.len() as u32;
                    elems.push(Elem {
                        kind: GDScript::kind_from_raw(t.kind()),
                        start: offset,
                        end,
                        parent,
                        last: i,
                        line: start_line,
                        column: start_column,
                        end_line: line,
                        end_column: column,
                    });
                    offset = end;
                }
                None => {
                    let last = elems.len() as u32 - 1;
                    let e = &mut elems[parent as usize];
                    e.end = offset;
                    e.last = last;
                    stack.pop();
                }
            }
        }
        let mut flat = Flat {
            source,
            elems,
            broken: vec![],
            lost_names: Default::default(),
            extends_lost: false,
            first_error: u32::MAX,
            error_starts: vec![],
        };
        if syntax.has_errors() {
            flat.mark_errors(syntax);
        }
        flat
    }

    /// Mark the nodes syntax errors break: the innermost node an error's
    /// range is in (the parent of an `ERROR` node), then its parents up to
    /// the first one that isn't a part of another (`is_part`).
    fn mark_errors(&mut self, syntax: &SyntaxTree) {
        use SyntaxKind::*;
        self.broken = vec![false; self.elems.len()];
        let errors = syntax.errors();
        let mut owners: Vec<u32> = errors
            .iter()
            .map(|e| self.innermost(e.range.start as u32, e.range.end as u32))
            .collect();
        owners.extend(
            self.elems
                .iter()
                .filter(|e| e.kind == ERROR)
                .map(|e| e.parent),
        );
        // A bracket left open: the error may be reported further on, inside
        // what follows (`super(` then `print(1)`: the missing `)` is
        // reported at `print`'s).
        owners.extend((0..self.elems.len() as u32).filter(|&i| self.unclosed(i)));
        self.error_starts = errors
            .iter()
            .map(|e| e.range.start as u32)
            .chain(
                self.elems
                    .iter()
                    .filter(|e| e.kind == ERROR)
                    .map(|e| e.start),
            )
            .collect();
        self.error_starts.sort_unstable();
        // The damage may start before the first error, at a string a stray
        // quote opened.
        let stray = self
            .elems
            .iter()
            .find(|e| e.kind == STRING && self.may_be_stray(e.start, e.end))
            .map(|e| e.start);
        self.first_error = self
            .error_starts
            .first()
            .copied()
            .into_iter()
            .chain(stray)
            .min()
            .unwrap_or(u32::MAX);
        for mut i in owners {
            loop {
                if self.broken[i as usize] {
                    break;
                }
                self.broken[i as usize] = true;
                let kind = self.elems[i as usize].kind;
                // An empty block: its statement lacks one (`if x:` and
                // nothing indented after it).
                let empty_block = kind == SUITE && !self.has_statement(i);
                if i == 0 || !is_part(kind) && !empty_block {
                    break;
                }
                i = self.elems[i as usize].parent;
            }
        }
        // The names whose declarations or scopes a syntax error may have
        // changed: those in `ERROR` nodes and broken ones, and, as Godot's
        // recovery can end a block or a class early (an unexpected indent
        // closes the block), those of locals and of inner classes' members.
        let mut in_error = vec![false; self.elems.len()];
        let mut in_scope = vec![false; self.elems.len()];
        // In the body of a function with a broken signature: the body may be
        // code from elsewhere that recovery pulled in (an enum's values).
        let mut in_unsure = vec![false; self.elems.len()];
        let mut previous = SOURCE_FILE;
        for i in 0..self.elems.len() {
            let e = &self.elems[i];
            let parent = e.parent as usize;
            if i > 0 {
                in_error[i] = e.kind == ERROR || in_error[parent];
                in_scope[i] = matches!(e.kind, SUITE | CLASS_BODY) || in_scope[parent];
                in_unsure[i] = in_unsure[parent]
                    || e.kind == SUITE
                        && matches!(self.elems[parent].kind, FUNC | LAMBDA)
                        && self.broken[parent];
            }
            if !e.kind.is_token() {
                continue;
            }
            // A token straight in a file, class body or block is debris that
            // recovery left outside any declaration or statement.
            let loose = matches!(self.elems[parent].kind, SOURCE_FILE | SUITE | CLASS_BODY);
            if e.kind == EXTENDS_KW && (in_error[i] || loose) {
                self.extends_lost = true;
            }
            let in_broken = in_error[i] || self.broken[parent];
            let stray = e.kind == STRING && self.may_be_stray(e.start, e.end);
            if e.kind == ERROR_TOKEN || (in_broken || stray) && e.kind == STRING {
                // Text the tokenizer gave up on (an unterminated string runs
                // to the end of the file), or a string that may hold code
                // (a stray quote pairs with a later one): the words in it.
                let text = &self.source[e.start as usize..e.end as usize];
                let words = text.split(|c: char| !(c.is_alphanumeric() || c == '_'));
                self.lost_names.extend(words.filter(|w| !w.is_empty()));
                if text.contains("extends") {
                    self.extends_lost = true;
                }
            }
            if self.elems[parent].kind == NAME_REF && e.kind != IDENTIFIER {
                // A keyword taken as a name (`match`): recovery may have
                // broken up the statement it starts.
                self.lost_names
                    .insert(&self.source[e.start as usize..e.end as usize]);
            }
            if e.kind == IDENTIFIER {
                let declared =
                    matches!(
                        previous,
                        VAR_KW | CONST_KW | FUNC_KW | CLASS_KW | SIGNAL_KW | ENUM_KW | FOR_KW
                    ) || matches!(self.elems[parent].kind, PARAM | ENUM_VALUE | BIND_PATTERN);
                // A named lambda may be a function a syntax error moved
                // into an expression.
                let lambda = declared && self.elems[parent].kind == LAMBDA;
                // A declaration past the first syntax error may be code
                // recovery moved out of a block or class.
                let moved = declared && e.start >= self.first_error;
                if in_broken || loose || lambda || in_unsure[i] || moved || declared && in_scope[i]
                {
                    self.lost_names
                        .insert(&self.source[e.start as usize..e.end as usize]);
                }
            }
            if !e.kind.is_trivia() && !matches!(e.kind, NEWLINE | INDENT | DEDENT) {
                previous = e.kind;
            }
        }
    }

    /// Whether node `i` has a child node other than `ERROR`.
    /// Whether node `i` opens a bracket among its own tokens and doesn't
    /// close it.
    fn unclosed(&self, i: u32) -> bool {
        use SyntaxKind::*;
        let e = &self.elems[i as usize];
        if e.kind.is_token() {
            return false;
        }
        let (mut open, mut close) = (None, None);
        let mut child = i + 1;
        while child <= e.last {
            let c = &self.elems[child as usize];
            match c.kind {
                PARENTHESIS_OPEN | BRACKET_OPEN | BRACE_OPEN if open.is_none() => {
                    open = Some(c.kind)
                }
                PARENTHESIS_CLOSE | BRACKET_CLOSE | BRACE_CLOSE => close = Some(c.kind),
                _ => {}
            }
            child = c.last + 1;
        }
        let closing = match open {
            Some(PARENTHESIS_OPEN) => PARENTHESIS_CLOSE,
            Some(BRACKET_OPEN) => BRACKET_CLOSE,
            Some(BRACE_OPEN) => BRACE_CLOSE,
            _ => return false,
        };
        close != Some(closing)
    }

    fn has_statement(&self, i: u32) -> bool {
        let mut child = i + 1;
        while child <= self.elems[i as usize].last {
            let c = &self.elems[child as usize];
            if !c.kind.is_token() && c.kind != SyntaxKind::ERROR {
                return true;
            }
            child = c.last + 1;
        }
        false
    }

    /// The innermost node whose range holds `start..end`.
    fn innermost(&self, start: u32, end: u32) -> u32 {
        let mut node = 0u32;
        'down: loop {
            let mut child = node + 1;
            while child <= self.elems[node as usize].last {
                let c = &self.elems[child as usize];
                if !c.kind.is_token() && c.start <= start && end <= c.end && c.start < c.end {
                    node = child;
                    continue 'down;
                }
                child = c.last + 1;
            }
            return node;
        }
    }

    /// Whether the tree has syntax errors.
    pub(crate) fn has_errors(&self) -> bool {
        !self.broken.is_empty()
    }

    /// Whether an `ERROR` node holds `extends`.
    pub(crate) fn extends_lost(&self) -> bool {
        self.extends_lost
    }

    /// Whether the string token at `start..end` may run from a stray quote
    /// to another string's opening one: it spans lines without being
    /// triple-quoted.
    fn may_be_stray(&self, start: u32, end: u32) -> bool {
        let text = &self.source[start as usize..end as usize];
        let quoted = text.trim_start_matches(['r', '&', '^']);
        text.contains('\n') && !quoted.starts_with("\"\"\"") && !quoted.starts_with("'''")
    }

    /// Whether a syntax error starts in `start..=end`.
    fn has_error_in(&self, start: u32, end: u32) -> bool {
        let from = self.error_starts.partition_point(|&s| s < start);
        self.error_starts.get(from).is_some_and(|&s| s <= end)
    }

    /// Whether `offset` is past the first syntax error.
    pub(crate) fn after_first_error(&self, offset: TextSize) -> bool {
        u32::from(offset) >= self.first_error
    }

    /// Whether `name` is one of `lost_names`.
    pub(crate) fn is_lost_name(&self, name: &str) -> bool {
        self.lost_names.contains(name)
    }

    /// The number of nodes and tokens.
    pub(crate) fn len(&self) -> usize {
        self.elems.len()
    }

    pub(crate) fn root(&self) -> CNode<'_> {
        CNode { f: self, i: 0 }
    }

    fn element(&self, i: u32) -> CElement<'_> {
        if self.elems[i as usize].kind.is_token() {
            CElement::Token(CToken { f: self, i })
        } else {
            CElement::Node(CNode { f: self, i })
        }
    }

    /// The tokens with an index in `from..to`, in order.
    fn tokens(&self, from: u32, to: u32) -> impl DoubleEndedIterator<Item = CToken<'_>> {
        (from..to)
            .filter(|i| self.elems[*i as usize].kind.is_token())
            .map(move |i| CToken { f: self, i })
    }

    fn range(&self, i: u32) -> TextRange {
        let e = &self.elems[i as usize];
        TextRange::new(TextSize::new(e.start), TextSize::new(e.end))
    }
}

/// A node of the flattened tree.
#[derive(Clone, Copy)]
pub(crate) struct CNode<'a> {
    f: &'a Flat<'a>,
    i: u32,
}

impl PartialEq for CNode<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.i == other.i
    }
}

impl std::fmt::Debug for CNode<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}@{:?}", self.kind(), self.text_range())
    }
}

impl<'a> CNode<'a> {
    pub(crate) fn kind(&self) -> SyntaxKind {
        self.f.elems[self.i as usize].kind
    }

    pub(crate) fn text_range(&self) -> TextRange {
        self.f.range(self.i)
    }

    /// Whether a syntax error breaks this node (see `Flat::broken`).
    pub(crate) fn is_broken(&self) -> bool {
        self.f.broken.get(self.i as usize).is_some_and(|b| *b)
    }

    /// Whether a syntax error may have cut this node short: one is inside
    /// it, or between it and the next sibling that recovery left whole (an
    /// unexpected indent ends a block, and the rest of it follows as
    /// debris).
    pub(crate) fn may_be_cut(&self) -> bool {
        use SyntaxKind::*;
        let f = self.f;
        if f.error_starts.is_empty() || self.i == 0 {
            return false;
        }
        let e = &f.elems[self.i as usize];
        // The next whole sibling, of this node or, when it is the last one
        // left whole, of its parent (debris after a class or a property).
        let mut until = f.elems[0].end;
        let mut node = self.i;
        'up: while node != 0 {
            let n = &f.elems[node as usize];
            let parent = &f.elems[n.parent as usize];
            let mut j = n.last + 1;
            while j <= parent.last {
                let c = &f.elems[j as usize];
                // `pass` holds no code: what recovery moved may come after.
                let debris = matches!(c.kind, ERROR | PASS_STMT)
                    || f.broken.get(j as usize).is_some_and(|b| *b)
                    || f.has_error_in(c.start, c.end)
                    || c.kind.is_token()
                        && !c.kind.is_trivia()
                        && !matches!(c.kind, NEWLINE | LINE_BREAK | INDENT | DEDENT);
                if !debris && !c.kind.is_token() {
                    until = c.start;
                    break 'up;
                }
                j = c.last + 1;
            }
            node = n.parent;
        }
        f.has_error_in(e.start, until.max(e.end + 1) - 1)
    }

    fn last(&self) -> u32 {
        self.f.elems[self.i as usize].last
    }

    /// The direct children, nodes and tokens.
    pub(crate) fn children_with_tokens(&self) -> impl Iterator<Item = CElement<'a>> + use<'a> {
        let f = self.f;
        let end = self.last() + 1;
        let mut next = self.i + 1;
        std::iter::from_fn(move || {
            if next >= end {
                return None;
            }
            let e = f.element(next);
            next = f.elems[next as usize].last + 1;
            Some(e)
        })
    }

    /// The direct child nodes.
    pub(crate) fn children(&self) -> impl Iterator<Item = CNode<'a>> + use<'a> {
        self.children_with_tokens().filter_map(|e| e.into_node())
    }

    /// The nodes of the subtree, without this one, in order.
    pub(crate) fn descendants(&self) -> impl Iterator<Item = CNode<'a>> + use<'a> {
        let f = self.f;
        (self.i + 1..self.last() + 1)
            .filter(move |i| !f.elems[*i as usize].kind.is_token())
            .map(move |i| CNode { f, i })
    }

    /// The tokens of the subtree, in order.
    pub(crate) fn tokens(&self) -> impl DoubleEndedIterator<Item = CToken<'a>> + use<'a> {
        self.f.tokens(self.i + 1, self.last() + 1)
    }

    /// The tokens after the subtree, in order.
    pub(crate) fn tokens_after(&self) -> impl Iterator<Item = CToken<'a>> + use<'a> {
        self.f.tokens(self.last() + 1, self.f.elems.len() as u32)
    }

    /// The tokens before the node, from the closest.
    pub(crate) fn tokens_before(&self) -> impl Iterator<Item = CToken<'a>> + use<'a> {
        self.f.tokens(0, self.i).rev()
    }

    pub(crate) fn parent(&self) -> Option<CNode<'a>> {
        let p = self.f.elems[self.i as usize].parent;
        (self.i != 0).then_some(CNode { f: self.f, i: p })
    }
}

/// A token of the flattened tree.
#[derive(Clone, Copy)]
pub(crate) struct CToken<'a> {
    f: &'a Flat<'a>,
    i: u32,
}

impl std::fmt::Debug for CToken<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}@{:?}", self.kind(), self.text_range())
    }
}

impl<'a> CToken<'a> {
    pub(crate) fn kind(&self) -> SyntaxKind {
        self.f.elems[self.i as usize].kind
    }

    pub(crate) fn text_range(&self) -> TextRange {
        self.f.range(self.i)
    }

    pub(crate) fn text(&self) -> &'a str {
        let e = &self.f.elems[self.i as usize];
        &self.f.source[e.start as usize..e.end as usize]
    }

    pub(crate) fn parent(&self) -> CNode<'a> {
        CNode {
            f: self.f,
            i: self.f.elems[self.i as usize].parent,
        }
    }

    /// The nodes containing the token, from its parent up to the root.
    pub(crate) fn parent_ancestors(&self) -> impl Iterator<Item = CNode<'a>> + use<'a> {
        std::iter::successors(Some(self.parent()), |n| n.parent())
    }

    /// (line, column, end line, end column), as `SyntaxTree::position`
    /// gives them for its start and end.
    pub(crate) fn position(&self) -> (u32, u32, u32, u32) {
        let e = &self.f.elems[self.i as usize];
        (e.line, e.column, e.end_line, e.end_column)
    }
}

/// A node or a token.
#[derive(Clone, Copy, Debug)]
pub(crate) enum CElement<'a> {
    Node(CNode<'a>),
    Token(CToken<'a>),
}

impl<'a> CElement<'a> {
    pub(crate) fn kind(&self) -> SyntaxKind {
        match self {
            CElement::Node(n) => n.kind(),
            CElement::Token(t) => t.kind(),
        }
    }

    pub(crate) fn into_token(self) -> Option<CToken<'a>> {
        match self {
            CElement::Token(t) => Some(t),
            CElement::Node(_) => None,
        }
    }

    pub(crate) fn into_node(self) -> Option<CNode<'a>> {
        match self {
            CElement::Node(n) => Some(n),
            CElement::Token(_) => None,
        }
    }

    pub(crate) fn as_token(&self) -> Option<&CToken<'a>> {
        match self {
            CElement::Token(t) => Some(t),
            CElement::Node(_) => None,
        }
    }
}
