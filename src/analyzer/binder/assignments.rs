use super::Binder;
use crate::analyzer::assignment_root;
use crate::analyzer::semantic::SymbolId;
use crate::ast::{AssignmentExpression, AssignmentOperator, Node};

impl Binder<'_, '_> {
    /// Resolves the assigned name and every name the value reads, in source order. The target
    /// is assigned, and also read by a compound assignment such as `+=`, but not by `=`.
    ///
    /// Assigning to a field, as in `a.b.c = 1`, assigns to its root `a`, which must be a
    /// mutable variable or `self`. Any other root, such as a call, is bound as it is, and the
    /// checker reports it.
    pub(super) fn bind_assignment_expression(&mut self, expression: AssignmentExpression) {
        let root = assignment_root(self.tree, expression.target);
        let symbol = match *self.tree.node(root) {
            Node::IdentifierReference => self.resolve(root),
            Node::SelfExpression => self.resolve_self(root),
            _ => {
                self.bind_expression(root);
                None
            }
        };
        if let Some(symbol) = symbol {
            self.mark_assigned_target(symbol, expression.operator);
        }
        self.bind_expression(expression.value);
    }

    fn mark_assigned_target(&mut self, symbol: SymbolId, operator: AssignmentOperator) {
        self.mark_assigned(symbol);
        if operator != AssignmentOperator::Assign {
            self.mark_read(symbol);
        }
    }
}
