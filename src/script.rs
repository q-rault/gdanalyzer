//! A parsed script: the Godot-shaped tree the lowering builds from
//! gdsyntax's, with the errors and warnings Godot's parser reports, and the
//! annotation rules of Godot 4.7.2's `gdscript_parser.cpp` that the lowering
//! and the analyzer share.

use crate::ast::*;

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
    pub start_column: i32,
}

/// The code lowering gives a string alone on a line, until
/// [`ParsedScript::follow_godot`] knows the Godot version.
pub(crate) const STANDALONE_STRING: &str = "STANDALONE_STRING";

/// The code lowering gives `CONFUSABLE_IDENTIFIER` on an identifier
/// `parse_identifier()` reads, until [`ParsedScript::follow_godot`] knows the
/// Godot version: Godot 4.8 checks declared names in its linter instead.
pub(crate) const PARSER_CONFUSABLE_IDENTIFIER: &str = "PARSER_CONFUSABLE_IDENTIFIER";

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

pub(crate) fn annotation_info(
    name: &str,
) -> Option<&'static (&'static str, usize, usize, bool, u32)> {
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

/// A name in a script that the analysis resolved to a member of a script
/// class: a variable, constant, function or signal, of this script or
/// another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberRef {
    /// The node whose text starts with the name: an identifier, an
    /// attribute, or a call written without a base (`f()`).
    pub at: NodeId,
    /// The `res://` path of the script declaring the member.
    pub script: String,
    /// The member's declaration in that script's tree.
    pub declaration: NodeId,
}

/// An error of Godot's tokenizer: `(line, column, message)` where it is,
/// and `(line, column)` of the token before, where Godot 4.6 reports it.
pub(crate) type TokenizerError = ((i32, i32, String), (i32, i32));

pub struct ParsedScript {
    pub tree: Tree,
    /// The names resolved to members of script classes, in analysis order.
    pub member_refs: Vec<MemberRef>,
    pub errors: Vec<ParserError>,
    pub warnings: Vec<Warning>,
    pending_warnings: Vec<Warning>,
    pub warning_ignored_lines: std::collections::HashMap<String, std::collections::HashSet<i32>>,
    warning_ignore_start_lines: std::collections::HashMap<String, i32>,
    has_icon: bool,
    pub(crate) is_tool: bool,
    /// Whether gdsyntax found syntax errors: the tree is then recovered,
    /// and checks that recovery may have misled stay silent.
    pub(crate) has_syntax_errors: bool,
    /// Errors of Godot's tokenizer, with where Godot 4.6 reports them: at
    /// the token before.
    pub(crate) tokenizer_errors: Vec<TokenizerError>,
    /// The type a declaration had before the analysis downgraded it
    /// (`downgrade_node_type_source`): what "Add the type" writes.
    pub(crate) declared_types: std::collections::HashMap<NodeId, crate::types::DataType>,
    /// The line of the end-of-file token: where Godot reports an error
    /// pushed without a node (its parser's last token).
    pub(crate) eof_line: i32,
    pub head: Option<NodeId>,
    pub script_path: String,
    /// Members of the main class whose resolution reached a member of a
    /// script still being analyzed (a dependency cycle): member name →
    /// (that script's path, the member it reached).
    pub(crate) external_waits: std::collections::HashMap<String, Vec<(String, String)>>,
    /// Expressions Godot gives the constant value `null` although their type
    /// isn't `Nil`: initializers of typed constants that failed, and the
    /// names of such constants. Read from other scripts too.
    pub(crate) nil_values: std::collections::HashSet<NodeId>,
    /// Class members whose resolution pushed errors (Godot's
    /// `resolve_class_member`, with what it resolved on the way).
    pub(crate) failing_members: std::collections::HashSet<NodeId>,
    /// The class members each member's resolution reached: of this script
    /// (`None`), or of another one (its path).
    pub(crate) member_deps: std::collections::HashMap<NodeId, Vec<(Option<String>, NodeId)>>,
    /// Classes whose function bodies pushed errors.
    pub(crate) failing_bodies: std::collections::HashSet<NodeId>,
}

