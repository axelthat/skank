use super::Binder;
use crate::analyzer::completes_normally;
use crate::analyzer::semantic::{Symbol, SymbolKind};
use crate::ast::{
    BlockStatement, IfExpression, LabeledStatement, MatchExpression, Node, NodeIndex,
};
use crate::token::Span;

impl<'source> Binder<'_, 'source> {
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
            Node::WhileStatement(_) | Node::DoWhileStatement(_) => self.bind_loop(node, None),
            Node::LabeledStatement(statement) => self.bind_labeled_statement(statement),
            Node::BreakStatement(statement) => self.bind_jump(node, statement.label, "break"),
            Node::ContinueStatement(statement) => {
                self.bind_jump(node, statement.label, "continue");
            }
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
            | Node::ParenthesizedExpression(_)
            | Node::IfExpression(_)
            | Node::MatchExpression(_)
            | Node::MatchArm(_)
            | Node::WildcardPattern => unreachable!("not a statement: {node:?}"),
        }
    }

    /// Binds the statements and the tail of a block in the current scope. The statements and
    /// tail after a statement that cannot end without jumping, see [`completes_normally`], are
    /// still bound, so their errors are reported, but they cannot run. The block starts as
    /// reachable as the statement it belongs to is.
    pub(super) fn bind_block_contents(&mut self, block: BlockStatement) {
        let reachable = self.reachable;
        // Children are read by position because reporting mutates the tree.
        for position in 0..block.body.len {
            let statement = self.tree.children(block.body)[position as usize];
            self.bind_statement(statement);
            if !completes_normally(self.tree, statement) {
                self.reachable = false;
            }
        }
        if !block.tail.is_null() {
            self.bind_expression(block.tail);
        }
        self.reachable = reachable;
    }

    /// Binds the test and the branches of an `if`, each branch in a scope of its own.
    pub(super) fn bind_if_expression(&mut self, expression: IfExpression) {
        self.bind_expression(expression.test);
        self.bind_block_statement(expression.consequent);
        if expression.alternate.is_null() {
            return;
        }
        match *self.tree.node(expression.alternate) {
            Node::IfExpression(alternate) => self.bind_if_expression(alternate),
            _ => self.bind_block_statement(expression.alternate),
        }
    }

    /// Binds the discriminant of a `match`, then each arm in a scope of its own, where a name
    /// pattern declares an immutable variable that holds the matched value. Literal patterns
    /// read no names.
    pub(super) fn bind_match_expression(&mut self, expression: MatchExpression) {
        self.bind_expression(expression.discriminant);
        // Children are read by position because reporting mutates the tree.
        for position in 0..expression.arms.len {
            let node = self.tree.children(expression.arms)[position as usize];
            let Node::MatchArm(arm) = *self.tree.node(node) else {
                unreachable!("a match holds arms");
            };
            self.scopes.push(Default::default());
            for position in 0..arm.patterns.len {
                let pattern = self.tree.children(arm.patterns)[position as usize];
                if *self.tree.node(pattern) == Node::BindingIdentifier {
                    let symbol = Symbol {
                        declaration: node,
                        kind: SymbolKind::Variable,
                        mutable: false,
                    };
                    self.declare(pattern, symbol);
                }
            }
            match *self.tree.node(arm.body) {
                Node::BlockStatement(_) => self.bind_block_statement(arm.body),
                _ => self.bind_expression(arm.body),
            }
            self.scopes.pop();
        }
    }

    /// Binds a loop with its label, which must differ from the labels of the loops around it,
    /// as Swift and TypeScript require.
    fn bind_labeled_statement(&mut self, statement: LabeledStatement) {
        let name = self.tree.text(statement.label);
        if self.loops.contains(&Some(name)) {
            self.report(
                self.tree.span(statement.label),
                format!("The label `{name}` is already used by an enclosing loop"),
                Some("Rename this label"),
            );
        }
        self.bind_loop(statement.body, Some(name));
    }

    /// Binds the `while` or `do`-`while` at `node`, with the given `label`, if any, which the
    /// jumps in its body can name.
    ///
    /// The body is in a scope of its own. The test of a `do`-`while` is outside that scope, so
    /// it cannot use the names declared in the body. Kotlin would allow them, but Swift and
    /// TypeScript would not. That test is as reachable as the statement, even when the body
    /// cannot end without jumping, because codegen emits it with the statement.
    fn bind_loop(&mut self, node: NodeIndex, label: Option<&'source str>) {
        self.loops.push(label);
        match *self.tree.node(node) {
            Node::WhileStatement(statement) => {
                self.bind_expression(statement.test);
                self.bind_block_statement(statement.body);
            }
            Node::DoWhileStatement(statement) => {
                self.bind_block_statement(statement.body);
                self.bind_expression(statement.test);
            }
            _ => unreachable!("not a loop: {node:?}"),
        }
        self.loops.pop();
    }

    /// Checks that the `break` or `continue` at `node`, named by `keyword`, is in a loop of the
    /// current function, and that its `label`, if any, names one of them.
    fn bind_jump(&mut self, node: NodeIndex, label: NodeIndex, keyword: &str) {
        if label.is_null() {
            if self.loops.is_empty() {
                let start = self.tree.span(node).start;
                let span = Span {
                    start,
                    end: start + keyword.len() as u32,
                };
                self.report(
                    span,
                    format!("`{keyword}` can only be used inside a loop"),
                    Some(if keyword == "break" {
                        "Remove the `break` statement"
                    } else {
                        "Remove the `continue` statement"
                    }),
                );
            }
            return;
        }
        let name = self.tree.text(label);
        if !self.loops.contains(&Some(name)) {
            self.report(
                self.tree.span(label),
                format!("Cannot find a loop labeled `{name}` around this `{keyword}`"),
                None,
            );
        }
    }

    /// Binds the statements and the tail of the block at `node` in a new scope, so the names
    /// declared in it are gone after it.
    fn bind_block_statement(&mut self, node: NodeIndex) {
        let Node::BlockStatement(block) = *self.tree.node(node) else {
            unreachable!("not a block: {node:?}");
        };
        self.scopes.push(Default::default());
        self.bind_block_contents(block);
        self.scopes.pop();
    }
}
