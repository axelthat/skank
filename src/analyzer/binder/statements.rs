use super::Binder;
use crate::ast::{Node, NodeIndex};

impl Binder<'_, '_> {
    pub(super) fn bind_statement(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::VariableDeclaration(declaration) => {
                self.bind_variable_declaration(node, declaration);
            }
            Node::FunctionDeclaration(declaration) => {
                self.bind_nested_function(node, declaration);
            }
            Node::ExpressionStatement(statement) => self.bind_expression(statement.expression),
            Node::ReturnStatement(statement) => {
                if !statement.argument.is_null() {
                    self.bind_expression(statement.argument);
                }
            }
            Node::Program(_)
            | Node::AssignmentExpression(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::FunctionBody(_)
            | Node::CallExpression(_)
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
