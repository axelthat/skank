use super::Checker;
use crate::ast::{Node, NodeIndex};

impl Checker<'_, '_> {
    pub(super) fn check_statement(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::VariableDeclaration(declaration) => {
                self.check_variable_declaration(declaration);
            }
            Node::Program(_)
            | Node::BindingIdentifier
            | Node::Float64Type
            | Node::IntegerLiteral
            | Node::FloatLiteral => unreachable!("not a statement: {node:?}"),
        }
    }
}
