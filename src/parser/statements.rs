use super::{Context, Parser};
use crate::ast::{ExpressionStatement, Node, NodeIndex, ReturnStatement};
use crate::token::{Span, TokenKind};

impl Parser<'_> {
    pub(super) fn parse_statement(&mut self) -> Option<NodeIndex> {
        match self.current_token.kind {
            TokenKind::Let => self.parse_variable_declaration(),
            TokenKind::Fn => self.parse_function_declaration(),
            TokenKind::Return => self.parse_return_statement(),
            TokenKind::Struct | TokenKind::Impl => self.parse_nested_type_declaration(),
            _ => self.parse_expression_statement(),
        }
    }

    /// Parses a `struct` or `impl` declaration in a function body, which is reported because
    /// they are only allowed at the top level. It is still parsed, as yuku does, so that
    /// parsing resumes after it.
    fn parse_nested_type_declaration(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        let is_struct = token.kind == TokenKind::Struct;
        let message = if is_struct {
            "A struct can only be declared at the top level"
        } else {
            "An impl block can only be declared at the top level"
        };
        self.report(
            token.span,
            message.to_owned(),
            Some("Move it out of the function"),
        );
        if is_struct {
            self.parse_struct_declaration()
        } else {
            self.parse_impl_declaration()
        }
    }

    /// Parses `expression;`, which includes assignments such as `a += 1;`.
    fn parse_expression_statement(&mut self) -> Option<NodeIndex> {
        let expression = self.parse_expression()?;
        let semicolon = self.expect(TokenKind::Semicolon, "`;` after the expression", None)?;
        let span = Span {
            start: self.tree.span(expression).start,
            end: semicolon.span.end,
        };
        let statement = ExpressionStatement { expression };
        Some(
            self.tree
                .add_node(Node::ExpressionStatement(statement), span),
        )
    }

    /// Parses `return [argument];`.
    fn parse_return_statement(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Return);
        let start = self.current_token.span.start;
        // The statement is still parsed, as yuku does, so its argument is checked too.
        if !self.context.contains(Context::IN_FUNCTION) {
            self.report(
                self.current_token.span,
                "`return` can only be used inside a function".to_owned(),
                Some("Remove the `return` statement"),
            );
        }
        self.advance()?;

        let mut argument = NodeIndex::NULL;
        if self.current_token.kind != TokenKind::Semicolon {
            argument = self.parse_expression()?;
        }
        let semicolon =
            self.expect(TokenKind::Semicolon, "`;` after the return statement", None)?;

        let span = Span {
            start,
            end: semicolon.span.end,
        };
        let statement = ReturnStatement { argument };
        Some(self.tree.add_node(Node::ReturnStatement(statement), span))
    }
}
