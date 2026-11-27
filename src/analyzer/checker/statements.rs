use super::Checker;
use crate::analyzer::completes_normally;
use crate::analyzer::semantic::Type;
use crate::ast::{IfStatement, IndexRange, Node, NodeIndex};

impl Checker<'_, '_> {
    pub(super) fn check_statement(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            // The parser has reported a struct or impl block in a function body, which is left
            // unchecked, since nothing can refer to it.
            Node::StructDeclaration(_) | Node::ImplDeclaration(_) => {}
            Node::VariableDeclaration(declaration) => {
                self.check_variable_declaration(declaration);
            }
            Node::FunctionDeclaration(declaration) => self.check_nested_function(declaration),
            // The value, if any, is discarded, so any type is accepted, Void included.
            Node::ExpressionStatement(statement) => {
                self.check_expression(statement.expression);
            }
            Node::ReturnStatement(statement) => self.check_return_statement(node, statement),
            Node::IfStatement(statement) => self.check_if_statement(statement),
            Node::WhileStatement(statement) => {
                self.check_condition(statement.test, "a `while`");
                self.check_block_statement(statement.body);
            }
            // The test is as reachable as the statement, as in the binder.
            Node::DoWhileStatement(statement) => {
                self.check_block_statement(statement.body);
                self.check_condition(statement.test, "a `do`-`while`");
            }
            Node::LabeledStatement(statement) => self.check_statement(statement.body),
            // The binder has checked where they jump to.
            Node::BreakStatement(_) | Node::ContinueStatement(_) => {}
            Node::Program(_)
            | Node::BlockStatement(_)
            | Node::FieldDeclaration(_)
            | Node::SelfParameter(_)
            | Node::IdentifierName
            | Node::LabelIdentifier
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

    /// Checks the statements of a body. The statements after one that cannot end without
    /// jumping, see [`completes_normally`], cannot run, as in the binder. The body starts as reachable as the
    /// statement it belongs to is.
    pub(super) fn check_statements(&mut self, body: IndexRange) {
        let reachable = self.reachable;
        // Children are read by position because reporting mutates the tree.
        for position in 0..body.len {
            let statement = self.tree.children(body)[position as usize];
            self.check_statement(statement);
            if !completes_normally(self.tree, statement) {
                self.reachable = false;
            }
        }
        self.reachable = reachable;
    }

    /// Checks the test of an `if` and its branches.
    fn check_if_statement(&mut self, statement: IfStatement) {
        self.check_condition(statement.test, "an `if`");
        self.check_block_statement(statement.consequent);
        if statement.alternate.is_null() {
            return;
        }
        match *self.tree.node(statement.alternate) {
            Node::IfStatement(alternate) => self.check_if_statement(alternate),
            _ => self.check_block_statement(statement.alternate),
        }
    }

    /// Checks that `test`, the condition of `statement`, such as "an `if`", is a Bool, as
    /// skank converts no other type to one.
    fn check_condition(&mut self, test: NodeIndex, statement: &str) {
        let test_type = self.check_value(test);
        if test_type != Type::Bool && test_type != Type::Error {
            self.report(
                self.tree.span(test),
                format!(
                    "The condition of {statement} must be of type `Bool`, but found type `{}`",
                    self.type_name(test_type)
                ),
                None,
            );
        }
    }

    fn check_block_statement(&mut self, node: NodeIndex) {
        let Node::BlockStatement(block) = *self.tree.node(node) else {
            unreachable!("not a block: {node:?}");
        };
        self.check_statements(block.body);
    }
}
