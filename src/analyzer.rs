mod binder;
mod checker;
mod semantic;

pub use semantic::{Semantic, Symbol, SymbolId, SymbolKind, SymbolUsage, Type};

use crate::ast::Tree;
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
