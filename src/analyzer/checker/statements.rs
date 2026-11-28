use super::{BlockValue, Checker, Usage};
use crate::analyzer::completes_normally;
use crate::analyzer::semantic::Type;
use crate::ast::{IfExpression, MatchExpression, Node, NodeIndex, Tree};
use crate::token::Span;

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
            // or `match` statement discards the values of its branches, so they must produce
            // none.
            Node::ExpressionStatement(statement) => match *self.tree.node(statement.expression) {
                Node::IfExpression(_) | Node::MatchExpression(_) => {
                    self.check_block_like(statement.expression, Usage::Discarded);
                }
                _ => {
                    self.check_expression(statement.expression);
                }
            },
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
            | Node::IfExpression(_)
            | Node::MatchExpression(_)
            | Node::MatchArm(_)
            | Node::WildcardPattern => unreachable!("not a statement: {node:?}"),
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

    /// Checks the tail of a block, or the expression body of a `match` arm, whose value is
    /// used as `usage` says, and returns what it produces.
    ///
    /// An `if` or `match` there produces the value only when one of its branches ends with one,
    /// see [`Checker::ends_with_value`]. Otherwise it is a statement, such as an `if` whose
    /// every branch returns, so a function body that ends with `if a > 0 { return 1; }` is
    /// reported as not returning a value on every path, rather than as an `if` without an
    /// `else`.
    fn check_tail(&mut self, tail: NodeIndex, usage: Usage) -> BlockValue {
        if let Node::IfExpression(_) | Node::MatchExpression(_) = *self.tree.node(tail) {
            let usage = match self.ends_with_value(tail) {
                true => usage,
                false => Usage::Discarded,
            };
            return self.check_block_like(tail, usage);
        }
        match usage {
            Usage::Discarded => match self.check_expression(tail) {
                Type::Void => BlockValue::NoValue,
                tail_type => BlockValue::Value(tail_type),
            },
            Usage::Value => BlockValue::Value(self.check_value(tail)),
        }
    }

    /// Whether the expression or block at `node` ends with a value: a block whose tail does,
    /// an `if` with a branch that does, a `match` with an arm whose body does, or any other
    /// expression.
    fn ends_with_value(&self, node: NodeIndex) -> bool {
        match *self.tree.node(node) {
            Node::BlockStatement(block) => {
                !block.tail.is_null() && self.ends_with_value(block.tail)
            }
            Node::IfExpression(expression) => {
                self.ends_with_value(expression.consequent)
                    || (!expression.alternate.is_null()
                        && self.ends_with_value(expression.alternate))
            }
            Node::MatchExpression(expression) => {
                self.tree.children(expression.arms).iter().any(|&arm| {
                    let Node::MatchArm(arm) = *self.tree.node(arm) else {
                        unreachable!("a match holds arms");
                    };
                    self.ends_with_value(arm.body)
                })
            }
            _ => true,
        }
    }

    /// Checks the block at `node`, whose value is not used, such as the body of a loop, so it
    /// must not end with a value.
    fn check_discarded_block(&mut self, node: NodeIndex) {
        if let BlockValue::Value(tail_type) = self.check_block(node, Usage::Discarded) {
            let Node::BlockStatement(block) = *self.tree.node(node) else {
                unreachable!("not a block: {node:?}");
            };
            self.report_unused_value(block.tail, tail_type);
        }
    }

    /// Reports the expression at `node`, the tail of a block or the body of a `match` arm,
    /// whose value of `value_type` is not used. An error type is not reported, because its
    /// cause has been reported already.
    fn report_unused_value(&mut self, node: NodeIndex, value_type: Type) {
        if value_type == Type::Error {
            return;
        }
        self.report(
            self.tree.span(node),
            "The value of this expression is not used".to_owned(),
            Some("Add `;` after the expression"),
        );
    }

    /// The type of the expression at `node`, which is used as a value where an `if` or
    /// `match` may produce one: the initializer of a variable, the value of an assignment, or
    /// the argument of a `return`. Every target can produce a value from them there, see
    /// [`Checker::check_block_like`].
    ///
    /// An `if` or `match` whose every branch jumps produces no value, which is reported, since
    /// nothing could be done with it.
    pub(super) fn check_produced_value(&mut self, node: NodeIndex) -> Type {
        let (message, help) = match *self.tree.node(node) {
            Node::IfExpression(_) => (
                "No branch of this `if` produces a value",
                "Use the `if` as a statement of its own",
            ),
            Node::MatchExpression(_) => (
                "No arm of this `match` produces a value",
                "Use the `match` as a statement of its own",
            ),
            _ => return self.check_value(node),
        };
        match self.check_block_like(node, Usage::Value) {
            BlockValue::Value(value_type) => value_type,
            BlockValue::Diverges => {
                self.report(self.tree.span(node), message.to_owned(), Some(help));
                Type::Error
            }
            BlockValue::NoValue => unreachable!("a value that is used is produced or jumps over"),
        }
    }

    /// Checks the `if` or `match` at `node`, whose value is used as `usage` says, and returns
    /// what it produces. Its type is recorded for codegen: the type of its value, or Void when
    /// it produces none.
    ///
    /// An `if` or `match` produces a value only where every target can produce one from it, as
    /// Swift allows: as the initializer of a variable, the value of an assignment, the argument
    /// of a `return`, the tail of a block, or the body of a `match` arm, see
    /// [`Checker::check_produced_value`] and [`Checker::check_tail`]. Anywhere else,
    /// [`Checker::check_expression`] reports it.
    pub(super) fn check_block_like(&mut self, node: NodeIndex, usage: Usage) -> BlockValue {
        let value = match *self.tree.node(node) {
            Node::IfExpression(expression) => self.check_if(node, expression, usage),
            Node::MatchExpression(expression) => self.check_match(node, expression, usage),
            _ => unreachable!("neither an if nor a match: {node:?}"),
        };
        let node_type = match value {
            BlockValue::Value(value_type) => value_type,
            BlockValue::NoValue | BlockValue::Diverges => Type::Void,
        };
        self.semantic.set_node_type(node, node_type);
        value
    }

    /// Checks the tests and the branches of the `if` at `node` and of the `else if`s chained
    /// to it, and returns what the chain produces, as [`Checker::check_block_like`] does,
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
        let tail = |tree: &Tree<'_>, branch: NodeIndex| match *tree.node(branch) {
            Node::BlockStatement(block) => block.tail,
            _ => unreachable!("a branch of an if is a block"),
        };
        let mut chained = Vec::new();
        let mut last = node;
        let mut current = expression;
        let has_else = loop {
            self.check_condition(current.test, "an `if`");
            let value = self.check_branch(current.consequent, usage, "the `if`");
            branches.push((tail(self.tree, current.consequent), value));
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
                    let value = self.check_branch(current.alternate, usage, "the `if`");
                    branches.push((tail(self.tree, current.alternate), value));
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
            Usage::Value => self.unify_branches(&branches, "The branches of an `if`"),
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

    /// What an `if` or `match` whose value is used produces from the values of its `branches`,
    /// each with the expression it comes from: a value of the type of the first branch that
    /// produces one, which every other such branch must match, or nothing when every branch
    /// jumps. `branches_of` names the branches in the error, such as "The arms of a `match`".
    fn unify_branches(
        &mut self,
        branches: &[(NodeIndex, BlockValue)],
        branches_of: &str,
    ) -> BlockValue {
        // `None` while every branch so far jumps.
        let mut if_type = None;
        for &(value_node, value) in branches {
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
                        "{branches_of} must produce values of the same type, but found types \
                         `{}` and `{}`",
                        self.type_name(first_type),
                        self.type_name(branch_type)
                    );
                    self.report(self.tree.span(value_node), message, None);
                    if_type = Some(Type::Error);
                }
                Some(_) => {}
            }
        }
        if_type.map_or(BlockValue::Diverges, BlockValue::Value)
    }

    /// Checks the branch at `node`, a block that is a branch of an `if` or the body of a
    /// `match` arm, or an expression that is the body of an arm, and returns what it produces.
    /// `owner`, such as "the `if`", is what the branch belongs to, whose value is used as
    /// `usage` says. When that value is used, the branch must produce one, unless every path
    /// through it jumps, and when it is not, the branch must not produce one.
    fn check_branch(&mut self, node: NodeIndex, usage: Usage, owner: &str) -> BlockValue {
        let (value, value_node) = match *self.tree.node(node) {
            Node::BlockStatement(block) => (self.check_block(node, usage), block.tail),
            _ => (self.check_tail(node, usage), node),
        };
        match (usage, value) {
            (Usage::Discarded, BlockValue::Value(value_type)) => {
                self.report_unused_value(value_node, value_type);
                BlockValue::NoValue
            }
            (Usage::Value, BlockValue::NoValue) => {
                let (message, help) = match *self.tree.node(node) {
                    Node::BlockStatement(_) => (
                        format!(
                            "This block must end with a value, because {owner} it belongs to \
                             produces one"
                        ),
                        Some("End the block with an expression, without `;`"),
                    ),
                    _ => (
                        format!("This arm must produce a value, because {owner} produces one"),
                        None,
                    ),
                };
                self.report(self.tree.span(node), message, help);
                BlockValue::Value(Type::Error)
            }
            _ => value,
        }
    }

    /// Checks the discriminant of the `match` at `node`, its patterns and its arms, and returns
    /// what it produces, as [`Checker::check_block_like`] does, without recording its type.
    ///
    /// The discriminant must be a Float64, a String or a Bool, the types of the literal
    /// patterns, and every literal pattern must be of its type. A name pattern declares a
    /// variable of its type. A literal that repeats an earlier one, compared as `==` compares
    /// them, and an arm after a catch-all, `_` or a name, can never run, so they are reported.
    /// The arms must cover every value: one must be a catch-all, unless the discriminant is a
    /// Bool and both `true` and `false` are matched. When the value of the `match` is used,
    /// its arms are as the branches of an `if`, see [`Checker::check_if`].
    pub(super) fn check_match(
        &mut self,
        node: NodeIndex,
        expression: MatchExpression,
        usage: Usage,
    ) -> BlockValue {
        let discriminant_type = self.check_value(expression.discriminant);
        let pattern_type = match discriminant_type {
            Type::Float64 | Type::String | Type::Bool | Type::Error => discriminant_type,
            _ => {
                self.report(
                    self.tree.span(expression.discriminant),
                    format!(
                        "A `match` can only match a value of type `Float64`, `String` or \
                         `Bool`, but found type `{}`",
                        self.type_name(discriminant_type)
                    ),
                    None,
                );
                Type::Error
            }
        };

        // Each arm's value, with the expression it comes from, where a mismatch is reported.
        let mut arms = Vec::new();
        // The value of every literal pattern so far that fits the discriminant.
        let mut matched = Vec::new();
        let mut has_catch_all = false;
        // Children are read by position because reporting mutates the tree.
        for position in 0..expression.arms.len {
            let arm = self.tree.children(expression.arms)[position as usize];
            let Node::MatchArm(arm) = *self.tree.node(arm) else {
                unreachable!("a match holds arms");
            };
            if has_catch_all {
                let patterns = self.tree.children(arm.patterns);
                let span = Span {
                    start: self.tree.span(patterns[0]).start,
                    end: self.tree.span(patterns[patterns.len() - 1]).end,
                };
                self.report(
                    span,
                    "This arm can never run, because an earlier arm matches every value".to_owned(),
                    Some("Remove the arm, or move it before the arm that matches every value"),
                );
            }

            for position in 0..arm.patterns.len {
                let pattern = self.tree.children(arm.patterns)[position as usize];
                match *self.tree.node(pattern) {
                    Node::WildcardPattern => has_catch_all = true,
                    Node::BindingIdentifier => {
                        has_catch_all = true;
                        // A redeclared name has no symbol.
                        let symbol = self.semantic.node_symbol(pattern);
                        if !symbol.is_null() {
                            self.semantic.set_symbol_type(symbol, pattern_type);
                        }
                    }
                    _ => {
                        let literal_type = self.check_expression(pattern);
                        if pattern_type == Type::Error {
                            continue;
                        }
                        if literal_type != pattern_type {
                            let message = format!(
                                "A pattern of type `{}` cannot match a value of type `{}`",
                                self.type_name(literal_type),
                                self.type_name(pattern_type)
                            );
                            self.report(self.tree.span(pattern), message, None);
                            continue;
                        }
                        let value = pattern_value(self.tree, pattern);
                        if matched.contains(&value) {
                            let message = format!(
                                "`{}` is already matched by an earlier pattern",
                                self.tree.text(pattern)
                            );
                            self.report(
                                self.tree.span(pattern),
                                message,
                                Some("Remove the repeated pattern"),
                            );
                        } else {
                            matched.push(value);
                        }
                    }
                }
            }

            let value_node = match *self.tree.node(arm.body) {
                Node::BlockStatement(block) => block.tail,
                _ => arm.body,
            };
            let value = self.check_branch(arm.body, usage, "the `match`");
            arms.push((value_node, value));
        }

        let covers_bool = pattern_type == Type::Bool
            && matched.contains(&PatternValue::Bool(true))
            && matched.contains(&PatternValue::Bool(false));
        if pattern_type != Type::Error && !has_catch_all && !covers_bool {
            self.report(
                self.tree.span(expression.discriminant),
                "This `match` does not cover every value".to_owned(),
                Some("Add an arm that matches every other value, such as `_ => ...`"),
            );
        }

        match usage {
            Usage::Discarded => match completes_normally(self.tree, node) {
                true => BlockValue::NoValue,
                false => BlockValue::Diverges,
            },
            Usage::Value => self.unify_branches(&arms, "The arms of a `match`"),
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

/// The value a literal pattern of a `match` matches, to tell when two patterns match the same
/// one. Numbers are compared as `==` compares them, so `1` and `1.0` are the same, and so are
/// `0` and `-0`, and strings by their text once their escapes are decoded.
#[derive(Debug, PartialEq)]
enum PatternValue {
    Number(f64),
    String(String),
    Bool(bool),
}

/// The value the literal pattern at `pattern` matches.
fn pattern_value(tree: &Tree<'_>, pattern: NodeIndex) -> PatternValue {
    let number = |node: NodeIndex| {
        tree.text(node)
            .parse::<f64>()
            .expect("the lexer only accepts valid numbers")
    };
    match *tree.node(pattern) {
        Node::IntegerLiteral | Node::FloatLiteral => PatternValue::Number(number(pattern)),
        // The parser only negates numbers in a pattern.
        Node::UnaryExpression(expression) => PatternValue::Number(-number(expression.argument)),
        Node::BooleanLiteral => PatternValue::Bool(tree.text(pattern) == "true"),
        Node::StringLiteral => {
            let text = tree.text(pattern);
            // The lexer has validated every escape, so each one is well formed.
            let mut decoded = String::new();
            let mut characters = text[1..text.len() - 1].chars();
            while let Some(character) = characters.next() {
                if character != '\\' {
                    decoded.push(character);
                    continue;
                }
                match characters.next() {
                    Some('n') => decoded.push('\n'),
                    Some('r') => decoded.push('\r'),
                    Some('t') => decoded.push('\t'),
                    Some('u') => {
                        let digits: String = characters
                            .by_ref()
                            .skip(1)
                            .take_while(|&character| character != '}')
                            .collect();
                        let value = u32::from_str_radix(&digits, 16)
                            .expect("the lexer only accepts hexadecimal digits");
                        decoded
                            .push(char::from_u32(value).expect("the lexer only accepts scalars"));
                    }
                    // `\"` and `\\`
                    Some(escaped) => decoded.push(escaped),
                    None => unreachable!("the lexer rejects a trailing backslash"),
                }
            }
            PatternValue::String(decoded)
        }
        _ => unreachable!("not a literal pattern: {pattern:?}"),
    }
}
