use super::Parser;
use crate::ast::{Node, NodeIndex, VariableDeclaration};
use crate::token::{Span, TokenKind};

impl Parser<'_> {
    /// Parses `let [mut] name [: Type] = init;`.
    pub(super) fn parse_variable_declaration(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Let);
        let start = self.current_token.span.start;
        self.advance()?;

        let mutable = self.current_token.kind == TokenKind::Mut;
        if mutable {
            self.advance()?;
        }

        let binding = self.parse_binding_identifier("a variable name")?;

        let mut type_annotation = NodeIndex::NULL;
        if self.current_token.kind == TokenKind::Colon {
            self.advance()?;
            type_annotation = self.parse_type()?;
        }

        self.expect(
            TokenKind::Assign,
            "`=` to initialize the variable",
            Some("Every variable needs an initial value, such as `let a = 0;`"),
        )?;
        let init = self.parse_expression()?;

        let semicolon = self.expect(
            TokenKind::Semicolon,
            "`;` after the variable declaration",
            None,
        )?;

        let declaration = VariableDeclaration {
            mutable,
            binding,
            type_annotation,
            init,
        };
        let span = Span {
            start,
            end: semicolon.span.end,
        };
        Some(
            self.tree
                .add_node(Node::VariableDeclaration(declaration), span),
        )
    }
}
