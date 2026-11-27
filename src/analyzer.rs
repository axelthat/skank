mod binder;
mod checker;
mod semantic;

pub use semantic::{
    Field, Member, Semantic, Struct, StructId, Symbol, SymbolId, SymbolKind, SymbolUsage, Type,
};

use crate::ast::{Node, NodeIndex, Tree};
use binder::Binder;
use checker::Checker;

/// Analyzes a parsed tree in two passes, as TypeScript does. The binder creates a symbol for
/// every declaration, then the checker computes the type of every symbol. Errors from both
/// passes are reported in [`Tree::diagnostics`].
pub fn analyze(tree: &mut Tree<'_>) -> Semantic {
    let mut semantic = Binder::bind(tree);
    Checker::check(tree, &mut semantic);
    semantic
}

/// The root of the assignment target at `target`: the target itself when it is a name, or the
/// object its fields are read from, such as `a` in `a.b.c` or in `(a).b`.
pub(crate) fn assignment_root(tree: &Tree<'_>, mut target: NodeIndex) -> NodeIndex {
    loop {
        match *tree.node(target) {
            Node::MemberExpression(expression) => target = expression.object,
            Node::ParenthesizedExpression(expression) => target = expression.expression,
            _ => return target,
        }
    }
}
