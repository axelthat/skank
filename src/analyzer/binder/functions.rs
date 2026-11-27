use super::Binder;
use crate::analyzer::semantic::{Symbol, SymbolKind};
use crate::ast::{FunctionDeclaration, Node, NodeIndex};

impl Binder<'_, '_> {
    /// Declares the name of the function at `node` in the current scope.
    pub(super) fn declare_function(&mut self, node: NodeIndex) {
        let Node::FunctionDeclaration(declaration) = *self.tree.node(node) else {
            unreachable!("not a function declaration: {node:?}");
        };
        let symbol = Symbol {
            declaration: node,
            kind: SymbolKind::Function,
            mutable: false,
        };
        self.declare(declaration.name, symbol);
    }

    /// Binds a function declared in a function body. Its name is declared before its body is
    /// bound, so it can call itself, but only from here on, as in Kotlin: an earlier statement
    /// cannot call it, and since the body is bound here, it only sees the names declared before
    /// it, so it cannot capture a variable declared after it.
    pub(super) fn bind_nested_function(
        &mut self,
        node: NodeIndex,
        declaration: FunctionDeclaration,
    ) {
        self.declare_function(node);
        self.bind_function_body(declaration);
    }

    /// Binds the types, the parameters and the statements of a function, the parameters and
    /// statements in a new scope. A method's `self` is a parameter too.
    pub(super) fn bind_function_body(&mut self, declaration: FunctionDeclaration) {
        let Node::FormalParameters(params) = *self.tree.node(declaration.params) else {
            unreachable!("a function has a parameter list");
        };
        // Children are read by position because reporting mutates the tree.
        for position in 0..params.items.len {
            let parameter = self.tree.children(params.items)[position as usize];
            let Node::FormalParameter(formal) = *self.tree.node(parameter) else {
                unreachable!("a parameter list holds parameters");
            };
            self.bind_type(formal.type_annotation);
        }
        if !declaration.return_type.is_null() {
            self.bind_type(declaration.return_type);
        }

        self.scopes.push(Default::default());
        if !params.receiver.is_null() {
            self.declare_self(params.receiver);
        }
        for position in 0..params.items.len {
            let parameter = self.tree.children(params.items)[position as usize];
            let Node::FormalParameter(formal) = *self.tree.node(parameter) else {
                unreachable!("a parameter list holds parameters");
            };
            let symbol = Symbol {
                declaration: parameter,
                kind: SymbolKind::Parameter,
                mutable: false,
            };
            self.declare(formal.binding, symbol);
        }

        let Node::FunctionBody(body) = *self.tree.node(declaration.body) else {
            unreachable!("a function has a body");
        };
        // The statements after a `return` are still bound, so their errors are reported, but
        // they cannot run. The body starts as reachable as the function's declaration is.
        let reachable = self.reachable;
        for position in 0..body.body.len {
            let statement = self.tree.children(body.body)[position as usize];
            self.bind_statement(statement);
            if matches!(self.tree.node(statement), Node::ReturnStatement(_)) {
                self.reachable = false;
            }
        }
        self.reachable = reachable;

        self.scopes.pop();
    }
}
