use super::Checker;
use crate::analyzer::semantic::Type;
use crate::ast::{BinaryExpression, Node, NodeIndex, UnaryExpression};

impl Checker<'_, '_> {
    /// The type of the expression at `node`.
    pub(super) fn check_expression(&mut self, node: NodeIndex) -> Type {
        match *self.tree.node(node) {
            // every number is a Float64, with or without a fractional part
            Node::IntegerLiteral | Node::FloatLiteral => Type::Float64,
            Node::BinaryExpression(expression) => self.check_binary_expression(expression),
            Node::UnaryExpression(expression) => self.check_unary_expression(expression),
            Node::ParenthesizedExpression(expression) => {
                self.check_expression(expression.expression)
            }
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::Float64Type => unreachable!("not an expression: {node:?}"),
        }
    }

    /// Every arithmetic operator takes two Float64 operands and produces a Float64.
    fn check_binary_expression(&mut self, expression: BinaryExpression) -> Type {
        let left_type = self.check_expression(expression.left);
        let right_type = self.check_expression(expression.right);
        // Float64 is the only type an expression can have yet, so no operand can be rejected.
        debug_assert_eq!(left_type, Type::Float64);
        debug_assert_eq!(right_type, Type::Float64);
        Type::Float64
    }

    /// Negation takes a Float64 operand and produces a Float64.
    fn check_unary_expression(&mut self, expression: UnaryExpression) -> Type {
        let argument_type = self.check_expression(expression.argument);
        // Float64 is the only type an expression can have yet, so no operand can be rejected.
        debug_assert_eq!(argument_type, Type::Float64);
        Type::Float64
    }
}
