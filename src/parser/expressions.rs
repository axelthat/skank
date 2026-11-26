use super::Parser;
use crate::ast::{
    BinaryExpression, BinaryOperator, Node, NodeIndex, ParenthesizedExpression, UnaryExpression,
    UnaryOperator,
};
use crate::token::{Precedence, Span, TokenKind};

impl Parser<'_> {
    pub(super) fn parse_expression(&mut self) -> Option<NodeIndex> {
        self.parse_expression_with(Precedence::LOWEST)
    }

    /// Parses an expression whose binary operators all bind at least as tightly as
    /// `min_precedence`. A looser operator ends the expression and is left for the caller.
    fn parse_expression_with(&mut self, min_precedence: u8) -> Option<NodeIndex> {
        let mut left = self.parse_prefix()?;
        // The precedence of the operator that produced `left`, or zero when `left` is the prefix.
        let mut left_precedence = 0;

        loop {
            let operator_kind = self.current_token.kind;
            let precedence = operator_kind.precedence();
            // a precedence of zero marks a token that is not a binary operator
            if precedence == 0 || precedence < min_precedence {
                return Some(left);
            }
            // Comparisons do not associate, as in Rust: `a < b < c` is rejected rather than
            // read as `(a < b) < c`. A parenthesized comparison is a prefix, so it can still be
            // compared.
            if precedence == Precedence::COMPARISON && left_precedence == Precedence::COMPARISON {
                self.report(
                    self.current_token.span,
                    "Comparison operators cannot be chained".to_owned(),
                    Some("Split the comparison in two, such as `a < b && b < c`"),
                );
                return None;
            }
            left = self.parse_binary_expression(left, operator_kind, precedence)?;
            left_precedence = precedence;
        }
    }

    fn parse_binary_expression(
        &mut self,
        left: NodeIndex,
        operator_kind: TokenKind,
        precedence: u8,
    ) -> Option<NodeIndex> {
        let operator = BinaryOperator::from_token(operator_kind);
        self.advance()?;

        // Every binary operator is left-associative, so an operator of the same precedence
        // in the right operand must end it: `1 - 2 - 3` is `(1 - 2) - 3`.
        let right = self.parse_expression_with(precedence + 1)?;

        let span = Span {
            start: self.tree.span(left).start,
            end: self.tree.span(right).end,
        };
        let expression = BinaryExpression {
            left,
            right,
            operator,
        };
        Some(self.tree.add_node(Node::BinaryExpression(expression), span))
    }

    /// Parses an expression that does not start with an operand: a literal, a name, a prefix
    /// operation, or a parenthesized expression.
    fn parse_prefix(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        let node = match token.kind {
            TokenKind::IntegerLiteral => Node::IntegerLiteral,
            TokenKind::FloatLiteral => Node::FloatLiteral,
            TokenKind::True | TokenKind::False => Node::BooleanLiteral,
            TokenKind::StringLiteral => Node::StringLiteral,
            TokenKind::Identifier => Node::IdentifierReference,
            TokenKind::Minus | TokenKind::LogicalNot => return self.parse_unary_expression(),
            TokenKind::LeftParen => return self.parse_parenthesized_expression(),
            TokenKind::StringHead => return self.parse_string_interpolation(),
            _ => {
                self.report_expected("an expression", None);
                return None;
            }
        };

        self.advance()?;
        Some(self.tree.add_node(node, token.span))
    }

    fn parse_unary_expression(&mut self) -> Option<NodeIndex> {
        let operator_token = self.current_token;
        let operator = UnaryOperator::from_token(operator_token.kind);
        self.advance()?;

        // No binary operator binds as tightly as a prefix one, so the argument stops at the
        // first binary operator: `-2 * 3` is `(-2) * 3`.
        let argument = self.parse_expression_with(Precedence::UNARY)?;

        let span = Span {
            start: operator_token.span.start,
            end: self.tree.span(argument).end,
        };
        let expression = UnaryExpression { argument, operator };
        Some(self.tree.add_node(Node::UnaryExpression(expression), span))
    }

    fn parse_parenthesized_expression(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::LeftParen);
        let start = self.current_token.span.start;
        self.advance()?;

        let expression = self.parse_expression()?;
        let right_paren = self.expect(TokenKind::RightParen)?;

        let span = Span {
            start,
            end: right_paren.span.end,
        };
        let expression = ParenthesizedExpression { expression };
        Some(
            self.tree
                .add_node(Node::ParenthesizedExpression(expression), span),
        )
    }
}
