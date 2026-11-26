use crate::analyzer::{Semantic, Type};
use crate::ast::{
    AssignmentOperator, AssignmentStatement, BinaryExpression, BinaryOperator, Node, NodeIndex,
    StringInterpolation, Tree, UnaryExpression, UnaryOperator, VariableDeclaration,
};
use crate::keyword::RESERVED_WORD;

/// Generates a TypeScript module. It always ends with `export {};`, which makes TypeScript
/// treat it as a module whatever the compiler options. A script would share the global scope
/// with names such as `name` and `length`, which would then be rejected as variable names.
pub(super) fn generate(tree: &Tree<'_>, semantic: &Semantic) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = TypeScript {
        tree,
        semantic,
        output: String::with_capacity(tree.source().len()),
    };
    for &statement in tree.children(program.body) {
        generator.emit_statement(statement);
    }
    generator.output.push_str("export {};\n");
    generator.output
}

struct TypeScript<'a, 'source> {
    tree: &'a Tree<'source>,
    semantic: &'a Semantic,
    output: String,
}

impl TypeScript<'_, '_> {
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
        self.output.push_str(if declaration.mutable {
            "let "
        } else {
            "const "
        });
        self.emit_name(declaration.binding);
        // Every declaration states its type, even when skank infers it. A `const` without one
        // would take the literal type of a literal initializer, such as `1`, and TypeScript
        // rejects `==` between two literal types that cannot be equal (TS2367), so
        // `let a = 1; let b = 2; let c = a == b;` would not compile.
        let symbol = self.semantic.node_symbol(declaration.binding);
        self.output.push_str(": ");
        self.output
            .push_str(type_name(self.semantic.symbol_type(symbol)));
        self.output.push_str(" = ");
        self.emit_expression(declaration.init);
        self.output.push_str(";\n");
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
        self.output.push_str(";\n");
    }

    /// Emits the name at `node`. TypeScript has no way to escape a reserved word, so one is
    /// prefixed with the word no skank name may contain, which keeps it from colliding.
    fn emit_name(&mut self, node: NodeIndex) {
        let name = self.tree.text(node);
        if is_reserved(name) {
            self.output.push_str(RESERVED_WORD);
        }
        self.output.push_str(name);
    }

    fn emit_expression(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            // Every TypeScript number is a double already, so literals are copied as written.
            Node::IntegerLiteral | Node::FloatLiteral => {
                self.output.push_str(self.tree.text(node));
            }
            Node::IdentifierReference => self.emit_name(node),
            // spelled the same in every target
            Node::BooleanLiteral => self.output.push_str(self.tree.text(node)),
            // TypeScript has every skank escape, with the same meaning, so a literal is copied
            // as written.
            Node::StringLiteral => self.output.push_str(self.tree.text(node)),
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

    fn emit_binary_expression(&mut self, expression: BinaryExpression) {
        let is_equality = matches!(
            expression.operator,
            BinaryOperator::Equal | BinaryOperator::NotEqual
        );
        let left_literal = self.literal_type(expression.left);
        match left_literal {
            // TypeScript rejects `===` between two literal types that cannot be equal
            // (TS2367), such as `1 === 2`, so the left operand is widened to its plain type.
            Some(literal_type) if is_equality && self.literal_type(expression.right).is_some() => {
                // `as` binds more tightly than any operator, so an operation is parenthesized.
                self.output.push('(');
                self.emit_operand(expression.left);
                self.output.push_str(" as ");
                self.output.push_str(literal_type);
                self.output.push(')');
            }
            _ => self.emit_operand(expression.left),
        }
        self.output.push_str(match expression.operator {
            BinaryOperator::Add => " + ",
            BinaryOperator::Subtract => " - ",
            BinaryOperator::Multiply => " * ",
            BinaryOperator::Divide => " / ",
            // the remainder with the sign of the dividend, as in Rust
            BinaryOperator::Remainder => " % ",
            // Strict equality never converts its operands, which matches skank, whose
            // operands always have the same type.
            BinaryOperator::Equal => " === ",
            BinaryOperator::NotEqual => " !== ",
            BinaryOperator::LessThan => " < ",
            BinaryOperator::GreaterThan => " > ",
            BinaryOperator::LessThanEqual => " <= ",
            BinaryOperator::GreaterThanEqual => " >= ",
            BinaryOperator::LogicalAnd => " && ",
            BinaryOperator::LogicalOr => " || ",
        });
        self.emit_operand(expression.right);
    }

    /// Emits a string with interpolations as a template literal. TypeScript converts a number
    /// to text as skank defines it, which is ECMAScript's conversion, so every expression is
    /// interpolated as it is, without the runtime.
    fn emit_string_interpolation(&mut self, interpolation: StringInterpolation) {
        let tree = self.tree;
        self.output.push('`');
        for (position, &part) in tree.children(interpolation.parts).iter().enumerate() {
            // segments are at the even positions, see StringInterpolation::parts
            if position % 2 == 0 {
                self.emit_template_text(tree.text(part));
                continue;
            }
            self.output.push_str("${");
            self.emit_expression(part);
            self.output.push('}');
        }
        self.output.push('`');
    }

    /// Emits the text of a segment, which the lexer has validated, inside a template literal.
    /// A template has every skank escape, but ends at a backtick and reads `${` as the start of
    /// a substitution, so both are escaped.
    fn emit_template_text(&mut self, text: &str) {
        let bytes = text.as_bytes();
        // Text is copied in runs, which only ever end before an ASCII byte, so every run is
        // whole UTF-8 characters.
        let mut run_start = 0;
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                byte @ (b'`' | b'$') => {
                    self.output.push_str(&text[run_start..index]);
                    self.output.push('\\');
                    self.output.push(byte as char);
                    index += 1;
                    run_start = index;
                }
                // Every escape starts with two bytes that are copied as they are. Skipping both
                // keeps the second backslash of `\\` from escaping what follows it.
                b'\\' => index += 2,
                _ => index += 1,
            }
        }
        self.output.push_str(&text[run_start..]);
    }

    /// The plain type of the expression at `node` when TypeScript may give it a literal type
    /// instead, such as `1` or `true`:
    ///
    /// - A literal, and a negated number literal, have a literal type.
    /// - A Bool variable may have one, although its declaration states `boolean`, because
    ///   `boolean` is the union `true | false`, and TypeScript narrows a variable of a union
    ///   type to the type of the value last assigned to it.
    /// - `!`, `&&` and `||` may have one, depending on their operands: `!true` is `false`, and
    ///   so is `a && false` for any `a`. They are treated as always having one, because a
    ///   needless `as boolean` is harmless.
    ///
    /// A Float64 variable never has a literal type, because its declaration states `number`,
    /// which is no union. A comparison, such as `a < b`, has the plain type `boolean`.
    fn literal_type(&self, node: NodeIndex) -> Option<&'static str> {
        let (node, _) = super::operand(self.tree, node);
        match *self.tree.node(node) {
            Node::IntegerLiteral | Node::FloatLiteral => Some("number"),
            Node::BooleanLiteral => Some("boolean"),
            Node::StringLiteral => Some("string"),
            Node::IdentifierReference => {
                (self.semantic.node_type(node) == Type::Bool).then_some("boolean")
            }
            // A negated number literal is emitted as `-1`, which has the literal type `-1`.
            // A doubly negated one is emitted as `-(-1)`, which is a plain number.
            Node::UnaryExpression(expression) => match expression.operator {
                UnaryOperator::Negate => {
                    let (argument, _) = super::operand(self.tree, expression.argument);
                    matches!(
                        self.tree.node(argument),
                        Node::IntegerLiteral | Node::FloatLiteral
                    )
                    .then_some("number")
                }
                UnaryOperator::LogicalNot => Some("boolean"),
            },
            Node::BinaryExpression(expression) => matches!(
                expression.operator,
                BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr
            )
            .then_some("boolean"),
            _ => None,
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

/// Whether a TypeScript module rejects `name` as a variable name. Checked with `tsc --strict`
/// by declaring and reading a variable of each name.
fn is_reserved(name: &str) -> bool {
    matches!(
        name,
        "arguments"
            | "await"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "eval"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "implements"
            | "import"
            | "in"
            | "instanceof"
            | "interface"
            | "let"
            | "new"
            | "null"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "return"
            | "static"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
    )
}

/// The TypeScript spelling of `value_type`.
fn type_name(value_type: Type) -> &'static str {
    match value_type {
        Type::Float64 => "number",
        Type::Bool => "boolean",
        Type::String => "string",
        Type::Unresolved | Type::Error => unreachable!("codegen runs on error-free trees only"),
    }
}
