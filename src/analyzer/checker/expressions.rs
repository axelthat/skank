use super::Checker;
use crate::analyzer::semantic::Type;
use crate::ast::{BinaryExpression, Node, NodeIndex, UnaryExpression};

impl Checker<'_, '_> {
    /// The type of the expression at `node`.
    pub(super) fn check_expression(&mut self, node: NodeIndex) -> Type {
        match *self.tree.node(node) {
            // every number is a Float64, with or without a fractional part
            Node::IntegerLiteral | Node::FloatLiteral => Type::Float64,
            Node::BooleanLiteral => Type::Bool,
            Node::IdentifierReference => self.check_identifier_reference(node),
            Node::BinaryExpression(expression) => self.check_binary_expression(node, expression),
            Node::UnaryExpression(expression) => self.check_unary_expression(node, expression),
            Node::ParenthesizedExpression(expression) => {
                self.check_expression(expression.expression)
            }
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::AssignmentStatement(_)
            | Node::BindingIdentifier
            | Node::Float64Type
            | Node::BoolType => unreachable!("not an expression: {node:?}"),
        }
    }

    /// The type of the symbol the reference at `node` refers to. The binder has reported an
    /// unresolved reference already, so it is typed as an error to stay silent from here on.
    fn check_identifier_reference(&self, node: NodeIndex) -> Type {
        let symbol = self.semantic.node_symbol(node);
        if symbol.is_null() {
            return Type::Error;
        }
        // References only resolve to earlier declarations, whose types are checked already.
        let symbol_type = self.semantic.symbol_type(symbol);
        debug_assert_ne!(symbol_type, Type::Unresolved);
        symbol_type
    }

    /// Every arithmetic operator takes two Float64 operands and produces a Float64. An
    /// operation on an operand of another type is reported and typed as an error, so the
    /// mistake is not reported again where its value is used.
    fn check_binary_expression(&mut self, node: NodeIndex, expression: BinaryExpression) -> Type {
        let left_type = self.check_expression(expression.left);
        let right_type = self.check_expression(expression.right);
        if left_type == Type::Error || right_type == Type::Error {
            return Type::Error;
        }
        if left_type == Type::Float64 && right_type == Type::Float64 {
            return Type::Float64;
        }

        let operator = expression.operator.to_token().lexeme();
        let operator = operator.expect("operators have fixed text");
        let message = format!(
            "Operator `{operator}` cannot be applied to types `{}` and `{}`",
            left_type.name(),
            right_type.name()
        );
        self.report(self.tree.span(node), message, None);
        Type::Error
    }

    /// Negation takes a Float64 operand and produces a Float64. Any other operand is reported
    /// and typed as an error, as in [`Checker::check_binary_expression`].
    fn check_unary_expression(&mut self, node: NodeIndex, expression: UnaryExpression) -> Type {
        let argument_type = self.check_expression(expression.argument);
        if argument_type == Type::Error {
            return Type::Error;
        }
        if argument_type == Type::Float64 {
            return Type::Float64;
        }

        let operator = expression.operator.to_token().lexeme();
        let operator = operator.expect("operators have fixed text");
        let message = format!(
            "Operator `{operator}` cannot be applied to type `{}`",
            argument_type.name()
        );
        self.report(self.tree.span(node), message, None);
        Type::Error
    }
}
