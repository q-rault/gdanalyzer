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
        Flat { source, elems }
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
