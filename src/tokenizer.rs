//! Port of Godot 4.7.2's `modules/gdscript/gdscript_tokenizer.cpp` (the text
//! tokenizer). Kept close to the C++, function by function, so that changes in
//! Godot can be carried over by reading their diff.

use crate::variant::Variant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TokenType {
    #[default]
    Empty,
    Annotation,
    Identifier,
    Literal,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    EqualEqual,
    BangEqual,
    And,
    Or,
    Not,
    AmpersandAmpersand,
    PipePipe,
    Bang,
    Ampersand,
    Pipe,
    Tilde,
    Caret,
    LessLess,
    GreaterGreater,
    Plus,
    Minus,
    Star,
    StarStar,
    Slash,
    Percent,
    Equal,
    PlusEqual,
    MinusEqual,
    StarEqual,
    StarStarEqual,
    SlashEqual,
    PercentEqual,
    LessLessEqual,
    GreaterGreaterEqual,
    AmpersandEqual,
    PipeEqual,
    CaretEqual,
    If,
    Elif,
    Else,
    For,
    While,
    Break,
    Continue,
    Pass,
    Return,
    Match,
    When,
    As,
    Assert,
    Await,
    Breakpoint,
    Class,
    ClassName,
    Const,
    Enum,
    Extends,
    Func,
    In,
    Is,
    Namespace,
    Preload,
    SelfKw,
    Signal,
    Static,
    Super,
    Trait,
    Var,
    Void,
    Yield,
    BracketOpen,
    BracketClose,
    BraceOpen,
    BraceClose,
    ParenthesisOpen,
    ParenthesisClose,
    Comma,
    Semicolon,
    Period,
    PeriodPeriod,
    PeriodPeriodPeriod,
    Colon,
    Dollar,
    ForwardArrow,
    Underscore,
    Newline,
    Indent,
    Dedent,
    ConstPi,
    ConstTau,
    ConstInf,
    ConstNan,
    VcsConflictMarker,
    Backtick,
    QuestionMark,
    Error,
    Eof,
}

use TokenType as T;

