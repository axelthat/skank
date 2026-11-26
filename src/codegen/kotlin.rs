use std::fmt::Write;

use crate::analyzer::{Semantic, Type};
use crate::ast::{
    AssignmentOperator, AssignmentStatement, BinaryExpression, BinaryOperator, Node, NodeIndex,
    StringInterpolation, Tree, UnaryExpression, UnaryOperator, VariableDeclaration,
};

/// Generates a Kotlin program whose statements all run inside `main`. Kotlin allows only
/// declarations at the top level of a file, so a top-level statement such as an assignment
/// has nowhere else to go, and the JVM cannot run a file without `main` anyway.
pub(super) fn generate(tree: &Tree<'_>, semantic: &Semantic) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = Kotlin {
        tree,
        semantic,
        output: String::with_capacity(tree.source().len()),
    };
    let body = tree.children(program.body);
    if body.is_empty() {
        generator.output.push_str("fun main() {}\n");
        return generator.output;
    }
    generator.output.push_str("fun main() {\n");
    for &statement in body {
        generator.output.push_str(INDENT);
        generator.emit_statement(statement);
    }
    generator.output.push_str("}\n");
    generator.output
}

const INDENT: &str = "    ";

struct Kotlin<'a, 'source> {
    tree: &'a Tree<'source>,
    semantic: &'a Semantic,
    output: String,
}

