//! Port of `gdscript_analyzer.cpp`: not started yet.

use crate::parser::Parser;

pub struct Analyzer<'a> {
    pub p: &'a mut Parser,
}

impl<'a> Analyzer<'a> {
    pub fn new(p: &'a mut Parser) -> Self {
        Analyzer { p }
    }
    pub fn analyze(&mut self) {}
}
