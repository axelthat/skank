use crate::ast::{Node, NodeIndex, Tree, VariableDeclaration};
use crate::keyword::RESERVED_WORD;

/// Generates a TypeScript module. It always ends with `export {};`, which makes TypeScript
/// treat it as a module whatever the compiler options. A script would share the global scope
/// with names such as `name` and `length`, which would then be rejected as variable names.
pub(super) fn generate(tree: &Tree<'_>) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = TypeScript {
        tree,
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
    output: String,
}

impl TypeScript<'_, '_> {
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

    fn emit_variable_declaration(&mut self, declaration: VariableDeclaration) {
        self.output.push_str(if declaration.mutable {
            "let "
        } else {
            "const "
        });
        self.emit_name(declaration.binding);
        if !declaration.type_annotation.is_null() {
            self.output.push_str(": ");
            self.emit_type(declaration.type_annotation);
        }
        self.output.push_str(" = ");
        self.emit_expression(declaration.init);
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

    fn emit_type(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::Float64Type => self.output.push_str("number"),
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::IntegerLiteral
            | Node::FloatLiteral => unreachable!("not a type: {node:?}"),
        }
    }

    fn emit_expression(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            // Every TypeScript number is a double already, so literals are copied as written.
            Node::IntegerLiteral | Node::FloatLiteral => {
                self.output.push_str(self.tree.text(node));
            }
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::Float64Type => unreachable!("not an expression: {node:?}"),
        }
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
