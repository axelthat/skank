use crate::ast::{Node, NodeIndex, Tree, VariableDeclaration};

/// Generates top-level Swift code, meant to be compiled as `main.swift`.
pub(super) fn generate(tree: &Tree<'_>) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = Swift {
        tree,
        output: String::with_capacity(tree.source().len()),
    };
    for &statement in tree.children(program.body) {
        generator.emit_statement(statement);
    }
    generator.output
}

struct Swift<'a, 'source> {
    tree: &'a Tree<'source>,
    output: String,
}

impl Swift<'_, '_> {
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
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::IntegerLiteral
            | Node::FloatLiteral => unreachable!("not a type: {node:?}"),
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
            Node::Program(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::Float64Type => unreachable!("not an expression: {node:?}"),
        }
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
