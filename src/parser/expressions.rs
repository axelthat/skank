use super::Parser;
use crate::ast::{Node, NodeIndex};
use crate::token::TokenKind;

impl Parser<'_> {
    pub(super) fn parse_expression(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        let node = match token.kind {
            TokenKind::IntegerLiteral => Node::IntegerLiteral,
            TokenKind::FloatLiteral => Node::FloatLiteral,
            _ => {
                self.report_expected("an expression", None);
                return None;
            }
        };

        self.advance()?;
        Some(self.tree.add_node(node, token.span))
    }
}
