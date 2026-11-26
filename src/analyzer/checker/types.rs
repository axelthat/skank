use super::Checker;
use crate::analyzer::semantic::Type;
use crate::ast::{Node, NodeIndex};

impl Checker<'_, '_> {
    /// The type a type annotation at `node` names.
    pub(super) fn resolve_type(&self, node: NodeIndex) -> Type {
        match *self.tree.node(node) {
            Node::Float64Type => Type::Float64,
            Node::BoolType => Type::Bool,
            Node::StringType => Type::String,
            Node::Program(_)
            | Node::FunctionDeclaration(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::FunctionBody(_)
            | Node::ReturnStatement(_)
            | Node::ExpressionStatement(_)
            | Node::CallExpression(_)
            | Node::VariableDeclaration(_)
            | Node::AssignmentExpression(_)
            | Node::BindingIdentifier
            | Node::IdentifierReference
            | Node::IntegerLiteral
            | Node::FloatLiteral
            | Node::BooleanLiteral
            | Node::StringLiteral
            | Node::StringInterpolation(_)
            | Node::StringSegment
            | Node::BinaryExpression(_)
            | Node::UnaryExpression(_)
            | Node::ParenthesizedExpression(_) => unreachable!("not a type: {node:?}"),
        }
    }
}
