use super::Parser;
use crate::ast::{Node, NodeIndex};
use crate::token::TokenKind;

impl Parser<'_> {
    pub(super) fn parse_binding_identifier(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        if token.kind != TokenKind::Identifier {
            if token.kind.is_keyword() {
                let message = format!(
                    "`{}` is a reserved keyword and cannot be used as a name",
                    token.text(self.tree.source())
                );
                self.report(token.span, message, Some("Choose a different name"));
            } else {
                self.report_expected("a variable name", None);
            }
            return None;
        }

        self.advance()?;
        Some(self.tree.add_node(Node::BindingIdentifier, token.span))
    }
}