impl ParsedScript {
    pub fn new(script_path: &str) -> Self {
        ParsedScript {
            tree: Tree::default(),
            member_refs: Vec::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
            pending_warnings: Vec::new(),
            warning_ignored_lines: Default::default(),
            warning_ignore_start_lines: Default::default(),
            has_icon: false,
            nil_values: Default::default(),
            failing_members: Default::default(),
            member_deps: Default::default(),
            failing_bodies: Default::default(),
            is_tool: false,
            has_syntax_errors: false,
            tokenizer_errors: Vec::new(),
            declared_types: std::collections::HashMap::new(),
            eof_line: 1,
            head: None,
            external_waits: Default::default(),
            script_path: script_path.to_string(),
        }
    }

    pub fn head(&self) -> NodeId {
        self.head.unwrap()
    }

    pub fn annotation_name(&self, id: NodeId) -> String {
        match &self.tree[id].kind {
            Kind::Annotation { name, .. } => name.clone(),
            _ => String::new(),
        }
    }

    pub fn push_error_at(&mut self, message: impl Into<String>, origin: NodeId) {
        let n = &self.tree[origin];
        self.errors.push(ParserError {
            message: message.into(),
            start_line: n.start_line,
            start_column: n.start_column,
        });
    }

    pub fn push_warning(&mut self, source: NodeId, code: &'static str, symbols: Vec<String>) {
        let node = &self.tree[source];
        self.pending_warnings.push(Warning {
            code,
            symbols,
            start_line: node.start_line,
            start_column: node.start_column,
        });
    }

    /// A warning at a line and column, for what has no node (a string
    /// alone at class level).
    pub(crate) fn push_warning_at(
        &mut self,
        code: &'static str,
        start_line: i32,
        start_column: i32,
    ) {
        self.pending_warnings.push(Warning {
            code,
            symbols: vec![],
            start_line,
            start_column,
        });
    }

    /// What differs between the Godot versions gdanalyzer follows once a
    /// script is parsed (gdsyntax follows the latest): call it before
    /// [`Self::apply_pending_warnings`].
    ///
    /// - Godot 4.8 warns about a string alone on a line (`STANDALONE_EXPRESSION`);
    ///   older versions take it as a comment.
    /// - Before 4.8, a condition with no `:` did not name the token found.
    pub fn follow_godot(&mut self, version: crate::engine::GodotVersion) {
        let rules = version.rules();
        self.pending_warnings.retain_mut(|w| {
            if w.code == PARSER_CONFUSABLE_IDENTIFIER {
                w.code = "CONFUSABLE_IDENTIFIER";
                return !rules.linter_pass;
            }
            if w.code != STANDALONE_STRING {
                return true;
            }
            w.code = "STANDALONE_EXPRESSION";
            rules.warns_standalone_string
        });
        if rules.tokenizer_errors_at_previous_token {
            // Godot 4.6's parser puts the tokenizer's errors where the
            // previous token is (`push_error(current.literal)`).
            for e in &mut self.errors {
                if let Some((_, (line, column))) =
                    self.tokenizer_errors.iter().find(|((l, c, m), _)| {
                        *l == e.start_line && *c == e.start_column && *m == e.message
                    })
                {
                    e.start_line = *line;
                    e.start_column = *column;
                }
            }
        }
        if !rules.missing_colon_names_token {
            for e in &mut self.errors {
                if e.message.starts_with("Expected \":\" after \"")
                    && let Some((head, _)) = e.message.split_once(" condition, found \"")
                {
                    e.message = format!("{head} condition.");
                }
            }
        }
    }

