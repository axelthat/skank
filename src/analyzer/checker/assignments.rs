use super::Checker;
use crate::analyzer::semantic::Type;
use crate::ast::{AssignmentOperator, AssignmentStatement};
use crate::token::Span;

impl Checker<'_, '_> {
    /// Checks that the assigned variable is mutable and that the value fits it. A compound
    /// assignment such as `+=` takes two Float64 operands, as its arithmetic operator does, and
    /// `+=` also takes two String operands, as `+` does.
    pub(super) fn check_assignment_statement(&mut self, statement: AssignmentStatement) {
        let value_type = self.check_expression(statement.value);

        // The binder has reported an unresolved name already.
        let symbol = self.semantic.node_symbol(statement.target);
        if symbol.is_null() {
            return;
        }

        if !self.semantic.symbol(symbol).mutable {
            let name = self.tree.text(statement.target);
            self.report(
                self.tree.span(statement.target),
                format!("Cannot assign to `{name}`, because it is not mutable"),
                Some("Declare the variable with `let mut`"),
            );
        }

        // References only resolve to earlier declarations, whose types are checked already.
        let target_type = self.semantic.symbol_type(symbol);
        debug_assert_ne!(target_type, Type::Unresolved);

        if statement.operator == AssignmentOperator::Assign {
            self.check_assignable(value_type, target_type, statement.value);
            return;
        }

        if target_type == Type::Error || value_type == Type::Error {
            return;
        }
        if target_type == Type::Float64 && value_type == Type::Float64 {
            return;
        }
        if statement.operator == AssignmentOperator::AddAssign
            && target_type == Type::String
            && value_type == Type::String
        {
            return;
        }
        let operator = statement.operator.to_token().lexeme();
        let operator = operator.expect("operators have fixed text");
        let span = Span {
            start: self.tree.span(statement.target).start,
            end: self.tree.span(statement.value).end,
        };
        self.report(
            span,
            format!(
                "Operator `{operator}` cannot be applied to types `{}` and `{}`",
                target_type.name(),
                value_type.name()
            ),
            None,
        );
    }
}
