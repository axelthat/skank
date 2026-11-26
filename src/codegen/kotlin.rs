use crate::ast::{Node, NodeIndex, Tree, VariableDeclaration};

/// Generates a Kotlin program of top-level declarations. It always ends with an empty `main`,
/// because the JVM cannot run a file without one. Running it loads the file's class, which
/// initializes the declarations.
pub(super) fn generate(tree: &Tree<'_>) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = Kotlin {
        tree,
        output: String::with_capacity(tree.source().len()),
    };
    for &statement in tree.children(program.body) {
        generator.emit_statement(statement);
    }
    if !generator.output.is_empty() {
        generator.output.push('\n');
    }
    generator.output.push_str("fun main() {}\n");
    generator.output
}

struct Kotlin<'a, 'source> {
    tree: &'a Tree<'source>,
    output: String,
}

impl Kotlin<'_, '_> {
    fn emit_statement(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::VariableDeclaration(declaration) => self.emit_variable_declaration(declaration),
            Node::Program(_)
            | Node::BindingIdentifier
            | Node::Float64Type
            | Node::IntegerLiteral
            | Node::FloatLiteral => unreachable!("not a statement: {node:?}"),
        }
    }

    // Every declaration is a top-level property. On the JVM each property gets a getter named
    // after it, so `name` and `Name` would both get `getName()` and clash. `@JvmField` stores the
    // property as a plain field with no getter.
    fn emit_variable_declaration(&mut self, declaration: VariableDeclaration) {
        self.output.push_str("@JvmField ");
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
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::IntegerLiteral
            | Node::FloatLiteral => unreachable!("not a type: {node:?}"),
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
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::Float64Type => unreachable!("not an expression: {node:?}"),
        }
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
