use super::Checker;
use crate::analyzer::semantic::{SymbolKind, Type};
use crate::ast::{AssignmentExpression, AssignmentOperator};
use crate::token::Span;

impl Checker<'_, '_> {
    /// Checks that the assigned variable is mutable and that the value fits it. A compound
    /// assignment such as `+=` takes two Float64 operands, as its arithmetic operator does, and
    /// `+=` also takes two String operands, as `+` does.
    ///
    /// An assignment produces no value, so its type is always Void, see
    /// [`Checker::check_value`].
    pub(super) fn check_assignment_expression(&mut self, expression: AssignmentExpression) -> Type {
        self.check_assignment(expression);
        Type::Void
    }

    fn check_assignment(&mut self, expression: AssignmentExpression) {
        let value_type = self.check_value(expression.value);

        // The binder has reported an unresolved name already.
        let symbol = self.semantic.node_symbol(expression.target);
        if symbol.is_null() {
            return;
        }

        let name = self.tree.text(expression.target);
        let target_span = self.tree.span(expression.target);
        let symbol = self.semantic.symbol(symbol);
        match symbol.kind {
            // A function's symbol type is what it returns, which says nothing about the value.
            SymbolKind::Function => {
                self.report(
                    target_span,
                    format!("Cannot assign to `{name}`, because it is a function"),
                    None,
                );
                return;
            }
            SymbolKind::Parameter => self.report(
                target_span,
                format!("Cannot assign to `{name}`, because it is a parameter"),
                None,
            ),
            SymbolKind::Variable if !symbol.mutable => self.report(
                target_span,
                format!("Cannot assign to `{name}`, because it is not mutable"),
                Some("Declare the variable with `let mut`"),
            ),
            SymbolKind::Variable => {}
        }

        // References only resolve to earlier declarations, whose types are checked already.
        let target_type = self
            .semantic
            .symbol_type(self.semantic.node_symbol(expression.target));
        debug_assert_ne!(target_type, Type::Unresolved);

        if expression.operator == AssignmentOperator::Assign {
            self.check_assignable(value_type, target_type, expression.value);
            return;
        }

        if target_type == Type::Error || value_type == Type::Error {
            return;
        }
        if target_type == Type::Float64 && value_type == Type::Float64 {
            return;
        }
        if expression.operator == AssignmentOperator::AddAssign
            && target_type == Type::String
            && value_type == Type::String
        {
            return;
        }
        let operator = expression.operator.to_token().lexeme();
        let operator = operator.expect("operators have fixed text");
        let span = Span {
            start: target_span.start,
            end: self.tree.span(expression.value).end,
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
