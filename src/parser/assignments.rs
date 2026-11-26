use super::Parser;
use crate::ast::{AssignmentOperator, AssignmentStatement, Node, NodeIndex};
use crate::token::{Span, TokenKind};

impl Parser<'_> {
    /// Parses `name op value;`, where `op` is `=` or a compound assignment operator.
    pub(super) fn parse_assignment_statement(&mut self) -> Option<NodeIndex> {
        let target_token = self.current_token;
        debug_assert_eq!(target_token.kind, TokenKind::Identifier);
        self.advance()?;
        let target = self
            .tree
            .add_node(Node::IdentifierReference, target_token.span);

        let operator_kind = self.current_token.kind;
        if !operator_kind.is_assignment_operator() {
            self.report_expected("an assignment operator, such as `=`", None);
            return None;
        }
        let operator = AssignmentOperator::from_token(operator_kind);
        self.advance()?;

        let value = self.parse_expression()?;
        let semicolon = self.expect(TokenKind::Semicolon)?;

        let statement = AssignmentStatement {
            target,
            operator,
            value,
        };
        let span = Span {
            start: target_token.span.start,
            end: semicolon.span.end,
        };
        Some(
            self.tree
                .add_node(Node::AssignmentStatement(statement), span),
        )
    }
}
