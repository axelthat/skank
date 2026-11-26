use super::Binder;
use crate::ast::{AssignmentExpression, AssignmentOperator};

impl Binder<'_, '_> {
    /// Resolves the assigned name and every name the value reads, in source order. The target
    /// is assigned, and also read by a compound assignment such as `+=`, but not by `=`.
    pub(super) fn bind_assignment_expression(&mut self, expression: AssignmentExpression) {
        if let Some(symbol) = self.resolve(expression.target) {
            self.mark_assigned(symbol);
            if expression.operator != AssignmentOperator::Assign {
                self.mark_read(symbol);
            }
        }
        self.bind_expression(expression.value);
    }
}
