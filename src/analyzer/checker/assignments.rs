use super::Checker;
use crate::analyzer::semantic::{Member, SymbolKind, Type};
use crate::ast::{AssignmentExpression, AssignmentOperator, MemberExpression, Node, NodeIndex};
use crate::token::Span;

impl Checker<'_, '_> {
    /// Checks that the assigned variable or field can be changed and that the value fits it.
    /// A compound assignment such as `+=` takes two Float64 operands, as its arithmetic
    /// operator does, and `+=` also takes two String operands, as `+` does.
    ///
    /// An assignment produces no value, so its type is always Void, see
    /// [`Checker::check_value`].
    pub(super) fn check_assignment_expression(&mut self, expression: AssignmentExpression) -> Type {
        self.check_assignment(expression);
        Type::Void
    }

    fn check_assignment(&mut self, expression: AssignmentExpression) {
        let value_type = self.check_produced_value(expression.value);
        let target_type = match *self.tree.node(expression.target) {
            Node::IdentifierReference => match self.check_variable_target(expression.target) {
                Some(target_type) => target_type,
                None => return,
            },
            Node::MemberExpression(member) => self.check_field_target(expression.target, member),
            _ => unreachable!("the parser only accepts names and member accesses as targets"),
        };
        self.check_assigned_value(expression, target_type, value_type);
    }

    /// The type of the field the member access at `target` names, after reporting when it
    /// cannot be changed. The binder has recorded the root of the target as assigned.
    fn check_field_target(&mut self, target: NodeIndex, member: MemberExpression) -> Type {
        let target_type = self.check_expression(target);
        if let Member::Field(_) = self.semantic.node_member(target) {
            let action = format!("assign to `{}`", self.tree.text(target));
            self.check_mutable_place(member.object, target, &action);
        }
        target_type
    }

    /// The type of the variable the name at `target` refers to, after reporting when it cannot
    /// be assigned to, or `None` when it is no variable, so its type says nothing about the
    /// value.
    fn check_variable_target(&mut self, target: NodeIndex) -> Option<Type> {
        // The binder has reported an unresolved name already.
        let symbol = self.semantic.node_symbol(target);
        if symbol.is_null() {
            return None;
        }

        let name = self.tree.text(target);
        let target_span = self.tree.span(target);
        let declared = self.semantic.symbol(symbol);
        match declared.kind {
            // A function's symbol type is what it returns, and a struct's is its values, which
            // say nothing about the value.
            SymbolKind::Function | SymbolKind::Struct => {
                self.report(
                    target_span,
                    format!(
                        "Cannot assign to `{name}`, because it is a {}",
                        declared.kind.name()
                    ),
                    None,
                );
                return None;
            }
            SymbolKind::Parameter => self.report(
                target_span,
                format!("Cannot assign to `{name}`, because it is a parameter"),
                None,
            ),
            SymbolKind::Variable if !declared.mutable => self.report(
                target_span,
                format!("Cannot assign to `{name}`, because it is not mutable"),
                Some("Declare the variable with `let mut`"),
            ),
            SymbolKind::Variable => {}
            SymbolKind::SelfParameter => unreachable!("`self` is no name the parser assigns to"),
        }

        // References only resolve to earlier declarations, whose types are checked already.
        let target_type = self.semantic.symbol_type(symbol);
        debug_assert_ne!(target_type, Type::Unresolved);
        Some(target_type)
    }

    /// Checks that the assigned value fits the target, given both types.
    fn check_assigned_value(
        &mut self,
        expression: AssignmentExpression,
        target_type: Type,
        value_type: Type,
    ) {
        let target_span = self.tree.span(expression.target);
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
                self.type_name(target_type),
                self.type_name(value_type)
            ),
            None,
        );
    }
}
