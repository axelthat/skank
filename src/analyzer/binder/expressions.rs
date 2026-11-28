use super::Binder;
use crate::analyzer::semantic::SymbolId;
use crate::ast::{Diagnostic, Node, NodeIndex};

impl Binder<'_, '_> {
    /// Resolves every name the expression at `node` reads to the symbol it refers to.
    pub(super) fn bind_expression(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::SelfExpression => {
                self.resolve_self(node);
            }
            // The property is a member name, which the checker resolves once it knows the type
            // of the object.
            Node::MemberExpression(expression) => self.bind_expression(expression.object),
            Node::StructExpression(expression) => {
                self.bind_type(expression.name);
                // Children are read by position because reporting mutates the tree.
                for position in 0..expression.fields.len {
                    let field = self.tree.children(expression.fields)[position as usize];
                    let Node::FieldInitializer(field) = *self.tree.node(field) else {
                        unreachable!("a struct literal holds field initializers");
                    };
                    self.bind_expression(field.value);
                }
            }
            Node::IdentifierReference => {
                self.resolve(node);
            }
            Node::BinaryExpression(expression) => {
                self.bind_expression(expression.left);
                self.bind_expression(expression.right);
            }
            Node::UnaryExpression(expression) => self.bind_expression(expression.argument),
            Node::AssignmentExpression(expression) => {
                self.bind_assignment_expression(expression);
            }
            Node::CallExpression(expression) => {
                self.bind_expression(expression.callee);
                // Children are read by position because reporting mutates the tree.
                for position in 0..expression.arguments.len {
                    let argument = self.tree.children(expression.arguments)[position as usize];
                    self.bind_expression(argument);
                }
            }
            Node::ParenthesizedExpression(expression) => {
                self.bind_expression(expression.expression);
            }
            Node::IfExpression(expression) => self.bind_if_expression(expression),
            Node::MatchExpression(expression) => self.bind_match_expression(expression),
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
            | Node::StructDeclaration(_)
            | Node::FieldDeclaration(_)
            | Node::ImplDeclaration(_)
            | Node::SelfParameter(_)
            | Node::IdentifierName
            | Node::LabelIdentifier
            | Node::TypeReference
            | Node::FieldInitializer(_)
            | Node::FunctionDeclaration(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::ReturnStatement(_)
            | Node::ExpressionStatement(_)
            | Node::WhileStatement(_)
            | Node::DoWhileStatement(_)
            | Node::LabeledStatement(_)
            | Node::BreakStatement(_)
            | Node::ContinueStatement(_)
            | Node::BlockStatement(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::Float64Type
            | Node::BoolType
            | Node::StringType
            | Node::StringSegment
            | Node::MatchArm(_)
            | Node::WildcardPattern => unreachable!("not an expression: {node:?}"),
        }
    }

    /// Records the symbol the name at `reference` refers to, the one declared in the innermost
    /// scope that has the name, or reports that no earlier declaration has that name. An
    /// unresolved reference is left without a symbol.
    pub(super) fn resolve(&mut self, reference: NodeIndex) -> Option<SymbolId> {
        let name = self.tree.text(reference);
        let symbol = self.scopes.iter().rev().find_map(|scope| scope.get(name));
        let Some(&symbol) = symbol else {
            self.tree.diagnostics.push(Diagnostic {
                message: format!("Cannot find `{name}` in this scope"),
                span: self.tree.span(reference),
                help: None,
            });
            return None;
        };
        self.semantic.set_node_symbol(reference, symbol);
        Some(symbol)
    }
}
