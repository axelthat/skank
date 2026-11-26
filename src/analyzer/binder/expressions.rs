use super::Binder;
use crate::ast::{Diagnostic, Node, NodeIndex};

impl Binder<'_, '_> {
    /// Resolves every name the expression at `node` reads to the symbol it refers to.
    pub(super) fn bind_expression(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::IdentifierReference => self.resolve(node),
            Node::BinaryExpression(expression) => {
                self.bind_expression(expression.left);
                self.bind_expression(expression.right);
            }
            Node::UnaryExpression(expression) => self.bind_expression(expression.argument),
            Node::ParenthesizedExpression(expression) => {
                self.bind_expression(expression.expression);
            }
            Node::IntegerLiteral
            | Node::FloatLiteral
            | Node::BooleanLiteral
            | Node::StringLiteral => {}
            Node::StringInterpolation(interpolation) => {
                // Expressions are at the odd positions, between segments. Children are read
                // by position because reporting mutates the tree.
                for position in (1..interpolation.parts.len).step_by(2) {
                    let expression = self.tree.children(interpolation.parts)[position as usize];
                    self.bind_expression(expression);
                }
            }
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::AssignmentStatement(_)
            | Node::BindingIdentifier
            | Node::Float64Type
            | Node::BoolType
            | Node::StringType
            | Node::StringSegment => unreachable!("not an expression: {node:?}"),
        }
    }

    /// Records the symbol the name at `reference` refers to, or reports that no earlier
    /// declaration has that name. An unresolved reference is left without a symbol.
    fn resolve(&mut self, reference: NodeIndex) {
        let name = self.tree.text(reference);
        match self.names.get(name) {
            Some(&symbol) => self.semantic.set_node_symbol(reference, symbol),
            None => self.tree.diagnostics.push(Diagnostic {
                message: format!("Cannot find `{name}` in this scope"),
                span: self.tree.span(reference),
                help: None,
            }),
        }
    }
}