impl TokenType {
    pub fn name(self) -> &'static str {
        match self {
            T::Empty => "Empty",
            T::Annotation => "Annotation",
            T::Identifier => "Identifier",
            T::Literal => "Literal",
            T::Less => "<",
            T::LessEqual => "<=",
            T::Greater => ">",
            T::GreaterEqual => ">=",
            T::EqualEqual => "==",
            T::BangEqual => "!=",
            T::And => "and",
            T::Or => "or",
            T::Not => "not",
            T::AmpersandAmpersand => "&&",
            T::PipePipe => "||",
            T::Bang => "!",
            T::Ampersand => "&",
            T::Pipe => "|",
            T::Tilde => "~",
            T::Caret => "^",
            T::LessLess => "<<",
            T::GreaterGreater => ">>",
            T::Plus => "+",
            T::Minus => "-",
            T::Star => "*",
            T::StarStar => "**",
            T::Slash => "/",
            T::Percent => "%",
            T::Equal => "=",
            T::PlusEqual => "+=",
            T::MinusEqual => "-=",
            T::StarEqual => "*=",
            T::StarStarEqual => "**=",
            T::SlashEqual => "/=",
            T::PercentEqual => "%=",
            T::LessLessEqual => "<<=",
            T::GreaterGreaterEqual => ">>=",
            T::AmpersandEqual => "&=",
            T::PipeEqual => "|=",
            T::CaretEqual => "^=",
            T::If => "if",
            T::Elif => "elif",
            T::Else => "else",
            T::For => "for",
            T::While => "while",
            T::Break => "break",
            T::Continue => "continue",
            T::Pass => "pass",
            T::Return => "return",
            T::Match => "match",
            T::When => "when",
            T::As => "as",
            T::Assert => "assert",
            T::Await => "await",
            T::Breakpoint => "breakpoint",
            T::Class => "class",
            T::ClassName => "class_name",
            T::Const => "const",
            T::Enum => "enum",
            T::Extends => "extends",
            T::Func => "func",
            T::In => "in",
            T::Is => "is",
            T::Namespace => "namespace",
            T::Preload => "preload",
            T::SelfKw => "self",
            T::Signal => "signal",
            T::Static => "static",
            T::Super => "super",
            T::Trait => "trait",
            T::Var => "var",
            T::Void => "void",
            T::Yield => "yield",
            T::BracketOpen => "[",
            T::BracketClose => "]",
            T::BraceOpen => "{",
            T::BraceClose => "}",
            T::ParenthesisOpen => "(",
            T::ParenthesisClose => ")",
            T::Comma => ",",
            T::Semicolon => ";",
            T::Period => ".",
            T::PeriodPeriod => "..",
            T::PeriodPeriodPeriod => "...",
            T::Colon => ":",
            T::Dollar => "$",
            T::ForwardArrow => "->",
            T::Underscore => "_",
            T::Newline => "Newline",
            T::Indent => "Indent",
            T::Dedent => "Dedent",
            T::ConstPi => "PI",
            T::ConstTau => "TAU",
            T::ConstInf => "INF",
            T::ConstNan => "NaN",
            T::VcsConflictMarker => "VCS conflict marker",
            T::Backtick => "`",
            T::QuestionMark => "?",
            T::Error => "Error",
            T::Eof => "End of file",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Token {
    pub ty: TokenType,
    pub literal: Variant,
    pub start_line: i32,
    pub start_column: i32,
    pub end_line: i32,
    pub end_column: i32,
    pub source: String,
}

impl Token {
    pub fn new(ty: TokenType) -> Self {
        Token { ty, start_line: 1, start_column: 1, end_line: 1, end_column: 1, ..Default::default() }
    }

    pub fn debug_name(&self) -> String {
        match self.ty {
            T::Identifier => format!("identifier \"{}\"", self.source),
            _ => format!("\"{}\"", self.ty.name()),
        }
    }

    pub fn can_precede_bin_op(&self) -> bool {
        matches!(
            self.ty,
            T::Identifier
                | T::Literal
                | T::SelfKw
                | T::BracketClose
                | T::BraceClose
                | T::ParenthesisClose
                | T::ConstPi
                | T::ConstTau
                | T::ConstInf
                | T::ConstNan
        )
    }

    pub fn is_identifier(&self) -> bool {
        matches!(self.ty, T::Identifier | T::Match | T::When | T::ConstPi | T::ConstInf | T::ConstNan | T::ConstTau)
    }

    pub fn is_node_name(&self) -> bool {
        matches!(
            self.ty,
            T::Identifier
                | T::And
                | T::As
                | T::Assert
                | T::Await
                | T::Break
                | T::Breakpoint
                | T::ClassName
                | T::Class
                | T::Const
                | T::ConstPi
                | T::ConstInf
                | T::ConstNan
                | T::ConstTau
                | T::Continue
                | T::Elif
                | T::Else
                | T::Enum
                | T::Extends
                | T::For
                | T::Func
                | T::If
                | T::In
                | T::Is
                | T::Match
                | T::Namespace
                | T::Not
                | T::Or
                | T::Pass
                | T::Preload
                | T::Return
                | T::SelfKw
                | T::Signal
                | T::Static
                | T::Super
                | T::Trait
                | T::Underscore
                | T::Var
                | T::Void
                | T::While
                | T::When
                | T::Yield
        )
    }

    /// The identifier's name (`get_identifier()`).
    pub fn identifier(&self) -> String {
        self.literal.as_str().unwrap_or_default().to_string()
    }
}

const KEYWORDS: &[(&str, TokenType)] = &[
    ("as", T::As),
    ("and", T::And),
    ("assert", T::Assert),
    ("await", T::Await),
    ("break", T::Break),
    ("breakpoint", T::Breakpoint),
    ("class", T::Class),
    ("class_name", T::ClassName),
    ("const", T::Const),
    ("continue", T::Continue),
    ("elif", T::Elif),
    ("else", T::Else),
    ("enum", T::Enum),
    ("extends", T::Extends),
    ("for", T::For),
    ("func", T::Func),
    ("if", T::If),
    ("in", T::In),
    ("is", T::Is),
    ("match", T::Match),
    ("namespace", T::Namespace),
    ("not", T::Not),
    ("or", T::Or),
    ("pass", T::Pass),
    ("preload", T::Preload),
    ("return", T::Return),
    ("self", T::SelfKw),
    ("signal", T::Signal),
    ("static", T::Static),
    ("super", T::Super),
    ("trait", T::Trait),
    ("var", T::Var),
    ("void", T::Void),
    ("while", T::While),
    ("when", T::When),
    ("yield", T::Yield),
    ("INF", T::ConstInf),
    ("NAN", T::ConstNan),
    ("PI", T::ConstPi),
    ("TAU", T::ConstTau),
];

pub fn is_unicode_identifier_start(c: char) -> bool {
    c == '_' || unicode_ident::is_xid_start(c)
}

pub fn is_unicode_identifier_continue(c: char) -> bool {
    unicode_ident::is_xid_continue(c)
}

fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

fn is_hex_digit(c: char) -> bool {
    c.is_ascii_hexdigit()
}

fn is_binary_digit(c: char) -> bool {
    c == '0' || c == '1'
}

fn is_whitespace(c: char) -> bool {
    c.is_whitespace()
}

pub struct Tokenizer {
    src: Vec<char>,
    position: usize,
    start: usize,
    line: i32,
    column: i32,
    tab_size: i32,
    start_line: i32,
    start_column: i32,
    line_continuation: bool,
    multiline_mode: bool,
    error_stack: Vec<Token>,
    pending_newline: bool,
    last_token: Token,
    last_newline: Token,
    pending_indents: i32,
    indent_stack: Vec<i32>,
    indent_stack_stack: Vec<Vec<i32>>,
    paren_stack: Vec<char>,
    indent_char: char,
    pub continuation_lines: Vec<i32>,
    /// Line of each comment, and whether it is alone on its line.
    pub comments: std::collections::HashMap<i32, (String, bool)>,
}

impl Tokenizer {
    pub fn new(source: &str) -> Self {
        Tokenizer {
            src: source.chars().collect(),
            position: 0,
            start: 0,
            line: 1,
            column: 1,
            tab_size: 4,
            start_line: 1,
            start_column: 1,
            line_continuation: false,
            multiline_mode: false,
            error_stack: Vec::new(),
            pending_newline: false,
            last_token: Token::new(T::Empty),
            last_newline: Token::new(T::Empty),
            pending_indents: 0,
            indent_stack: Vec::new(),
            indent_stack_stack: Vec::new(),
            paren_stack: Vec::new(),
            indent_char: '\0',
            continuation_lines: Vec::new(),
            comments: Default::default(),
        }
    }

    pub fn set_multiline_mode(&mut self, state: bool) {
        self.multiline_mode = state;
    }

    pub fn push_expression_indented_block(&mut self) {
        self.indent_stack_stack.push(self.indent_stack.clone());
    }

    pub fn pop_expression_indented_block(&mut self) {
        if let Some(stack) = self.indent_stack_stack.pop() {
            self.indent_stack = stack;
        }
    }

    fn is_at_end(&self) -> bool {
        self.position >= self.src.len()
    }

    fn peek(&self, offset: isize) -> char {
        let i = self.position as isize + offset;
        if i >= 0 && (i as usize) < self.src.len() { self.src[i as usize] } else { '\0' }
    }

    fn indent_level(&self) -> usize {
        self.indent_stack.len()
    }

    fn advance(&mut self) -> char {
        if self.is_at_end() {
            return '\0';
        }
        self.position += 1;
        self.column += 1;
        if self.is_at_end() {
            // Add extra newline even if it's not there, to satisfy the parser.
            self.newline(true);
            // Also add needed unindent.
            self.check_indent();
        }
        self.peek(-1)
    }

    fn push_paren(&mut self, c: char) {
        self.paren_stack.push(c);
    }

    fn pop_paren(&mut self, expected: char) -> bool {
        match self.paren_stack.pop() {
            None => false,
            Some(actual) => actual == expected,
        }
    }

    fn make_token(&mut self, ty: TokenType) -> Token {
        let mut token = Token::new(ty);
        token.start_line = self.start_line;
        token.end_line = self.line;
        token.start_column = self.start_column;
        token.end_column = self.column;
        let end = self.position.min(self.src.len());
        token.source = self.src[self.start.min(end)..end].iter().collect();
        self.last_token = token.clone();
        token
    }

    fn make_literal(&mut self, literal: Variant) -> Token {
        let mut token = self.make_token(T::Literal);
        token.literal = literal;
        token
    }

    fn make_identifier(&mut self, name: String) -> Token {
        let mut token = self.make_token(T::Identifier);
        token.literal = Variant::StringName(name);
        token
    }

    fn make_error(&mut self, message: impl Into<String>) -> Token {
        let mut token = self.make_token(T::Error);
        token.literal = Variant::String(message.into());
        token
    }

    fn push_error(&mut self, message: impl Into<String>) {
        let error = self.make_error(message);
        self.error_stack.push(error);
    }

    fn push_error_token(&mut self, error: Token) {
        self.error_stack.push(error);
    }

    fn error_at_column(&mut self, message: impl Into<String>) -> Token {
        let mut error = self.make_error(message);
        error.start_column = self.column;
        error.end_column = self.column + 1;
        error
    }

    fn make_paren_error(&mut self, paren: char) -> Token {
        match self.paren_stack.last().copied() {
            None => self.make_error(format!("Closing \"{paren}\" doesn't have an opening counterpart.")),
            Some(open) => {
                let error = self.make_error(format!("Closing \"{paren}\" doesn't match the opening \"{open}\"."));
                self.paren_stack.pop();
                error
            }
        }
    }

    fn check_vcs_marker(&mut self, test: char, double_type: TokenType) -> Token {
        let mut next = 1;
        let mut chars = 2;
        while self.peek(next) == test {
            chars += 1;
            next += 1;
        }
        if chars >= 7 {
            while chars > 1 {
                self.advance();
                chars -= 1;
            }
            self.make_token(T::VcsConflictMarker)
        } else {
            self.advance();
            self.make_token(double_type)
        }
    }

    fn annotation(&mut self) -> Token {
        if is_unicode_identifier_start(self.peek(0)) {
            self.advance();
        } else {
            self.push_error("Expected annotation identifier after \"@\".");
        }
        while is_unicode_identifier_continue(self.peek(0)) {
            self.advance();
        }
        let mut annotation = self.make_token(T::Annotation);
        annotation.literal = Variant::StringName(annotation.source.clone());
        annotation
    }

    fn potential_identifier(&mut self) -> Token {
        let mut only_ascii = (self.peek(-1) as u32) < 128;
        while is_unicode_identifier_continue(self.peek(0)) {
            let c = self.advance();
            only_ascii = only_ascii && (c as u32) < 128;
        }
        let len = self.position - self.start;
        if len == 1 && self.peek(-1) == '_' {
            let mut token = self.make_token(T::Underscore);
            token.literal = Variant::String("_".into());
            return token;
        }
        let name: String = self.src[self.start..self.position].iter().collect();
        if !(2..=10).contains(&len) || !only_ascii {
            return self.make_identifier(name);
        }
        if let Some((_, ty)) = KEYWORDS.iter().find(|(k, _)| *k == name) {
            let mut kw = self.make_token(*ty);
            kw.literal = Variant::StringName(name);
            return kw;
        }
        match name.as_str() {
            "true" => self.make_literal(Variant::Bool(true)),
            "null" => self.make_literal(Variant::Nil),
            "false" => self.make_literal(Variant::Bool(false)),
            _ => self.make_identifier(name),
        }
    }

    fn newline(&mut self, make_token: bool) {
        if make_token && !self.pending_newline && !self.line_continuation {
            let mut newline = Token::new(T::Newline);
            newline.start_line = self.line;
            newline.end_line = self.line;
            newline.start_column = self.column - 1;
            newline.end_column = self.column;
            self.pending_newline = true;
            self.last_token = newline.clone();
            self.last_newline = newline;
        }
        self.line += 1;
        self.column = 1;
    }

    fn digits(&mut self, check: fn(char) -> bool, need_digits: &mut bool) {
        let mut previous_was_underscore = false;
        while check(self.peek(0)) || self.peek(0) == '_' {
            if self.peek(0) == '_' {
                if previous_was_underscore {
                    let error = self.error_at_column("Multiple underscores cannot be adjacent in a numeric literal.");
                    self.push_error_token(error);
                }
                previous_was_underscore = true;
            } else {
                *need_digits = false;
                previous_was_underscore = false;
            }
            self.advance();
        }
    }

    fn number(&mut self) -> Token {
        let mut base = 10;
        let mut has_decimal = false;
        let mut has_exponent = false;
        let mut has_error = false;
        let mut need_digits = false;
        let mut digit_check: fn(char) -> bool = is_digit;

        if (self.peek(-1) == '+' || self.peek(-1) == '-') && self.peek(0) == '0' {
            self.advance();
        }
        if self.peek(-1) == '.' {
            has_decimal = true;
        } else if self.peek(-1) == '0' {
            if self.peek(0) == 'x' || self.peek(0) == 'X' {
                base = 16;
                digit_check = is_hex_digit;
                need_digits = true;
                self.advance();
            } else if self.peek(0) == 'b' || self.peek(0) == 'B' {
                base = 2;
                digit_check = is_binary_digit;
                need_digits = true;
                self.advance();
            }
        }
        if base != 10 && self.peek(0) == '_' {
            let error = self.error_at_column(format!("Unexpected underscore after \"0{}\".", self.peek(-1)));
            self.push_error_token(error);
            has_error = true;
        }
        self.digits(digit_check, &mut need_digits);

        if self.peek(0) == '.' && self.peek(1) != '.' {
            if base == 10 && !has_decimal {
                has_decimal = true;
            } else {
                let message = if base == 10 {
                    "Cannot use a decimal point twice in a number."
                } else if base == 16 {
                    "Cannot use a decimal point in a hexadecimal number."
                } else {
                    "Cannot use a decimal point in a binary number."
                };
                let error = self.error_at_column(message);
                self.push_error_token(error);
                has_error = true;
            }
            if !has_error {
                self.advance();
                if self.peek(0) == '_' {
                    let error = self.error_at_column("Unexpected underscore after decimal point.");
                    self.push_error_token(error);
                    has_error = true;
                }
                let mut unused = false;
                self.digits(is_digit, &mut unused);
            }
        }
        if base == 10 && (self.peek(0) == 'e' || self.peek(0) == 'E') {
            has_exponent = true;
            self.advance();
            if self.peek(0) == '+' || self.peek(0) == '-' {
                self.advance();
            }
            if !is_digit(self.peek(0)) {
                let error = self.error_at_column("Expected exponent value after \"e\".");
                self.push_error_token(error);
            }
            let mut unused = false;
            self.digits(is_digit, &mut unused);
        }
        if need_digits {
            let (kind, letter) = if base == 16 { ("hexadecimal", 'x') } else { ("binary", 'b') };
            return self.error_at_column(format!("Expected {kind} digit after \"0{letter}\"."));
        }
        if !has_error && has_decimal && self.peek(0) == '.' && self.peek(1) != '.' {
            let error = self.error_at_column("Cannot use a decimal point twice in a number.");
            self.push_error_token(error);
        } else if is_unicode_identifier_start(self.peek(0)) || is_unicode_identifier_continue(self.peek(0)) {
            self.push_error("Invalid numeric notation.");
        }

        let number: String = self.src[self.start..self.position].iter().filter(|c| **c != '_').collect();
        let value = if base == 16 || base == 2 {
            let negative = number.starts_with('-');
            let digits = number.trim_start_matches(['+', '-']);
            let digits = &digits[2.min(digits.len())..];
            let v = i64::from_str_radix(digits, base).unwrap_or(0);
            Variant::Int(if negative { -v } else { v })
        } else if has_decimal || has_exponent {
            Variant::Float(number.parse::<f64>().unwrap_or_else(|_| {
                let fixed = if number.ends_with('.') { format!("{number}0") } else { number.clone() };
                fixed.parse().unwrap_or(0.0)
            }))
        } else {
            Variant::Int(number.parse::<i64>().unwrap_or(0))
        };
        self.make_literal(value)
    }

    fn string(&mut self) -> Token {
        #[derive(PartialEq)]
        enum Kind {
            Regular,
            Name,
            NodePath,
        }
        let mut is_raw = false;
        let mut is_multiline = false;
        let mut kind = Kind::Regular;
        match self.peek(-1) {
            'r' => {
                is_raw = true;
                self.advance();
            }
            '&' => {
                kind = Kind::Name;
                self.advance();
            }
            '^' => {
                kind = Kind::NodePath;
                self.advance();
            }
            _ => {}
        }
        let quote = self.peek(-1);
        if self.peek(0) == quote && self.peek(1) == quote {
            is_multiline = true;
            self.advance();
            self.advance();
        }

        let mut result = String::new();
        let mut prev: u32 = 0;
        let mut prev_pos = 0;
        loop {
            if self.is_at_end() {
                return self.make_error("Unterminated string.");
            }
            let ch = self.peek(0);
            let cu = ch as u32;
            if cu == 0x200E || cu == 0x200F || (0x202A..=0x202E).contains(&cu) || (0x2066..=0x2069).contains(&cu) {
                let message = if is_raw {
                    "Invisible text direction control character present in the string, use regular string literal instead of r-string.".to_string()
                } else {
                    format!("Invisible text direction control character present in the string, escape it (\"\\u{:x}\") to avoid confusion.", cu)
                };
                let error = self.error_at_column(message);
                self.push_error_token(error);
            }
            if ch == '\\' {
                self.advance();
                if self.is_at_end() {
                    return self.make_error("Unterminated string.");
                }
                if is_raw {
                    if self.peek(0) == quote {
                        self.advance();
                        if self.is_at_end() {
                            return self.make_error("Unterminated string.");
                        }
                        result.push('\\');
                        result.push(quote);
                    } else if self.peek(0) == '\\' {
                        self.advance();
                        if self.is_at_end() {
                            return self.make_error("Unterminated string.");
                        }
                        result.push_str("\\\\");
                    } else {
                        result.push('\\');
                    }
                } else {
                    let code = self.peek(0);
                    self.advance();
                    if self.is_at_end() {
                        return self.make_error("Unterminated string.");
                    }
                    let mut escaped: u32 = 0;
                    let mut valid_escape = true;
                    match code {
                        'a' => escaped = 7,
                        'b' => escaped = 8,
                        'f' => escaped = 12,
                        'n' => escaped = 10,
                        'r' => escaped = 13,
                        't' => escaped = 9,
                        'v' => escaped = 11,
                        '\'' => escaped = '\'' as u32,
                        '"' => escaped = '"' as u32,
                        '\\' => escaped = '\\' as u32,
                        'U' | 'u' => {
                            let hex_len = if code == 'U' { 6 } else { 4 };
                            for _ in 0..hex_len {
                                if self.is_at_end() {
                                    return self.make_error("Unterminated string.");
                                }
                                match self.peek(0).to_digit(16) {
                                    Some(v) => {
                                        escaped = (escaped << 4) | v;
                                        self.advance();
                                    }
                                    None => {
                                        let error = self.error_at_column("Invalid hexadecimal digit in unicode escape sequence.");
                                        self.push_error_token(error);
                                        valid_escape = false;
                                        break;
                                    }
                                }
                            }
                        }
                        '\r' if self.peek(0) != '\n' => {
                            result.push(ch);
                            self.advance();
                            valid_escape = false;
                        }
                        '\r' | '\n' => {
                            self.newline(false);
                            valid_escape = false;
                        }
                        _ => {
                            let mut error = self.make_error("Invalid escape in string.");
                            error.start_column = self.column - 2;
                            self.push_error_token(error);
                            valid_escape = false;
                        }
                    }
                    if valid_escape {
                        if escaped & 0xfffffc00 == 0xd800 {
                            if prev == 0 {
                                prev = escaped;
                                prev_pos = self.column - 2;
                                continue;
                            } else {
                                let mut error = self.make_error("Invalid UTF-16 sequence in string, unpaired lead surrogate.");
                                error.start_column = self.column - 2;
                                self.push_error_token(error);
                                valid_escape = false;
                                prev = 0;
                            }
                        } else if escaped & 0xfffffc00 == 0xdc00 {
                            if prev == 0 {
                                let mut error = self.make_error("Invalid UTF-16 sequence in string, unpaired trail surrogate.");
                                error.start_column = self.column - 2;
                                self.push_error_token(error);
                                valid_escape = false;
                            } else {
                                escaped = (prev << 10) + escaped - ((0xd800 << 10) + 0xdc00 - 0x10000);
                                prev = 0;
                            }
                        }
                        if prev != 0 {
                            let mut error = self.make_error("Invalid UTF-16 sequence in string, unpaired lead surrogate.");
                            error.start_column = prev_pos;
                            self.push_error_token(error);
                            prev = 0;
                        }
                    }
                    if valid_escape {
                        if let Some(c) = char::from_u32(escaped) {
                            result.push(c);
                        }
                    }
                }
            } else if ch == quote {
                if prev != 0 {
                    let mut error = self.make_error("Invalid UTF-16 sequence in string, unpaired lead surrogate");
                    error.start_column = prev_pos;
                    self.push_error_token(error);
                    prev = 0;
                }
                self.advance();
                if is_multiline {
                    if self.peek(0) == quote && self.peek(1) == quote {
                        self.advance();
                        self.advance();
                        break;
                    } else {
                        result.push(quote);
                    }
                } else {
                    break;
                }
            } else {
                if prev != 0 {
                    let mut error = self.make_error("Invalid UTF-16 sequence in string, unpaired lead surrogate");
                    error.start_column = prev_pos;
                    self.push_error_token(error);
                    prev = 0;
                }
                result.push(ch);
                self.advance();
                if ch == '\n' {
                    self.newline(false);
                }
            }
        }
        if prev != 0 {
            let mut error = self.make_error("Invalid UTF-16 sequence in string, unpaired lead surrogate");
            error.start_column = prev_pos;
            self.push_error_token(error);
        }
        let value = match kind {
            Kind::Name => Variant::StringName(result),
            Kind::NodePath => Variant::NodePath(result),
            Kind::Regular => Variant::String(result),
        };
        self.make_literal(value)
    }

    fn skip_comment(&mut self, alone: bool) {
        let mut comment = String::new();
        while self.peek(0) != '\n' && !self.is_at_end() {
            comment.push(self.advance());
        }
        self.comments.insert(self.line, (comment, alone));
    }

    fn check_indent(&mut self) {
        if self.is_at_end() {
            self.pending_indents -= self.indent_level() as i32;
            self.indent_stack.clear();
            return;
        }
        loop {
            let current_indent_char = self.peek(0);
            let mut indent_count = 0;
            if !matches!(current_indent_char, ' ' | '\t' | '\r' | '\n' | '#') {
                if self.line_continuation || self.multiline_mode {
                    return;
                }
                self.pending_indents -= self.indent_level() as i32;
                self.indent_stack.clear();
                return;
            }
            if self.peek(0) == '\r' {
                self.advance();
                if self.peek(0) != '\n' {
                    self.push_error("Stray carriage return character in source code.");
                }
            }
            if self.peek(0) == '\n' {
                self.advance();
                self.newline(false);
                continue;
            }
            let mut mixed = false;
            while !self.is_at_end() {
                let space = self.peek(0);
                if space == '\t' {
                    indent_count += self.tab_size;
                } else if space == ' ' {
                    indent_count += 1;
                } else {
                    break;
                }
                mixed = mixed || space != current_indent_char;
                self.advance();
            }
            if self.is_at_end() {
                self.pending_indents -= self.indent_level() as i32;
                self.indent_stack.clear();
                return;
            }
            if self.peek(0) == '\r' {
                self.advance();
                if self.peek(0) != '\n' {
                    self.push_error("Stray carriage return character in source code.");
                }
            }
            if self.peek(0) == '\n' {
                self.advance();
                self.newline(false);
                continue;
            }
            if self.peek(0) == '#' {
                self.skip_comment(true);
                if self.is_at_end() {
                    self.pending_indents -= self.indent_level() as i32;
                    self.indent_stack.clear();
                    return;
                }
                self.advance();
                self.newline(false);
                continue;
            }
            if mixed && !self.line_continuation && !self.multiline_mode {
                let mut error = self.make_error("Mixed use of tabs and spaces for indentation.");
                error.start_line = self.line;
                error.start_column = 1;
                self.push_error_token(error);
            }
            if self.line_continuation || self.multiline_mode {
                return;
            }
            if self.indent_char == '\0' {
                self.indent_char = current_indent_char;
            } else if current_indent_char != self.indent_char {
                let name = |c: char| if c == ' ' { "space" } else { "tab" };
                let mut error = self.make_error(format!(
                    "Used {} character for indentation instead of {} as used before in the file.",
                    name(current_indent_char),
                    name(self.indent_char)
                ));
                error.start_line = self.line;
                error.start_column = 1;
                self.push_error_token(error);
            }
            let previous_indent = self.indent_stack.last().copied().unwrap_or(0);
            if indent_count == previous_indent {
                return;
            }
            if indent_count > previous_indent {
                self.indent_stack.push(indent_count);
                self.pending_indents += 1;
            } else {
                if self.indent_level() == 0 {
                    self.push_error("Tokenizer bug: trying to dedent without previous indent.");
                    return;
                }
                while self.indent_stack.last().is_some_and(|i| *i > indent_count) {
                    self.indent_stack.pop();
                    self.pending_indents -= 1;
                }
                let top = self.indent_stack.last().copied();
                if (top.is_some() && top != Some(indent_count)) || (top.is_none() && indent_count != 0) {
                    let mut error = self.make_error("Unindent doesn't match the previous indentation level.");
                    error.start_line = self.line;
                    error.start_column = 1;
                    error.end_column = self.column + 1;
                    self.push_error_token(error);
                    self.indent_stack.push(indent_count);
                }
            }
            break;
        }
    }

    fn skip_whitespace(&mut self) {
        if self.pending_indents != 0 {
            return;
        }
        let is_bol = self.column == 1;
        if is_bol {
            self.check_indent();
            return;
        }
        loop {
            match self.peek(0) {
                ' ' | '\t' => {
                    self.advance();
                }
                '\r' => {
                    self.advance();
                    if self.peek(0) != '\n' {
                        self.push_error("Stray carriage return character in source code.");
                        return;
                    }
                }
                '\n' => {
                    self.advance();
                    self.newline(!is_bol);
                    self.check_indent();
                }
                '#' => {
                    self.skip_comment(is_bol);
                    if self.is_at_end() {
                        return;
                    }
                    self.advance();
                    self.newline(!is_bol);
                    self.check_indent();
                }
                _ => return,
            }
        }
    }

    pub fn scan(&mut self) -> Token {
        if let Some(error) = self.error_stack.pop() {
            return error;
        }
        self.skip_whitespace();
        if self.pending_newline {
            self.pending_newline = false;
            if !self.multiline_mode {
                return self.last_newline.clone();
            }
        }
        if let Some(error) = self.error_stack.pop() {
            return error;
        }
        self.start = self.position;
        self.start_line = self.line;
        self.start_column = self.column;

        if self.pending_indents != 0 {
            self.start = self.start.saturating_sub((self.start_column - 1) as usize);
            self.start_column = 1;
            if self.pending_indents > 0 {
                self.pending_indents -= 1;
                return self.make_token(T::Indent);
            } else {
                self.pending_indents += 1;
                let mut dedent = self.make_token(T::Dedent);
                dedent.end_column += 1;
                return dedent;
            }
        }
        if self.is_at_end() {
            return self.make_token(T::Eof);
        }
        let c = self.advance();
        if c == '\\' {
            if self.peek(0) == '\r' {
                if self.peek(1) != '\n' {
                    return self.make_error("Unexpected carriage return character.");
                }
                self.advance();
            }
            if self.peek(0) != '\n' {
                return self.make_error("Expected new line after \"\\\".");
            }
            self.advance();
            self.newline(false);
            self.line_continuation = true;
            self.skip_whitespace();
            self.continuation_lines.push(self.line);
            return self.scan();
        }
        self.line_continuation = false;

        if is_digit(c) {
            return self.number();
        } else if c == 'r' && (self.peek(0) == '"' || self.peek(0) == '\'') {
            return self.string();
        } else if is_unicode_identifier_start(c) {
            return self.potential_identifier();
        }

        match c {
            '"' | '\'' => self.string(),
            '@' => self.annotation(),
            '~' => self.make_token(T::Tilde),
            ',' => self.make_token(T::Comma),
            ':' => self.make_token(T::Colon),
            ';' => self.make_token(T::Semicolon),
            '$' => self.make_token(T::Dollar),
            '?' => self.make_token(T::QuestionMark),
            '`' => self.make_token(T::Backtick),
            '(' => {
                self.push_paren('(');
                self.make_token(T::ParenthesisOpen)
            }
            '[' => {
                self.push_paren('[');
                self.make_token(T::BracketOpen)
            }
            '{' => {
                self.push_paren('{');
                self.make_token(T::BraceOpen)
            }
            ')' | ']' | '}' => {
                let (open, ty) = match c {
                    ')' => ('(', T::ParenthesisClose),
                    ']' => ('[', T::BracketClose),
                    _ => ('{', T::BraceClose),
                };
                // pop_paren pops even on mismatch, before make_paren_error
                // looks at what is left: as in Godot.
                if !self.pop_paren(open) {
                    return self.make_paren_error(c);
                }
                self.make_token(ty)
            }
            '!' => {
                if self.peek(0) == '=' {
                    self.advance();
                    self.make_token(T::BangEqual)
                } else {
                    self.make_token(T::Bang)
                }
            }
            '.' => {
                if self.peek(0) == '.' {
                    self.advance();
                    if self.peek(0) == '.' {
                        self.advance();
                        return self.make_token(T::PeriodPeriodPeriod);
                    }
                    self.make_token(T::PeriodPeriod)
                } else if is_digit(self.peek(0)) {
                    self.number()
                } else {
                    self.make_token(T::Period)
                }
            }
            '+' => {
                if self.peek(0) == '=' {
                    self.advance();
                    self.make_token(T::PlusEqual)
                } else if is_digit(self.peek(0)) && !self.last_token.can_precede_bin_op() {
                    self.number()
                } else {
                    self.make_token(T::Plus)
                }
            }
            '-' => {
                if self.peek(0) == '=' {
                    self.advance();
                    self.make_token(T::MinusEqual)
                } else if is_digit(self.peek(0)) && !self.last_token.can_precede_bin_op() {
                    self.number()
                } else if self.peek(0) == '>' {
                    self.advance();
                    self.make_token(T::ForwardArrow)
                } else {
                    self.make_token(T::Minus)
                }
            }
            '*' => {
                if self.peek(0) == '=' {
                    self.advance();
                    self.make_token(T::StarEqual)
                } else if self.peek(0) == '*' {
                    if self.peek(1) == '=' {
                        self.advance();
                        self.advance();
                        return self.make_token(T::StarStarEqual);
                    }
                    self.advance();
                    self.make_token(T::StarStar)
                } else {
                    self.make_token(T::Star)
                }
            }
            '/' => self.one_or_equal(T::Slash, T::SlashEqual),
            '%' => self.one_or_equal(T::Percent, T::PercentEqual),
            '^' => {
                if self.peek(0) == '=' {
                    self.advance();
                    self.make_token(T::CaretEqual)
                } else if self.peek(0) == '"' || self.peek(0) == '\'' {
                    self.string()
                } else {
                    self.make_token(T::Caret)
                }
            }
            '&' => {
                if self.peek(0) == '&' {
                    self.advance();
                    self.make_token(T::AmpersandAmpersand)
                } else if self.peek(0) == '=' {
                    self.advance();
                    self.make_token(T::AmpersandEqual)
                } else if self.peek(0) == '"' || self.peek(0) == '\'' {
                    self.string()
                } else {
                    self.make_token(T::Ampersand)
                }
            }
            '|' => {
                if self.peek(0) == '|' {
                    self.advance();
                    self.make_token(T::PipePipe)
                } else if self.peek(0) == '=' {
                    self.advance();
                    self.make_token(T::PipeEqual)
                } else {
                    self.make_token(T::Pipe)
                }
            }
            '=' => {
                if self.peek(0) == '=' {
                    self.check_vcs_marker('=', T::EqualEqual)
                } else {
                    self.make_token(T::Equal)
                }
            }
            '<' => {
                if self.peek(0) == '=' {
                    self.advance();
                    self.make_token(T::LessEqual)
                } else if self.peek(0) == '<' {
                    if self.peek(1) == '=' {
                        self.advance();
                        self.advance();
                        self.make_token(T::LessLessEqual)
                    } else {
                        self.check_vcs_marker('<', T::LessLess)
                    }
                } else {
                    self.make_token(T::Less)
                }
            }
            '>' => {
                if self.peek(0) == '=' {
                    self.advance();
                    self.make_token(T::GreaterEqual)
                } else if self.peek(0) == '>' {
                    if self.peek(1) == '=' {
                        self.advance();
                        self.advance();
                        self.make_token(T::GreaterGreaterEqual)
                    } else {
                        self.check_vcs_marker('>', T::GreaterGreater)
                    }
                } else {
                    self.make_token(T::Greater)
                }
            }
            _ => {
                if is_whitespace(c) {
                    self.make_error(format!("Invalid white space character U+{:04X}.", c as u32))
                } else {
                    self.make_error(format!("Invalid character \"{}\" (U+{:04X}).", c, c as u32))
                }
            }
        }
    }

    fn one_or_equal(&mut self, one: TokenType, with_equal: TokenType) -> Token {
        if self.peek(0) == '=' {
            self.advance();
            self.make_token(with_equal)
        } else {
            self.make_token(one)
        }
    }
}
