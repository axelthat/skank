mod assignments;
mod expressions;
mod functions;
mod statements;
mod variables;

use std::collections::HashMap;

use super::semantic::{Semantic, Symbol, SymbolId, SymbolKind};
use crate::ast::{Diagnostic, IndexRange, Node, NodeIndex, Tree};
use crate::token::Span;

/// The first analysis pass. Creates a symbol for every declaration, resolves every name an
/// expression reads to its symbol, and reports names that are declared twice or never. It
/// knows nothing about types.
pub(super) struct Binder<'a, 'source> {
    tree: &'a mut Tree<'source>,
    semantic: Semantic,
    /// The scopes enclosing the current node, innermost last, each mapping the names declared
    /// in it so far to their symbols. The first is the top level, which holds the functions,
    /// and each function body adds one, which holds its parameters and locals.
    scopes: Vec<HashMap<&'source str, SymbolId>>,
    /// Whether the current node can run, which it cannot after a `return` in the same body,
    /// or anywhere in a function declared there. Reads and assignments are only recorded in
    /// code that can run, because codegen drops the rest, see [`Semantic::symbol_usage`].
    reachable: bool,
}

impl<'a, 'source> Binder<'a, 'source> {
    pub(super) fn bind(tree: &'a mut Tree<'source>) -> Semantic {
        let Node::Program(program) = *tree.node(tree.root) else {
            unreachable!("the root is a program");
        };
        let mut binder = Binder {
            semantic: Semantic::new(tree.node_count()),
            tree,
            scopes: vec![HashMap::new()],
            reachable: true,
        };

        // Every top-level function is declared before any body is bound, so a function can
        // call any other, whatever their order. Children are read by position because
        // reporting mutates the tree.
        for position in 0..program.body.len {
            let node = binder.tree.children(program.body)[position as usize];
            binder.declare_function(node);
        }
        binder.check_main(program.body);
        for position in 0..program.body.len {
            let node = binder.tree.children(program.body)[position as usize];
            let Node::FunctionDeclaration(declaration) = *binder.tree.node(node) else {
                unreachable!("the program holds only functions");
            };
            binder.bind_function_body(declaration);
        }

        binder.semantic
    }

    /// Creates a symbol for the name at `binding` in the innermost scope, or reports a
    /// redeclaration when any enclosing scope already has the name.
    ///
    /// No name can shadow another, because the targets disagree on what a name means before
    /// the declaration that shadows it: TypeScript rejects a reference before a `let` anywhere
    /// in its block, and Swift and TypeScript hoist a nested function to the top of its body,
    /// so an earlier call would call it instead of the outer function.
    ///
    /// A binding that redeclares a name of the same scope is left without a symbol. One that
    /// redeclares a name of an enclosing scope still gets one, so the uses after it resolve to
    /// it as the author meant, instead of reporting errors against the outer symbol.
    fn declare(&mut self, binding: NodeIndex, symbol: Symbol) {
        let name = self.tree.text(binding);
        let (scope, outer_scopes) = self
            .scopes
            .split_last()
            .expect("the top-level scope is never left");

        let in_this_scope = scope.contains_key(name);
        let in_enclosing_scope =
            !in_this_scope && outer_scopes.iter().any(|scope| scope.contains_key(name));

        if in_this_scope || in_enclosing_scope {
            let place = if in_this_scope {
                "this scope"
            } else {
                "an enclosing scope"
            };
            let help = match symbol.kind {
                SymbolKind::Variable => "Rename this variable",
                SymbolKind::Parameter => "Rename this parameter",
                SymbolKind::Function => "Rename this function",
            };
            self.report(
                self.tree.span(binding),
                format!("`{name}` is already declared in {place}"),
                Some(help),
            );
            if in_this_scope {
                return;
            }
        }

        let id = self.semantic.add_symbol(symbol, binding);
        self.scopes
            .last_mut()
            .expect("the top-level scope is never left")
            .insert(name, id);
    }

    /// Reports when the program has no `main` function, which is its entrypoint, or when
    /// `main` takes parameters or returns a value, which no target's entrypoint can.
    ///
    /// A missing `main` is not reported after a syntax error, which may be what dropped it.
    fn check_main(&mut self, functions: IndexRange) {
        let Some(&symbol) = self.scopes[0].get("main") else {
            if !self.tree.diagnostics.is_empty() {
                return;
            }
            // right after the last function, where a new one would go
            let end = match self.tree.children(functions).last() {
                Some(&last) => self.tree.span(last).end,
                None => 0,
            };
            self.report(
                Span { start: end, end },
                "`main` function is not defined".to_owned(),
                Some("Add the entrypoint, such as `fn main() {}`"),
            );
            return;
        };

        let declaration = self.semantic.symbol(symbol).declaration;
        let Node::FunctionDeclaration(declaration) = *self.tree.node(declaration) else {
            unreachable!("a top-level symbol declares a function");
        };
        let Node::FormalParameters(params) = *self.tree.node(declaration.params) else {
            unreachable!("a function has a parameter list");
        };
        if params.items.len > 0 {
            self.report(
                self.tree.span(declaration.params),
                "`main` cannot have parameters".to_owned(),
                Some("Remove the parameters"),
            );
        }
        if !declaration.return_type.is_null() {
            self.report(
                self.tree.span(declaration.return_type),
                "`main` cannot return a value".to_owned(),
                Some("Remove the return type"),
            );
        }
    }

    /// Records that `symbol` is read, when the current node can run.
    fn mark_read(&mut self, symbol: SymbolId) {
        if self.reachable {
            self.semantic.mark_read(symbol);
        }
    }

    /// Records that `symbol` is assigned, when the current node can run.
    fn mark_assigned(&mut self, symbol: SymbolId) {
        if self.reachable {
            self.semantic.mark_assigned(symbol);
        }
    }

    fn report(&mut self, span: Span, message: String, help: Option<&'static str>) {
        self.tree.diagnostics.push(Diagnostic {
            message,
            span,
            help,
        });
    }
}