impl Kotlin<'_, '_> {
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
            | Node::StringInterpolation(_)
            | Node::StringSegment
            | Node::BinaryExpression(_)
            | Node::UnaryExpression(_)
            | Node::ParenthesizedExpression(_) => unreachable!("not a statement: {node:?}"),
        }
    }

    fn emit_variable_declaration(&mut self, declaration: VariableDeclaration) {
        self.output
            .push_str(if declaration.mutable { "var " } else { "val " });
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
        self.output.push_str(match statement.operator {
            AssignmentOperator::Assign => " = ",
            AssignmentOperator::AddAssign => " += ",
            AssignmentOperator::SubtractAssign => " -= ",
            AssignmentOperator::MultiplyAssign => " *= ",
            AssignmentOperator::DivideAssign => " /= ",
            AssignmentOperator::RemainderAssign => " %= ",
        });
        self.emit_expression(statement.value);
        self.output.push('\n');
    }

    /// Emits the name at `node`, in backticks when Kotlin reserves it.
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
            Node::BoolType => self.output.push_str("Boolean"),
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
            | Node::StringInterpolation(_)
            | Node::StringSegment
            | Node::BinaryExpression(_)
            | Node::UnaryExpression(_)
            | Node::ParenthesizedExpression(_) => unreachable!("not a type: {node:?}"),
        }
    }

    fn emit_expression(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            // Kotlin types `1` as an Int and never converts it to a Double, so an integer
            // literal gets a fractional part.
            Node::IntegerLiteral => {
                self.output.push_str(self.tree.text(node));
                self.output.push_str(".0");
            }
            Node::FloatLiteral => self.output.push_str(self.tree.text(node)),
            Node::IdentifierReference => self.emit_name(node),
            // spelled the same in every target
            Node::BooleanLiteral => self.output.push_str(self.tree.text(node)),
            Node::StringLiteral => self.emit_string_literal(node),
            Node::StringInterpolation(interpolation) => {
                self.emit_string_interpolation(interpolation)
            }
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
            | Node::StringType
            | Node::StringSegment => unreachable!("not an expression: {node:?}"),
        }
    }

    /// Emits a string literal, which Kotlin writes the same way, apart from its text, see
    /// [`Kotlin::emit_string_text`].
    fn emit_string_literal(&mut self, node: NodeIndex) {
        let text = self.tree.text(node);
        self.output.push('"');
        self.emit_string_text(&text[1..text.len() - 1]);
        self.output.push('"');
    }

    /// Emits a string with interpolations as a Kotlin string template. Kotlin converts a Double
    /// to text differently from skank, such as `3.0` for `3`, so a Float64 is converted by the
    /// runtime's `formatNumber`, named in full so that it needs no import. Bool and String are
    /// converted the same way in every target.
    fn emit_string_interpolation(&mut self, interpolation: StringInterpolation) {
        let tree = self.tree;
        self.output.push('"');
        for (position, &part) in tree.children(interpolation.parts).iter().enumerate() {
            // segments are at the even positions, see StringInterpolation::parts
            if position % 2 == 0 {
                self.emit_string_text(tree.text(part));
                continue;
            }
            self.output.push_str("${");
            if self.semantic.node_type(part) == Type::Float64 {
                self.output.push_str("skank.formatNumber(");
                self.emit_expression(part);
                self.output.push(')');
            } else {
                self.emit_expression(part);
            }
            self.output.push('}');
        }
        self.output.push('"');
    }

    /// Emits the text of a string literal or segment, without quotes, which the lexer has
    /// validated. Kotlin has the skank escapes but `\u{...}`, and reads `$` as the start of a
    /// string template.
    fn emit_string_text(&mut self, text: &str) {
        let bytes = text.as_bytes();
        // Text is copied in runs, which only ever end before an ASCII byte, so every run is
        // whole UTF-8 characters.
        let mut run_start = 0;
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                b'$' => {
                    self.output.push_str(&text[run_start..index]);
                    self.output.push_str("\\$");
                    index += 1;
                    run_start = index;
                }
                b'\\' if bytes[index + 1] == b'u' => {
                    self.output.push_str(&text[run_start..index]);
                    // past the `\u{`
                    let digits_start = index + 3;
                    let digits_end = digits_start + text[digits_start..].find('}').unwrap();
                    let digits = &text[digits_start..digits_end];
                    let value = u32::from_str_radix(digits, 16).unwrap();
                    let character = char::from_u32(value).unwrap();
                    // Kotlin's `\u` takes four digits, one UTF-16 unit, so a character past
                    // `FFFF` is spelled as its surrogate pair.
                    let mut units = [0; 2];
                    for unit in character.encode_utf16(&mut units) {
                        let _ = write!(self.output, "\\u{unit:04X}");
                    }
                    index = digits_end + 1;
                    run_start = index;
                }
                // Every other escape is two bytes and spelled the same in Kotlin. Skipping both
                // keeps the second backslash of `\\` from starting another escape.
                b'\\' => index += 2,
                _ => index += 1,
            }
        }
        self.output.push_str(&text[run_start..]);
    }

    fn emit_binary_expression(&mut self, expression: BinaryExpression) {
        self.emit_operand(expression.left);
        self.output.push_str(match expression.operator {
            BinaryOperator::Add => " + ",
            BinaryOperator::Subtract => " - ",
            BinaryOperator::Multiply => " * ",
            BinaryOperator::Divide => " / ",
            // the remainder with the sign of the dividend, as in Rust
            BinaryOperator::Remainder => " % ",
            BinaryOperator::Equal => " == ",
            BinaryOperator::NotEqual => " != ",
            BinaryOperator::LessThan => " < ",
            BinaryOperator::GreaterThan => " > ",
            BinaryOperator::LessThanEqual => " <= ",
            BinaryOperator::GreaterThanEqual => " >= ",
            BinaryOperator::LogicalAnd => " && ",
            BinaryOperator::LogicalOr => " || ",
        });
        self.emit_operand(expression.right);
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

/// Whether Kotlin rejects `name` as a variable name unless it is in backticks. Checked with
/// `kotlinc` by declaring and reading a variable of each name.
fn is_reserved(name: &str) -> bool {
    // Kotlin reserves every name made only of underscores, such as `_` and `__`.
    if name.bytes().all(|byte| byte == b'_') {
        return true;
    }
    matches!(
        name,
        "as" | "break"
            | "class"
            | "continue"
            | "do"
            | "else"
            | "false"
            | "for"
            | "fun"
            | "if"
            | "in"
            | "interface"
            | "is"
            | "null"
            | "object"
            | "package"
            | "return"
            | "super"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typealias"
            | "typeof"
            | "val"
            | "var"
            | "when"
            | "while"
    )
}
