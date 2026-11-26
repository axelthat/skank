mod assignments;
mod expressions;
mod statements;
mod variables;

use std::collections::HashMap;

use super::semantic::{Semantic, Symbol, SymbolId};
use crate::ast::{Diagnostic, Node, NodeIndex, Tree};

/// The first analysis pass. Creates a symbol for every declaration, resolves every name an
/// expression reads to its symbol, and reports names that are declared twice or never. It
/// knows nothing about types.
pub(super) struct Binder<'a, 'source> {
    tree: &'a mut Tree<'source>,
    semantic: Semantic,
    /// The names declared so far, each mapped to its symbol.
    names: HashMap<&'source str, SymbolId>,
}

impl<'a, 'source> Binder<'a, 'source> {
    pub(super) fn bind(tree: &'a mut Tree<'source>) -> Semantic {
        let Node::Program(program) = *tree.node(tree.root) else {
            unreachable!("the root is a program");
        };
        let mut binder = Binder {
            semantic: Semantic::new(tree.node_count()),
            tree,
            names: HashMap::new(),
        };

        // Children are read by position because reporting mutates the tree.
        for position in 0..program.body.len {
            let statement = binder.tree.children(program.body)[position as usize];
            binder.bind_statement(statement);
        }

        binder.semantic
    }

    /// Creates a symbol for the name at `binding`, or reports a redeclaration when the name
    /// already has one. A redeclared binding is left without a symbol.
    fn declare(&mut self, binding: NodeIndex, symbol: Symbol) {
        let name = self.tree.text(binding);

        if self.names.contains_key(name) {
            self.tree.diagnostics.push(Diagnostic {
                message: format!("`{name}` is already declared in this scope"),
                span: self.tree.span(binding),
                help: Some("Rename this variable"),
            });
            return;
        }

        let id = self.semantic.add_symbol(symbol, binding);
        self.names.insert(name, id);
    }
}
