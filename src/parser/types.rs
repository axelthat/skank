use super::Parser;
use crate::ast::{Node, NodeIndex};
use crate::token::TokenKind;

impl Parser<'_> {
    pub(super) fn parse_type(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        let node = match token.kind {
            TokenKind::Float64 => Node::Float64Type,
            TokenKind::Bool => Node::BoolType,
            TokenKind::String => Node::StringType,
            _ => {
                self.report_expected(
                    "a type",
                    Some("The types are `Float64`, `Bool` and `String`"),
                );
                return None;
            }
        };

        self.advance()?;
        Some(self.tree.add_node(node, token.span))
    }
}
