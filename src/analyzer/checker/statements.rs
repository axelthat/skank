use super::{BlockValue, Checker, Usage};
use crate::analyzer::completes_normally;
use crate::analyzer::semantic::Type;
use crate::ast::{IfExpression, Node, NodeIndex};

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
            // The value, if any, is discarded, so any type is accepted, Void included. An `if`
            // statement discards the values of its branches, so they must produce none.
            Node::ExpressionStatement(statement) => {
                if let Node::IfExpression(_) = *self.tree.node(statement.expression) {
                    self.check_if_expression(statement.expression, Usage::Discarded);
                } else {
                    self.check_expression(statement.expression);
                }
            }
            Node::ReturnStatement(statement) => self.check_return_statement(node, statement),
            Node::WhileStatement(statement) => {
                self.check_condition(statement.test, "a `while`");
                self.check_discarded_block(statement.body);
            }
            // The test is as reachable as the statement, as in the binder.
            Node::DoWhileStatement(statement) => {
                self.check_discarded_block(statement.body);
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
            | Node::ParenthesizedExpression(_)
            | Node::IfExpression(_) => unreachable!("not a statement: {node:?}"),
        }
    }

    /// Checks the statements and the tail of the block at `node`, whose value is used as
    /// `usage` says, and returns what the block produces. The statements and tail after a
    /// statement that cannot end without jumping, see [`completes_normally`], cannot run, as in
    /// the binder, and the block produces nothing. The block starts as reachable as the
    /// statement it belongs to is.
    ///
    /// When the value is discarded, a tail that produces no value, such as a call to a function
    /// without a return type, is a statement like any other, and the block produces no value.
    /// A tail that does produce one is returned for the caller to report, which knows why the
    /// value is not used.
    pub(super) fn check_block(&mut self, node: NodeIndex, usage: Usage) -> BlockValue {
        let Node::BlockStatement(block) = *self.tree.node(node) else {
            unreachable!("not a block: {node:?}");
        };
        let reachable = self.reachable;
        let mut completes = true;
        // Children are read by position because reporting mutates the tree.
        for position in 0..block.body.len {
            let statement = self.tree.children(block.body)[position as usize];
            self.check_statement(statement);
            if !completes_normally(self.tree, statement) {
                self.reachable = false;
                completes = false;
            }
        }
        let tail = match block.tail.is_null() {
            true => BlockValue::NoValue,
            false => self.check_tail(block.tail, usage),
        };
        self.reachable = reachable;
        match completes {
            true => tail,
            false => BlockValue::Diverges,
        }
    }

    /// Checks the tail of a block whose value is used as `usage` says, and returns what it
    /// produces.
    ///
    /// An `if` there produces the value only when one of its branches ends with one, see
    /// [`Checker::ends_with_value`]. Otherwise it is a statement, such as an `if` whose every
    /// branch returns, so a function body that ends with `if a > 0 { return 1; }` is reported
    /// as not returning a value on every path, rather than as an `if` without an `else`.
    fn check_tail(&mut self, tail: NodeIndex, usage: Usage) -> BlockValue {
        if let Node::IfExpression(_) = *self.tree.node(tail) {
            let usage = match self.ends_with_value(tail) {
                true => usage,
                false => Usage::Discarded,
            };
            return self.check_if_expression(tail, usage);
        }
        match usage {
            Usage::Discarded => match self.check_expression(tail) {
                Type::Void => BlockValue::NoValue,
                tail_type => BlockValue::Value(tail_type),
            },
            Usage::Value => BlockValue::Value(self.check_value(tail)),
        }
    }

    /// Whether a branch of the `if` at `node` ends with a tail that is not an `if`, or with an
    /// `if` for which this holds.
    fn ends_with_value(&self, node: NodeIndex) -> bool {
        let Node::IfExpression(expression) = *self.tree.node(node) else {
            unreachable!("not an if: {node:?}");
        };
        let branch_ends_with_value = |branch: NodeIndex| match *self.tree.node(branch) {
            Node::BlockStatement(block) => match block.tail.is_null() {
                true => false,
                false => match *self.tree.node(block.tail) {
                    Node::IfExpression(_) => self.ends_with_value(block.tail),
                    _ => true,
                },
            },
            Node::IfExpression(_) => self.ends_with_value(branch),
            _ => unreachable!("not a branch: {branch:?}"),
        };
        branch_ends_with_value(expression.consequent)
            || (!expression.alternate.is_null() && branch_ends_with_value(expression.alternate))
    }

    /// Checks the block at `node`, whose value is not used, such as the body of a loop, so it
    /// must not end with a value.
    fn check_discarded_block(&mut self, node: NodeIndex) {
        if let BlockValue::Value(tail_type) = self.check_block(node, Usage::Discarded) {
            self.report_unused_tail(node, tail_type);
        }
    }

    /// Reports the tail of the block at `node`, a value of `tail_type` that is not used. An
    /// error type is not reported, because its cause has been reported already.
    fn report_unused_tail(&mut self, node: NodeIndex, tail_type: Type) {
        if tail_type == Type::Error {
            return;
        }
        let Node::BlockStatement(block) = *self.tree.node(node) else {
            unreachable!("not a block: {node:?}");
        };
        self.report(
            self.tree.span(block.tail),
            "The value of this expression is not used".to_owned(),
            Some("Add `;` after the expression"),
        );
    }

    /// The type of the expression at `node`, which is used as a value where an `if` may
    /// produce one: the initializer of a variable, the value of an assignment, or the argument
    /// of a `return`. Every target can produce a value from an `if` there, see
    /// [`Checker::check_if_expression`].
    ///
    /// An `if` whose every branch jumps produces no value, which is reported, since nothing
    /// could be done with it.
    pub(super) fn check_produced_value(&mut self, node: NodeIndex) -> Type {
        let Node::IfExpression(_) = *self.tree.node(node) else {
            return self.check_value(node);
        };
        match self.check_if_expression(node, Usage::Value) {
            BlockValue::Value(value_type) => value_type,
            BlockValue::Diverges => {
                self.report(
                    self.tree.span(node),
                    "No branch of this `if` produces a value".to_owned(),
                    Some("Use the `if` as a statement of its own"),
                );
                Type::Error
            }
            BlockValue::NoValue => unreachable!("an `if` used as a value produces one or jumps"),
        }
    }

    /// Checks the `if` at `node`, whose value is used as `usage` says, and returns what it
    /// produces. Its type is recorded for codegen: the type of its value, or Void when it
    /// produces none.
    ///
    /// An `if` produces a value only where every target can produce one from it, as Swift
    /// allows: as the initializer of a variable, the value of an assignment, the argument of a
    /// `return`, or the tail of a block, see [`Checker::check_produced_value`] and
    /// [`Checker::check_block`]. Anywhere else, [`Checker::check_expression`] reports it.
    pub(super) fn check_if_expression(&mut self, node: NodeIndex, usage: Usage) -> BlockValue {
        let Node::IfExpression(expression) = *self.tree.node(node) else {
            unreachable!("not an if: {node:?}");
        };
        let value = self.check_if(node, expression, usage);
        let node_type = match value {
            BlockValue::Value(value_type) => value_type,
            BlockValue::NoValue | BlockValue::Diverges => Type::Void,
        };
        self.semantic.set_node_type(node, node_type);
        value
    }

    /// Checks the tests and the branches of the `if` at `node` and of the `else if`s chained
    /// to it, and returns what the chain produces, as [`Checker::check_if_expression`] does,
    /// without recording the type of the `if` at `node`. Each `if` chained to it is typed as
    /// the whole chain.
    ///
    /// When its value is used, the chain must end with an `else`, every branch that can end
    /// without jumping must end with a value, and those values must be of the same type as the
    /// first, which is the type of the `if`. A branch whose every path jumps produces nothing,
    /// so it fits any type.
    pub(super) fn check_if(
        &mut self,
        node: NodeIndex,
        expression: IfExpression,
        usage: Usage,
    ) -> BlockValue {
        // Each branch's value, with the tail it comes from, where a mismatch is reported.
        let mut branches = Vec::new();
        let mut chained = Vec::new();
        let mut last = node;
        let mut current = expression;
        let has_else = loop {
            self.check_condition(current.test, "an `if`");
            let value = self.check_branch(current.consequent, usage);
            branches.push((current.consequent, value));
            if current.alternate.is_null() {
                break false;
            }
            match *self.tree.node(current.alternate) {
                Node::IfExpression(alternate) => {
                    chained.push(current.alternate);
                    last = current.alternate;
                    current = alternate;
                }
                _ => {
                    let value = self.check_branch(current.alternate, usage);
                    branches.push((current.alternate, value));
                    break true;
                }
            }
        };

        let value = match usage {
            Usage::Discarded => match completes_normally(self.tree, node) {
                true => BlockValue::NoValue,
                false => BlockValue::Diverges,
            },
            Usage::Value if !has_else => {
                self.report(
                    self.tree.span(last),
                    "An `if` without an `else` cannot produce a value".to_owned(),
                    Some("Add an `else` branch"),
                );
                BlockValue::Value(Type::Error)
            }
            Usage::Value => self.unify_branches(&branches),
        };
        let chained_type = match value {
            BlockValue::Value(value_type) => value_type,
            BlockValue::NoValue | BlockValue::Diverges => Type::Void,
        };
        for chained in chained {
            self.semantic.set_node_type(chained, chained_type);
        }
        value
    }

    /// What an `if` whose value is used produces from the values of its `branches`, each with
    /// its block: a value of the type of the first branch that produces one, which every other
    /// such branch must match, or nothing when every branch jumps.
    fn unify_branches(&mut self, branches: &[(NodeIndex, BlockValue)]) -> BlockValue {
        // `None` while every branch so far jumps.
        let mut if_type = None;
        for &(branch, value) in branches {
            let branch_type = match value {
                BlockValue::Value(branch_type) => branch_type,
                BlockValue::Diverges => continue,
                BlockValue::NoValue => unreachable!("a branch whose value is used produces one"),
            };
            match if_type {
                None => if_type = Some(branch_type),
                Some(Type::Error) => {}
                Some(_) if branch_type == Type::Error => if_type = Some(Type::Error),
                Some(first_type) if first_type != branch_type => {
                    let message = format!(
                        "The branches of an `if` must produce values of the same type, but \
                         found types `{}` and `{}`",
                        self.type_name(first_type),
                        self.type_name(branch_type)
                    );
                    let Node::BlockStatement(block) = *self.tree.node(branch) else {
                        unreachable!("a branch is a block");
                    };
                    self.report(self.tree.span(block.tail), message, None);
                    if_type = Some(Type::Error);
                }
                Some(_) => {}
            }
        }
        if_type.map_or(BlockValue::Diverges, BlockValue::Value)
    }

    /// Checks the block at `node`, a branch of an `if` whose value is used as `usage` says,
    /// and returns what it produces. A branch of an `if` whose value is used must end with a
    /// value, unless every path through it jumps, and a branch of one whose value is not used
    /// must not end with one.
    fn check_branch(&mut self, node: NodeIndex, usage: Usage) -> BlockValue {
        let value = self.check_block(node, usage);
        match (usage, value) {
            (Usage::Discarded, BlockValue::Value(tail_type)) => {
                self.report_unused_tail(node, tail_type);
                BlockValue::NoValue
            }
            (Usage::Value, BlockValue::NoValue) => {
                self.report(
                    self.tree.span(node),
                    "This block must end with a value, because the `if` it belongs to \
                     produces one"
                        .to_owned(),
                    Some("End the block with an expression, without `;`"),
                );
                BlockValue::Value(Type::Error)
            }
            _ => value,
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
}
