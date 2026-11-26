use crate::analyzer::{Semantic, Type};
use crate::ast::{
    AssignmentOperator, AssignmentStatement, BinaryExpression, BinaryOperator, Node, NodeIndex,
    Tree, UnaryExpression, UnaryOperator, VariableDeclaration,
};

/// Generates top-level Swift code, meant to be compiled as `main.swift`.
pub(super) fn generate(tree: &Tree<'_>, semantic: &Semantic) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = Swift {
        tree,
        semantic,
        output: String::with_capacity(tree.source().len()),
    };
    for &statement in tree.children(program.body) {
        generator.emit_statement(statement);
    }
    generator.output
}

struct Swift<'a, 'source> {
    tree: &'a Tree<'source>,
    semantic: &'a Semantic,
    output: String,
}

impl Swift<'_, '_> {
    fn emit_statement(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::AssignmentStatement(statement) => self.emit_assignment_statement(statement),
            Node::VariableDeclaration(declaration) => self.emit_variable_declaration(declaration),
            Node::Program(_)
            | Node::BindingIdentifier
            | Node::IdentifierReference
            | Node::Float64Type
            | Node::BoolType
            | Node::StringType
            | Node::IntegerLiteral
            | Node::FloatLiteral
            | Node::BooleanLiteral
            | Node::StringLiteral
            | Node::BinaryExpression(_)
            | Node::UnaryExpression(_)
            | Node::ParenthesizedExpression(_) => unreachable!("not a statement: {node:?}"),
        }
    }

    fn emit_variable_declaration(&mut self, declaration: VariableDeclaration) {
        self.output
            .push_str(if declaration.mutable { "var " } else { "let " });
        self.emit_name(declaration.binding);
        if !declaration.type_annotation.is_null() {
            self.output.push_str(": ");
            self.emit_type(declaration.type_annotation);
        }
        self.output.push_str(" = ");
        self.emit_expression(declaration.init);
        self.output.push('\n');
    }

    fn emit_assignment_statement(&mut self, statement: AssignmentStatement) {
        self.emit_name(statement.target);
        let operator = match statement.operator {
            AssignmentOperator::Assign => " = ",
            AssignmentOperator::AddAssign => " += ",
            AssignmentOperator::SubtractAssign => " -= ",
            AssignmentOperator::MultiplyAssign => " *= ",
            AssignmentOperator::DivideAssign => " /= ",
            // Double has no `%=`, see emit_binary_expression.
            AssignmentOperator::RemainderAssign => {
                self.output
                    .push_str(".formTruncatingRemainder(dividingBy: ");
                self.emit_expression(statement.value);
                self.output.push_str(")\n");
                return;
            }
        };
        self.output.push_str(operator);
        self.emit_expression(statement.value);
        self.output.push('\n');
    }

    /// Emits the name at `node`, in backticks when Swift reserves it.
    fn emit_name(&mut self, node: NodeIndex) {
        let name = self.tree.text(node);
        if is_reserved(name) {
            self.output.push('`');
            self.output.push_str(name);
            self.output.push('`');
        } else {
            self.output.push_str(name);
        }
    }

    fn emit_type(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::Float64Type => self.output.push_str("Double"),
            Node::BoolType => self.output.push_str("Bool"),
            Node::StringType => self.output.push_str("String"),
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::AssignmentStatement(_)
            | Node::BindingIdentifier
            | Node::IdentifierReference
            | Node::IntegerLiteral
            | Node::FloatLiteral
            | Node::BooleanLiteral
            | Node::StringLiteral
            | Node::BinaryExpression(_)
            | Node::UnaryExpression(_)
            | Node::ParenthesizedExpression(_) => unreachable!("not a type: {node:?}"),
        }
    }

    fn emit_expression(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            // Swift infers `1` as an Int, so an integer literal gets a fractional part to stay
            // a Double.
            Node::IntegerLiteral => {
                self.output.push_str(self.tree.text(node));
                self.output.push_str(".0");
            }
            Node::FloatLiteral => self.output.push_str(self.tree.text(node)),
            Node::IdentifierReference => self.emit_name(node),
            // spelled the same in every target
            Node::BooleanLiteral => self.output.push_str(self.tree.text(node)),
            // Swift has every skank escape, with the same meaning and the same limits on
            // `\u{...}`, so a literal is copied as written.
            Node::StringLiteral => self.output.push_str(self.tree.text(node)),
            Node::BinaryExpression(expression) => self.emit_binary_expression(expression),
            Node::UnaryExpression(expression) => self.emit_unary_expression(expression),
            // the tree's shape already holds the grouping, see super::operand
            Node::ParenthesizedExpression(expression) => {
                self.emit_expression(expression.expression)
            }
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::AssignmentStatement(_)
            | Node::BindingIdentifier
            | Node::Float64Type
            | Node::BoolType
            | Node::StringType => unreachable!("not an expression: {node:?}"),
        }
    }

    fn emit_binary_expression(&mut self, expression: BinaryExpression) {
        let operator = match expression.operator {
            BinaryOperator::Add => "+",
            BinaryOperator::Subtract => "-",
            BinaryOperator::Multiply => "*",
            BinaryOperator::Divide => "/",
            // Double has no `%`. truncatingRemainder is the remainder with the sign of the
            // dividend, as `%` gives in Rust, Kotlin and TypeScript.
            BinaryOperator::Remainder => {
                self.emit_operand(expression.left);
                self.output.push_str(".truncatingRemainder(dividingBy: ");
                self.emit_expression(expression.right);
                self.output.push(')');
                return;
            }
            BinaryOperator::Equal | BinaryOperator::NotEqual if self.is_string(expression.left) => {
                self.emit_string_equality(expression);
                return;
            }
            BinaryOperator::Equal => "==",
            BinaryOperator::NotEqual => "!=",
            BinaryOperator::LessThan => "<",
            BinaryOperator::GreaterThan => ">",
            BinaryOperator::LessThanEqual => "<=",
            BinaryOperator::GreaterThanEqual => ">=",
            BinaryOperator::LogicalAnd => "&&",
            BinaryOperator::LogicalOr => "||",
        };
        self.emit_operand(expression.left);
        self.output.push(' ');
        self.output.push_str(operator);
        self.output.push(' ');
        self.emit_operand(expression.right);
    }

    /// Emits `==` or `!=` between two strings as a comparison of their Unicode scalars. Swift's
    /// own `==` on strings also holds for canonically equivalent ones, such as `"\u{E9}"` and
    /// `"e\u{301}"`, which Kotlin and TypeScript tell apart, as skank does.
    fn emit_string_equality(&mut self, expression: BinaryExpression) {
        if expression.operator == BinaryOperator::NotEqual {
            self.output.push('!');
        }
        self.emit_operand(expression.left);
        self.output.push_str(".unicodeScalars.elementsEqual(");
        self.emit_expression(expression.right);
        self.output.push_str(".unicodeScalars)");
    }

    /// Whether the expression at `node` is a String. Only literals and variables can be, as no
    /// operation produces a String.
    fn is_string(&self, node: NodeIndex) -> bool {
        let (node, _) = super::operand(self.tree, node);
        match *self.tree.node(node) {
            Node::StringLiteral => true,
            Node::IdentifierReference => {
                let symbol = self.semantic.node_symbol(node);
                self.semantic.symbol_type(symbol) == Type::String
            }
            _ => false,
        }
    }

    /// Emits the operand of an operation, wrapped in parentheses when it is an operation
    /// itself, see [`super::operand`].
    fn emit_operand(&mut self, node: NodeIndex) {
        let (node, parenthesize) = super::operand(self.tree, node);
        if parenthesize {
            self.output.push('(');
            self.emit_expression(node);
            self.output.push(')');
        } else {
            self.emit_expression(node);
        }
    }

    fn emit_unary_expression(&mut self, expression: UnaryExpression) {
        // A nested negation is parenthesized by emit_operand, so `- -1` never becomes `--1`,
        // which Kotlin and TypeScript read as a decrement and Swift rejects as `- -1`.
        self.output.push_str(match expression.operator {
            UnaryOperator::Negate => "-",
            UnaryOperator::LogicalNot => "!",
        });
        self.emit_operand(expression.argument);
    }
}

/// Whether Swift 6 rejects `name` as a variable name unless it is in backticks. Checked with
/// `swiftc` by declaring and reading a variable of each name.
fn is_reserved(name: &str) -> bool {
    matches!(
        name,
        "_" | "Any"
            | "Self"
            | "as"
            | "associatedtype"
            | "await"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "continue"
            | "default"
            | "defer"
            | "deinit"
            | "do"
            | "else"
            | "enum"
            | "extension"
            | "fallthrough"
            | "false"
            | "fileprivate"
            | "for"
            | "func"
            | "guard"
            | "if"
            | "import"
            | "in"
            | "init"
            | "inout"
            | "internal"
            | "is"
            | "let"
            | "nil"
            | "operator"
            | "precedencegroup"
            | "private"
            | "protocol"
            | "public"
            | "repeat"
            | "rethrows"
            | "return"
            | "self"
            | "static"
            | "struct"
            | "subscript"
            | "super"
            | "switch"
            | "throw"
            | "throws"
            | "true"
            | "try"
            | "typealias"
            | "var"
            | "where"
            | "while"
    )
}
