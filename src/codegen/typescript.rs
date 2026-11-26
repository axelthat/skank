use crate::analyzer::{Semantic, Type};
use crate::ast::{
    AssignmentExpression, AssignmentOperator, BinaryExpression, BinaryOperator, CallExpression,
    FunctionDeclaration, Node, NodeIndex, ReturnStatement, StringInterpolation, Tree,
    UnaryExpression, UnaryOperator, VariableDeclaration,
};
use crate::keyword::RESERVED_WORD;

use super::INDENT;

/// Generates a TypeScript module: every function, followed by a call to `main`. It always ends
/// with `export {};`, which makes TypeScript treat it as a module whatever the compiler
/// options. A script would share the global scope with names such as `name` and `length`,
/// which would then be rejected as names.
pub(super) fn generate(tree: &Tree<'_>, semantic: &Semantic) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = TypeScript {
        tree,
        semantic,
        output: String::with_capacity(tree.source().len()),
        depth: 0,
    };
    for &function in tree.children(program.body) {
        let Node::FunctionDeclaration(declaration) = *tree.node(function) else {
            unreachable!("the program holds only functions");
        };
        generator.emit_function_declaration(declaration);
        generator.output.push_str("\n\n");
    }
    generator.output.push_str("main();\n");
    generator.output.push_str("export {};\n");
    generator.output
}

struct TypeScript<'a, 'source> {
    tree: &'a Tree<'source>,
    semantic: &'a Semantic,
    output: String,
    /// The number of blocks enclosing the current statement.
    depth: u32,
}

impl TypeScript<'_, '_> {
    /// Emits a function, without a line break after its closing brace. A function without a
    /// return type gets none, which TypeScript infers as `void`.
    fn emit_function_declaration(&mut self, declaration: FunctionDeclaration) {
        let tree = self.tree;
        self.output.push_str("function ");
        self.emit_name(declaration.name);
        self.output.push('(');
        for (position, &parameter) in super::parameters(tree, declaration.params)
            .iter()
            .enumerate()
        {
            let Node::FormalParameter(formal) = *tree.node(parameter) else {
                unreachable!("a parameter list holds parameters");
            };
            if position > 0 {
                self.output.push_str(", ");
            }
            self.emit_name(formal.binding);
            self.output.push_str(": ");
            self.emit_type(formal.type_annotation);
        }
        self.output.push(')');
        if !declaration.return_type.is_null() {
            self.output.push_str(": ");
            self.emit_type(declaration.return_type);
        }
        self.output.push(' ');
        self.emit_block(declaration.body);
    }

    /// Emits the braces of a function body around the statements that can run, see
    /// [`super::reachable_statements`].
    fn emit_block(&mut self, body: NodeIndex) {
        let statements = super::reachable_statements(self.tree, body);
        if statements.is_empty() {
            self.output.push_str("{}");
            return;
        }
        self.output.push_str("{\n");
        self.depth += 1;
        for &statement in statements {
            self.emit_statement(statement);
        }
        self.depth -= 1;
        self.emit_indent();
        self.output.push('}');
    }

    fn emit_indent(&mut self) {
        for _ in 0..self.depth {
            self.output.push_str(INDENT);
        }
    }

    /// Emits a statement on a line of its own.
    fn emit_statement(&mut self, node: NodeIndex) {
        self.emit_indent();
        match *self.tree.node(node) {
            Node::VariableDeclaration(declaration) => self.emit_variable_declaration(declaration),
            Node::FunctionDeclaration(declaration) => {
                self.emit_function_declaration(declaration);
                self.output.push('\n');
            }
            Node::ExpressionStatement(statement) => {
                self.emit_expression(statement.expression);
                self.output.push_str(";\n");
            }
            Node::ReturnStatement(statement) => self.emit_return_statement(statement),
            Node::Program(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::FunctionBody(_)
            | Node::CallExpression(_)
            | Node::AssignmentExpression(_)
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

    fn emit_return_statement(&mut self, statement: ReturnStatement) {
        self.output.push_str("return");
        if !statement.argument.is_null() {
            self.output.push(' ');
            self.emit_expression(statement.argument);
        }
        self.output.push_str(";\n");
    }

    fn emit_assignment_expression(&mut self, expression: AssignmentExpression) {
        self.emit_name(expression.target);
        self.output.push_str(match expression.operator {
            AssignmentOperator::Assign => " = ",
            AssignmentOperator::AddAssign => " += ",
            AssignmentOperator::SubtractAssign => " -= ",
            AssignmentOperator::MultiplyAssign => " *= ",
            AssignmentOperator::DivideAssign => " /= ",
            AssignmentOperator::RemainderAssign => " %= ",
        });
        self.emit_expression(expression.value);
    }

    fn emit_call_expression(&mut self, expression: CallExpression) {
        let tree = self.tree;
        self.emit_name(expression.callee);
        self.output.push('(');
        for (position, &argument) in tree.children(expression.arguments).iter().enumerate() {
            if position > 0 {
                self.output.push_str(", ");
            }
            self.emit_expression(argument);
        }
        self.output.push(')');
    }

    /// Emits the type annotation at `node`.
    fn emit_type(&mut self, node: NodeIndex) {
        self.output.push_str(match *self.tree.node(node) {
            Node::Float64Type => "number",
            Node::BoolType => "boolean",
            Node::StringType => "string",
            Node::Program(_)
            | Node::FunctionDeclaration(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::FunctionBody(_)
            | Node::VariableDeclaration(_)
            | Node::ReturnStatement(_)
            | Node::ExpressionStatement(_)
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
            | Node::AssignmentExpression(_)
            | Node::ParenthesizedExpression(_)
            | Node::CallExpression(_) => unreachable!("not a type: {node:?}"),
        });
    }

    /// Emits the name at `node`. TypeScript has no way to escape a reserved word, so one is
    /// prefixed with the word no skank name may contain, which keeps it from colliding. A name
    /// whose symbol shadows another is renamed instead, see [`super::shadowing_name`].
    fn emit_name(&mut self, node: NodeIndex) {
        if let Some(name) = super::shadowing_name(self.tree, self.semantic, node) {
            self.output.push_str(&name);
            return;
        }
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
            Node::CallExpression(expression) => self.emit_call_expression(expression),
            Node::AssignmentExpression(expression) => self.emit_assignment_expression(expression),
            // the tree's shape already holds the grouping, see super::operand
            Node::ParenthesizedExpression(expression) => {
                self.emit_expression(expression.expression)
            }
            Node::Program(_)
            | Node::FunctionDeclaration(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::FunctionBody(_)
            | Node::ReturnStatement(_)
            | Node::ExpressionStatement(_)
            | Node::VariableDeclaration(_)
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
        Type::Void => unreachable!("no value has the type Void"),
    }
}
