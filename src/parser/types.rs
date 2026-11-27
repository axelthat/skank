use super::{AMPERSAND_HELP, Parser};
use crate::ast::{Node, NodeIndex};
use crate::token::TokenKind;

impl Parser<'_> {
    /// Parses a type: a primitive type, the name of a struct, or `Self`.
    pub(super) fn parse_type(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        let node = match token.kind {
            TokenKind::Float64 => Node::Float64Type,
            TokenKind::Bool => Node::BoolType,
            TokenKind::String => Node::StringType,
            TokenKind::Identifier => Node::TypeReference,
            TokenKind::SelfType => Node::SelfType,
            TokenKind::Ampersand => {
                self.report(
                    token.span,
                    "A type cannot be a reference".to_owned(),
                    Some(AMPERSAND_HELP),
                );
                return None;
            }
            _ => {
                self.report_expected(
                    "a type",
                    Some("The types are `Float64`, `Bool`, `String` and the structs"),
                );
                return None;
            }
        };

        self.advance()?;
        Some(self.tree.add_node(node, token.span))
    }
}
