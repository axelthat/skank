use super::Binder;
use crate::ast::{Node, NodeIndex};

impl Binder<'_, '_> {
    pub(super) fn bind_statement(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::AssignmentStatement(statement) => self.bind_assignment_statement(statement),
            Node::VariableDeclaration(declaration) => {
                self.bind_variable_declaration(node, declaration);
            }
            Node::Program(_)
            | Node::BindingIdentifier
            | Node::IdentifierReference
            | Node::Float64Type
            | Node::BoolType
            | Node::StringType
            | Node::IntegerLiteral
            | Node::FloatLiteral
            | Node::BooleanLiteral
            | Node::StringLiteral
            | Node::StringInterpolation(_)
            | Node::StringSegment
            | Node::BinaryExpression(_)
            | Node::UnaryExpression(_)
            | Node::ParenthesizedExpression(_) => unreachable!("not a statement: {node:?}"),
        }
    }
}
