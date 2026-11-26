use crate::analyzer::{Semantic, Type};
use crate::ast::{
    AssignmentExpression, AssignmentOperator, BinaryExpression, BinaryOperator, CallExpression,
    FunctionDeclaration, Node, NodeIndex, ReturnStatement, StringInterpolation, Tree,
    UnaryExpression, UnaryOperator, VariableDeclaration,
};

use super::INDENT;

/// Generates Swift code meant to be compiled as `main.swift`: every function, followed by a
/// call to `main`, which is the only top-level code. It imports the skank runtime module only
/// when it uses the runtime.
pub(super) fn generate(tree: &Tree<'_>, semantic: &Semantic) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = Swift {
        tree,
        semantic,
        output: String::with_capacity(tree.source().len()),
        depth: 0,
        uses_runtime: false,
    };
    for &function in tree.children(program.body) {
        let Node::FunctionDeclaration(declaration) = *tree.node(function) else {
            unreachable!("the program holds only functions");
        };
        generator.emit_function_declaration(declaration);
        generator.output.push_str("\n\n");
    }
    generator.output.push_str("main()\n");
    if generator.uses_runtime {
        generator.output.insert_str(0, "import skank\n\n");
    }
    generator.output
}

struct Swift<'a, 'source> {
    tree: &'a Tree<'source>,
    semantic: &'a Semantic,
    output: String,
    /// The number of blocks enclosing the current statement.
    depth: u32,
    /// Whether the output calls the skank runtime, so it must import it.
    uses_runtime: bool,
}

impl Swift<'_, '_> {
    /// Emits a function, without a line break after its closing brace. Each parameter has no
    /// argument label, written `_`, so that calls pass arguments by position, as skank does.
    fn emit_function_declaration(&mut self, declaration: FunctionDeclaration) {
        let tree = self.tree;
        self.output.push_str("func ");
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
            self.output.push_str("_ ");
            self.emit_name(formal.binding);
            self.output.push_str(": ");
            self.emit_type(formal.type_annotation);
        }
        self.output.push(')');
        if !declaration.return_type.is_null() {
            self.output.push_str(" -> ");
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

    /// Emits a statement on lines of its own.
    fn emit_statement(&mut self, node: NodeIndex) {
        self.emit_indent();
        match *self.tree.node(node) {
            Node::VariableDeclaration(declaration) => self.emit_variable_declaration(declaration),
            Node::FunctionDeclaration(declaration) => {
                self.emit_function_declaration(declaration);
                self.output.push('\n');
            }
            Node::ExpressionStatement(statement) => {
                // Swift warns about an unused value, so a value is assigned to `_`, which
                // discards it explicitly.
                if self.semantic.node_type(statement.expression) != Type::Void {
                    self.output.push_str("_ = ");
                }
                self.emit_expression(statement.expression);
                self.output.push('\n');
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

    /// Emits a variable declaration. Swift warns about a local `var` that is never assigned,
    /// so a `let mut` that is never assigned becomes a `let`. It also warns about a local that
    /// is never read, so such a local is read once, by assigning it to `_`, which is the fix
    /// Swift suggests.
    fn emit_variable_declaration(&mut self, declaration: VariableDeclaration) {
        let symbol = self.semantic.node_symbol(declaration.binding);
        let usage = self.semantic.symbol_usage(symbol);
        let is_var = declaration.mutable && usage.assigned;
        self.output.push_str(if is_var { "var " } else { "let " });
        self.emit_name(declaration.binding);
        if !declaration.type_annotation.is_null() {
            self.output.push_str(": ");
            self.emit_type(declaration.type_annotation);
        }
        self.output.push_str(" = ");
        self.emit_expression(declaration.init);
        self.output.push('\n');

        if !usage.read {
            self.emit_indent();
            self.output.push_str("_ = ");
            self.emit_name(declaration.binding);
            self.output.push('\n');
        }
    }

    fn emit_return_statement(&mut self, statement: ReturnStatement) {
        self.output.push_str("return");
        if !statement.argument.is_null() {
            self.output.push(' ');
            self.emit_expression(statement.argument);
        }
        self.output.push('\n');
    }

    fn emit_assignment_expression(&mut self, expression: AssignmentExpression) {
        self.emit_name(expression.target);
        let operator = match expression.operator {
            AssignmentOperator::Assign => " = ",
            AssignmentOperator::AddAssign => " += ",
            AssignmentOperator::SubtractAssign => " -= ",
            AssignmentOperator::MultiplyAssign => " *= ",
            AssignmentOperator::DivideAssign => " /= ",
            // Double has no `%=`, see emit_binary_expression.
            AssignmentOperator::RemainderAssign => {
                self.output
                    .push_str(".formTruncatingRemainder(dividingBy: ");
                self.emit_expression(expression.value);
                self.output.push(')');
                return;
            }
        };
        self.output.push_str(operator);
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

    /// Emits the name at `node`, in backticks when Swift reserves it, or renamed when its
    /// symbol shadows another, see [`super::shadowing_name`].
    fn emit_name(&mut self, node: NodeIndex) {
        if let Some(name) = super::shadowing_name(self.tree, self.semantic, node) {
            self.output.push_str(&name);
            return;
        }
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
            | Node::FunctionDeclaration(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::FunctionBody(_)
            | Node::ReturnStatement(_)
            | Node::ExpressionStatement(_)
            | Node::CallExpression(_)
            | Node::VariableDeclaration(_)
            | Node::AssignmentExpression(_)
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
            BinaryOperator::Equal | BinaryOperator::NotEqual
                if self.semantic.node_type(expression.left) == Type::String =>
            {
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

    /// Emits a string with interpolations. Its segments are copied as written, as a string
    /// literal is. Swift converts a Double to text differently from skank, such as `3.0` for
    /// `3`, so a Float64 is converted by the runtime's `formatNumber`. Bool and String are
    /// converted the same way in every target.
    fn emit_string_interpolation(&mut self, interpolation: StringInterpolation) {
        let tree = self.tree;
        self.output.push('"');
        for (position, &part) in tree.children(interpolation.parts).iter().enumerate() {
            // segments are at the even positions, see StringInterpolation::parts
            if position % 2 == 0 {
                self.output.push_str(tree.text(part));
                continue;
            }
            self.output.push_str("\\(");
            if self.semantic.node_type(part) == Type::Float64 {
                self.uses_runtime = true;
                self.output.push_str("skank.formatNumber(");
                self.emit_expression(part);
                self.output.push(')');
            } else {
                self.emit_expression(part);
            }
            self.output.push(')');
        }
        self.output.push('"');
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