    /// `apply_pending_warnings()`: drops ignored warnings, sorts the others by line.
    pub fn apply_pending_warnings(&mut self) {
        for mut w in std::mem::take(&mut self.pending_warnings) {
            if w.code == PARSER_CONFUSABLE_IDENTIFIER {
                // No `follow_godot`: the latest Godot checks in its linter.
                continue;
            }
            if w.code == STANDALONE_STRING {
                // No `follow_godot`: the latest Godot's warning.
                w.code = "STANDALONE_EXPRESSION";
            }
            let key = w.code.to_string();
            if self
                .warning_ignored_lines
                .get(&key)
                .is_some_and(|l| l.contains(&w.start_line))
            {
                continue;
            }
            if self
                .warning_ignore_start_lines
                .get(&key)
                .is_some_and(|l| *l <= w.start_line)
            {
                continue;
            }
            let at = self
                .warnings
                .iter()
                .position(|x| x.start_line > w.start_line)
                .unwrap_or(self.warnings.len());
            self.warnings.insert(at, w);
        }
    }

    /// Applies a project's warning settings to the warnings found, as
    /// Godot does when it reports them (`push_warning` and
    /// `apply_pending_warnings`): drops those the project ignores, and turns
    /// those it sets to "error" into errors. Call it once, after the
    /// analysis; until then, every warning is kept, as in Godot's tests.
    pub fn apply_warning_settings(&mut self, settings: &crate::warning::Settings) {
        if settings.ignores_script(&self.script_path) {
            self.warnings.clear();
            return;
        }
        for w in std::mem::take(&mut self.warnings) {
            match settings.level(w.code) {
                crate::warning::Level::Ignore => {}
                crate::warning::Level::Warn => self.warnings.push(w),
                crate::warning::Level::Error => self.errors.push(ParserError {
                    message: crate::warning::message(w.code, &w.symbols)
                        + crate::warning::TREATED_AS_ERROR,
                    start_line: w.start_line,
                    start_column: w.start_column,
                }),
            }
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
                    self.push_error_at(
                        format!(
                            "Warning \"{code}\" is not being ignored by \"@warning_ignore_start\"."
                        ),
                        annotation,
                    );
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
            Kind::Variable { a, .. } => a
                .initializer
                .map(|i| self.tree[i].end_line)
                .unwrap_or(t.start_line),
            Kind::For { list, .. } => list.map(|i| self.tree[i].end_line).unwrap_or(t.start_line),
            Kind::If { condition, .. } | Kind::While { condition, .. } => condition
                .map(|i| self.tree[i].end_line)
                .unwrap_or(t.start_line),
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
                    if let Kind::Parameter(a) = &self.tree[*p].kind
                        && let Some(i) = a.initializer
                    {
                        e = e.max(self.tree[i].end_line);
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

    pub(crate) fn new_assignable(identifier: NodeId) -> Assignable {
        Assignable {
            identifier,
            initializer: None,
            datatype_specifier: None,
            infer_datatype: false,
            use_conversion_assign: false,
            usages: 0,
        }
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
                } else if self
                    .string_arguments(annotation)
                    .first()
                    .is_some_and(|p| p.is_empty())
                {
                    let arg = match &self.tree[annotation].kind {
                        Kind::Annotation { arguments, .. } => arguments[0],
                        _ => annotation,
                    };
                    self.push_error_at(
                        "\"@icon\" annotation argument must contain the path to the icon.",
                        arg,
                    );
                } else {
                    self.has_icon = true;
                }
            }
            "@static_unload" => {
                let head = self.head();
                if self.tree.class(head).annotated_static_unload {
                    self.push_error_at(
                        "\"@static_unload\" annotation can only be used once per script.",
                        annotation,
                    );
                }
                self.tree.class_mut(head).annotated_static_unload = true;
            }
            "@abstract" => {
                if let Some(target) = target {
                    match &mut self.tree[target].kind {
                        Kind::Class(c) => {
                            if c.is_abstract {
                                self.push_error_at(
                                    "\"@abstract\" annotation can only be used once per class.",
                                    annotation,
                                );
                            } else {
                                c.is_abstract = true;
                            }
                        }
                        Kind::Function(f) => {
                            if f.is_static {
                                self.push_error_at("\"@abstract\" annotation cannot be applied to static functions.", annotation);
                            } else if f.is_abstract {
                                self.push_error_at(
                                    "\"@abstract\" annotation can only be used once per function.",
                                    annotation,
                                );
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
}
