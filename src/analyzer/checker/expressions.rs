use super::{Checker, Usage};
use crate::analyzer::semantic::{SymbolKind, Type};
use crate::ast::{
    BinaryExpression, BinaryOperator, Node, NodeIndex, StringInterpolation, UnaryExpression,
    UnaryOperator,
};

impl Checker<'_, '_> {
    /// The type of the expression at `node`, which is also recorded for codegen, see
    /// [`Semantic::node_type`](crate::analyzer::Semantic::node_type).
    pub(super) fn check_expression(&mut self, node: NodeIndex) -> Type {
        let expression_type = match *self.tree.node(node) {
            Node::SelfExpression => self.check_self_expression(node),
            Node::MemberExpression(expression) => self.check_member_value(node, expression),
            Node::StructExpression(expression) => self.check_struct_expression(expression),
            // every number is a Float64, with or without a fractional part
            Node::IntegerLiteral | Node::FloatLiteral => Type::Float64,
            Node::BooleanLiteral => Type::Bool,
            Node::StringLiteral => Type::String,
            Node::StringInterpolation(interpolation) => {
                self.check_string_interpolation(interpolation)
            }
            Node::IdentifierReference => self.check_identifier_reference(node),
            Node::BinaryExpression(expression) => self.check_binary_expression(node, expression),
            Node::UnaryExpression(expression) => self.check_unary_expression(node, expression),
            Node::AssignmentExpression(expression) => self.check_assignment_expression(expression),
            Node::CallExpression(expression) => self.check_call_expression(node, expression),
            Node::ParenthesizedExpression(expression) => {
                self.check_expression(expression.expression)
            }
            Node::IfExpression(_) | Node::MatchExpression(_) => {
                self.check_misplaced_block_like(node)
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
        };
        self.semantic.set_node_type(node, expression_type);
        expression_type
    }

    /// Reports the `if` or `match` at `node`, which is used as a value where not every target
    /// can produce one from it, see [`Checker::check_block_like`]. It is still checked as a
    /// value, so the mistakes in it are reported too, and typed as an error.
    fn check_misplaced_block_like(&mut self, node: NodeIndex) -> Type {
        let (construct, help) = match *self.tree.node(node) {
            Node::IfExpression(expression) => {
                self.check_if(node, expression, Usage::Value);
                (
                    "An `if`",
                    "Assign the value of the `if` to a variable first",
                )
            }
            Node::MatchExpression(expression) => {
                self.check_match(node, expression, Usage::Value);
                (
                    "A `match`",
                    "Assign the value of the `match` to a variable first",
                )
            }
            _ => unreachable!("neither an if nor a match: {node:?}"),
        };
        self.report(
            self.tree.span(node),
            format!(
                "{construct} can only produce a value as the initializer of a variable, the \
                 value of an assignment, the argument of a `return`, or the last expression of \
                 a block"
            ),
            Some(help),
        );
        Type::Error
    }

    /// Checks every interpolated expression. A value of any type but a struct can be converted
    /// to text, so an interpolation is always a String, even when an expression in it has an
    /// error. A struct has no text of its own, which would differ between the targets.
    fn check_string_interpolation(&mut self, interpolation: StringInterpolation) -> Type {
        // Expressions are at the odd positions, between segments. Children are read by
        // position because reporting mutates the tree.
        for position in (1..interpolation.parts.len).step_by(2) {
            let expression = self.tree.children(interpolation.parts)[position as usize];
            let expression_type = self.check_value(expression);
            if let Type::Struct(_) = expression_type {
                let struct_name = self.type_name(expression_type);
                self.report(
                    self.tree.span(expression),
                    format!("A value of struct `{struct_name}` cannot be interpolated"),
                    Some("Interpolate its fields instead, such as `\\(user.name)`"),
                );
            }
        }
        Type::String
    }

    /// The type of `self`, which is the struct of its method. The binder has reported a `self`
    /// outside a method already, so it is typed as an error.
    fn check_self_expression(&mut self, node: NodeIndex) -> Type {
        let symbol = self.semantic.node_symbol(node);
        if symbol.is_null() {
            return Type::Error;
        }
        self.semantic.symbol_type(symbol)
    }

    /// The type of the symbol the reference at `node` refers to. The binder has reported an
    /// unresolved reference already, so it is typed as an error to stay silent from here on.
    ///
    /// A function cannot be read as a value, because skank has no function types, so it can
    /// only be called, which [`Checker::check_call_expression`] handles without reading it here.
    /// A struct cannot be read as a value either, only named in a struct literal, a type, or a
    /// static method call.
    fn check_identifier_reference(&mut self, node: NodeIndex) -> Type {
        let symbol = self.semantic.node_symbol(node);
        if symbol.is_null() {
            return Type::Error;
        }
        let name = self.tree.text(node);
        match self.semantic.symbol(symbol).kind {
            SymbolKind::Function => {
                self.report(
                    self.tree.span(node),
                    format!("`{name}` is a function and cannot be used as a value"),
                    Some("Call the function with `()`"),
                );
                return Type::Error;
            }
            SymbolKind::Struct => {
                self.report(
                    self.tree.span(node),
                    format!("`{name}` is a struct and cannot be used as a value"),
                    Some("Create a value with a struct literal, such as `User { ... }`"),
                );
                return Type::Error;
            }
            SymbolKind::Variable | SymbolKind::Parameter | SymbolKind::SelfParameter => {}
        }
        // References only resolve to earlier declarations, whose types are checked already.
        let symbol_type = self.semantic.symbol_type(symbol);
        debug_assert_ne!(symbol_type, Type::Unresolved);
        symbol_type
    }

    /// The type a binary operation produces, given the types of its operands:
    ///
    /// - `+`, `-`, `*`, `/` and `%` take two Float64 and produce a Float64.
    /// - `+` also takes two String and produces their concatenation, a String. A String and a
    ///   value of another type are not concatenated, because interpolation converts the value
    ///   to text explicitly.
    /// - `<`, `>`, `<=` and `>=` take two Float64 and produce a Bool. Bool has no order,
    ///   because Swift's `Bool` has no `<`.
    /// - `==` and `!=` take two operands of the same type and produce a Bool. Strings are equal
    ///   when they hold the same Unicode scalars, not when they are only canonically
    ///   equivalent, as Swift would have them.
    /// - `&&` and `||` take two Bool and produce a Bool.
    /// - `&`, `|` and `^` take two Float64 and produce a Float64. Each operand is converted to
    ///   a 32-bit signed integer for the operation, and the result back to a Float64.
    ///
    /// An operation on operands of any other types is reported and typed as an error, so the
    /// mistake is not reported again where its value is used.
    fn check_binary_expression(&mut self, node: NodeIndex, expression: BinaryExpression) -> Type {
        let left_type = self.check_value(expression.left);
        let right_type = self.check_value(expression.right);
        if left_type == Type::Error || right_type == Type::Error {
            return Type::Error;
        }

        let both_float64 = left_type == Type::Float64 && right_type == Type::Float64;
        let both_bool = left_type == Type::Bool && right_type == Type::Bool;
        let both_string = left_type == Type::String && right_type == Type::String;
        let result_type = match expression.operator {
            BinaryOperator::Add if both_string => Some(Type::String),
            BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::Divide
            | BinaryOperator::Remainder => both_float64.then_some(Type::Float64),
            BinaryOperator::LessThan
            | BinaryOperator::GreaterThan
            | BinaryOperator::LessThanEqual
            | BinaryOperator::GreaterThanEqual => both_float64.then_some(Type::Bool),
            BinaryOperator::Equal | BinaryOperator::NotEqual => {
                (left_type == right_type).then_some(Type::Bool)
            }
            BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr => {
                both_bool.then_some(Type::Bool)
            }
            BinaryOperator::BitwiseAnd | BinaryOperator::BitwiseOr | BinaryOperator::BitwiseXor => {
                both_float64.then_some(Type::Float64)
            }
        };
        if let Some(result_type) = result_type {
            return result_type;
        }

        let operator = expression.operator.to_token().lexeme();
        let operator = operator.expect("operators have fixed text");
        let message = format!(
            "Operator `{operator}` cannot be applied to types `{}` and `{}`",
            self.type_name(left_type),
            self.type_name(right_type)
        );
        self.report(self.tree.span(node), message, None);
        Type::Error
    }

    /// The type a prefix operation produces, given the type of its operand: `-` and `~` take a
    /// Float64 and produce a Float64, and `!` takes a Bool and produces a Bool. `~` converts its
    /// operand to a 32-bit signed integer, as the binary bitwise operators do. Any other operand
    /// is reported and typed as an error, as in [`Checker::check_binary_expression`].
    fn check_unary_expression(&mut self, node: NodeIndex, expression: UnaryExpression) -> Type {
        let argument_type = self.check_value(expression.argument);
        if argument_type == Type::Error {
            return Type::Error;
        }

        let operand_type = match expression.operator {
            UnaryOperator::Negate | UnaryOperator::BitwiseNot => Type::Float64,
            UnaryOperator::LogicalNot => Type::Bool,
        };
        if argument_type == operand_type {
            return operand_type;
        }

        let operator = expression.operator.to_token().lexeme();
        let operator = operator.expect("operators have fixed text");
        let message = format!(
            "Operator `{operator}` cannot be applied to type `{}`",
            self.type_name(argument_type)
        );
        self.report(self.tree.span(node), message, None);
        Type::Error
    }
}
