use super::Binder;
use crate::ast::AssignmentStatement;

impl Binder<'_, '_> {
    /// Resolves the assigned name and every name the value reads, in source order.
    pub(super) fn bind_assignment_statement(&mut self, statement: AssignmentStatement) {
        self.bind_expression(statement.target);
        self.bind_expression(statement.value);
    }
}
