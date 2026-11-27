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

/// Whether the statement at `statement` returns on every path through it, so the statements
/// after it cannot run: a `return`, a block with such a statement, an `if` with an `else`
/// whose every branch returns, or a `do`-`while` whose body returns, since the body runs at
/// least once. A `while` never does, since its body may not run at all.
///
/// Only the structure counts, not the values of the conditions, as in Kotlin, which rejects a
/// function whose only `return` is in `if (true) { ... }`. A `while true { ... }` is no
/// exception, so a function with a return type still needs a `return` after one.
pub(crate) fn always_returns(tree: &Tree<'_>, statement: NodeIndex) -> bool {
    match *tree.node(statement) {
        Node::ReturnStatement(_) => true,
        Node::BlockStatement(block) => tree
            .children(block.body)
            .iter()
            .any(|&statement| always_returns(tree, statement)),
        Node::IfStatement(statement) => {
            !statement.alternate.is_null()
                && always_returns(tree, statement.consequent)
                && always_returns(tree, statement.alternate)
        }
        Node::DoWhileStatement(statement) => always_returns(tree, statement.body),
        _ => false,
    }
}
