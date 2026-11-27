use super::Binder;
use crate::ast::{Node, NodeIndex};

impl Binder<'_, '_> {
    pub(super) fn bind_statement(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            // The parser has reported a struct or impl block in a function body, which is left
            // unbound, since nothing can refer to it.
            Node::StructDeclaration(_) | Node::ImplDeclaration(_) => {}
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
            | Node::FieldDeclaration(_)
            | Node::SelfParameter(_)
            | Node::IdentifierName
            | Node::SelfExpression
            | Node::TypeReference
            | Node::SelfType
            | Node::MemberExpression(_)
            | Node::StructExpression(_)
            | Node::FieldInitializer(_)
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
