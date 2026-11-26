mod expressions;
mod statements;
mod types;
mod variables;

use super::semantic::{Semantic, Type};
use crate::ast::{Diagnostic, Node, NodeIndex, Tree};

/// The second analysis pass. Computes the type of every symbol the binder created and reports
/// values whose type does not fit where they are used.
pub(super) struct Checker<'a, 'source> {
    tree: &'a mut Tree<'source>,
    semantic: &'a mut Semantic,
}

impl<'a, 'source> Checker<'a, 'source> {
    pub(super) fn check(tree: &'a mut Tree<'source>, semantic: &'a mut Semantic) {
        let Node::Program(program) = *tree.node(tree.root) else {
            unreachable!("the root is a program");
        };
        let mut checker = Checker { tree, semantic };

        // Children are read by position because reporting mutates the tree.
        for position in 0..program.body.len {
            let statement = checker.tree.children(program.body)[position as usize];
            checker.check_statement(statement);
        }
    }

    /// Reports when a value of `source_type`, produced by `node`, cannot be used where
    /// `target_type` is required. An error type fits everywhere, because its cause has been
    /// reported already.
    fn check_assignable(&mut self, source_type: Type, target_type: Type, node: NodeIndex) {
        debug_assert_ne!(source_type, Type::Unresolved);
        debug_assert_ne!(target_type, Type::Unresolved);

        if source_type == Type::Error || target_type == Type::Error {
            return;
        }
        if source_type != target_type {
            let message = format!(
                "Type `{}` is not assignable to type `{}`",
                source_type.name(),
                target_type.name()
            );
            self.report(node, message);
        }
    }

    /// Reports an error spanning the node at `node`.
    fn report(&mut self, node: NodeIndex, message: String) {
        let span = self.tree.span(node);
        self.tree.diagnostics.push(Diagnostic {
            message,
            span,
            help: None,
        });
    }
}
