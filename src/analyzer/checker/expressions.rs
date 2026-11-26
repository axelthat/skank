use super::Checker;
use crate::analyzer::semantic::Type;
use crate::ast::{BinaryExpression, Node, NodeIndex, UnaryExpression};

impl Checker<'_, '_> {
    /// The type of the expression at `node`.
    pub(super) fn check_expression(&mut self, node: NodeIndex) -> Type {
        match *self.tree.node(node) {
            // every number is a Float64, with or without a fractional part
            Node::IntegerLiteral | Node::FloatLiteral => Type::Float64,
            Node::IdentifierReference => self.check_identifier_reference(node),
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

    /// Every arithmetic operator takes two Float64 operands and produces a Float64.
    fn check_binary_expression(&mut self, expression: BinaryExpression) -> Type {
        let left_type = self.check_expression(expression.left);
        let right_type = self.check_expression(expression.right);
        // Float64 is the only type a valid expression can have yet, so no operand can be
        // rejected. An erroneous operand still yields a Float64, the only type arithmetic
        // produces.
        debug_assert!(matches!(left_type, Type::Float64 | Type::Error));
        debug_assert!(matches!(right_type, Type::Float64 | Type::Error));
        Type::Float64
    }

    /// Negation takes a Float64 operand and produces a Float64.
    fn check_unary_expression(&mut self, expression: UnaryExpression) -> Type {
        let argument_type = self.check_expression(expression.argument);
        // Float64 is the only type a valid expression can have yet, so no operand can be
        // rejected.
        debug_assert!(matches!(argument_type, Type::Float64 | Type::Error));
        Type::Float64
    }
}
