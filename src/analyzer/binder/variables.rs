use super::Binder;
use crate::analyzer::semantic::Symbol;
use crate::ast::{NodeIndex, VariableDeclaration};

impl Binder<'_, '_> {
    pub(super) fn bind_variable_declaration(
        &mut self,
        node: NodeIndex,
        declaration: VariableDeclaration,
    ) {
        let symbol = Symbol {
            declaration: node,
            mutable: declaration.mutable,
        };
        self.declare(declaration.binding, symbol);
    }
}
