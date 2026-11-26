use super::Checker;
use crate::analyzer::semantic::Type;
use crate::ast::{Node, NodeIndex};

impl Checker<'_, '_> {
    /// The type of the expression at `node`.
    pub(super) fn check_expression(&mut self, node: NodeIndex) -> Type {
        match *self.tree.node(node) {
            // every number is a Float64, with or without a fractional part
            Node::IntegerLiteral | Node::FloatLiteral => Type::Float64,
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::Float64Type => unreachable!("not an expression: {node:?}"),
        }
    }
}
