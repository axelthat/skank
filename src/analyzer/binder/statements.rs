use super::Binder;
use crate::analyzer::always_returns;
use crate::ast::{IfStatement, IndexRange, Node, NodeIndex};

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
            Node::IfStatement(statement) => self.bind_if_statement(statement),
            Node::Program(_)
            | Node::BlockStatement(_)
            | Node::FieldDeclaration(_)
            | Node::SelfParameter(_)
            | Node::IdentifierName
            | Node::SelfExpression
            | Node::TypeReference
            | Node::MemberExpression(_)
            | Node::StructExpression(_)
            | Node::FieldInitializer(_)
            | Node::AssignmentExpression(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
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

    /// Binds the statements of a body in the current scope. The statements after one that
    /// always returns, see [`always_returns`], are still bound, so their errors are reported,
    /// but they cannot run. The body starts as reachable as the statement it belongs to is.
    pub(super) fn bind_statements(&mut self, body: IndexRange) {
        let reachable = self.reachable;
        // Children are read by position because reporting mutates the tree.
        for position in 0..body.len {
            let statement = self.tree.children(body)[position as usize];
            self.bind_statement(statement);
            if always_returns(self.tree, statement) {
                self.reachable = false;
            }
        }
        self.reachable = reachable;
    }

    /// Binds the test and the branches of an `if`, each branch in a scope of its own.
    fn bind_if_statement(&mut self, statement: IfStatement) {
        self.bind_expression(statement.test);
        self.bind_block_statement(statement.consequent);
        if statement.alternate.is_null() {
            return;
        }
        match *self.tree.node(statement.alternate) {
            Node::IfStatement(alternate) => self.bind_if_statement(alternate),
            _ => self.bind_block_statement(statement.alternate),
        }
    }

    /// Binds the statements of the block at `node` in a new scope, so the names declared in
    /// it are gone after it.
    fn bind_block_statement(&mut self, node: NodeIndex) {
        let Node::BlockStatement(block) = *self.tree.node(node) else {
            unreachable!("not a block: {node:?}");
        };
        self.scopes.push(Default::default());
        self.bind_statements(block.body);
        self.scopes.pop();
    }
}
