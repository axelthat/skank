use super::Parser;
use crate::ast::{AssignmentExpression, AssignmentOperator, Node, NodeIndex};
use crate::token::Span;

impl Parser<'_> {
    /// Parses the rest of `name op value` from the operator, where `op` is `=` or a compound
    /// assignment operator, given the already parsed `target`. Only a name or a member access
    /// can be assigned to, and the analyzer accepts a member access only when it names a field.
    pub(super) fn parse_assignment_expression(
        &mut self,
        target: NodeIndex,
        precedence: u8,
    ) -> Option<NodeIndex> {
        debug_assert!(self.current_token.kind.is_assignment_operator());
        if !matches!(
            self.tree.node(target),
            Node::IdentifierReference | Node::MemberExpression(_)
        ) {
            self.report(
                self.tree.span(target),
                "Invalid assignment target".to_owned(),
                Some("Only a variable or a field can be assigned to"),
            );
            return None;
        }

        let operator = AssignmentOperator::from_token(self.current_token.kind);
        self.advance()?;

        // Assignment is right-associative, so the value is parsed at the same precedence: in
        // `a = b = 1`, the value is `b = 1`, which the analyzer rejects, because an assignment
        // produces no value.
        let value = self.parse_expression_with(precedence)?;

        let span = Span {
            start: self.tree.span(target).start,
            end: self.tree.span(value).end,
        };
        let expression = AssignmentExpression {
            target,
            operator,
            value,
        };
        Some(
            self.tree
                .add_node(Node::AssignmentExpression(expression), span),
        )
    }
}
