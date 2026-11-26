use super::Parser;
use crate::ast::NodeIndex;
use crate::token::TokenKind;

impl Parser<'_> {
    pub(super) fn parse_statement(&mut self) -> Option<NodeIndex> {
        match self.current_token.kind {
            TokenKind::Let => self.parse_variable_declaration(),
            TokenKind::Identifier => self.parse_assignment_statement(),
            _ => {
                self.report_expected("a statement", None);
                None
            }
        }
    }
}
