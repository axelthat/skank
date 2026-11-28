use super::Checker;
use crate::analyzer::semantic::{SymbolKind, Type};
use crate::ast::{Node, NodeIndex};

impl Checker<'_, '_> {
    /// The type a type annotation at `node` names, which is also how the name of a struct
    /// literal and the target of an `impl` block are resolved.
    pub(super) fn resolve_type(&self, node: NodeIndex) -> Type {
        match *self.tree.node(node) {
            // The binder has reported a name that is not a struct, which is left without a
            // struct symbol.
            Node::TypeReference => {
                let symbol = self.semantic.node_symbol(node);
                if symbol.is_null() || self.semantic.symbol(symbol).kind != SymbolKind::Struct {
                    return Type::Error;
                }
                self.semantic.symbol_type(symbol)
            }
            Node::Float64Type => Type::Float64,
            Node::BoolType => Type::Bool,
            Node::StringType => Type::String,
            Node::Program(_)
            | Node::StructDeclaration(_)
            | Node::FieldDeclaration(_)
            | Node::ImplDeclaration(_)
            | Node::SelfParameter(_)
            | Node::IdentifierName
            | Node::LabelIdentifier
            | Node::SelfExpression
            | Node::MemberExpression(_)
            | Node::StructExpression(_)
            | Node::FieldInitializer(_)
            | Node::FunctionDeclaration(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::ReturnStatement(_)
            | Node::ExpressionStatement(_)
            | Node::IfExpression(_)
            | Node::MatchExpression(_)
            | Node::MatchArm(_)
            | Node::WildcardPattern
            | Node::WhileStatement(_)
            | Node::DoWhileStatement(_)
            | Node::LabeledStatement(_)
            | Node::BreakStatement(_)
            | Node::ContinueStatement(_)
            | Node::BlockStatement(_)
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
