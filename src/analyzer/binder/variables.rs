use super::Binder;
use crate::analyzer::semantic::{Symbol, SymbolKind};
use crate::ast::{NodeIndex, VariableDeclaration};

impl Binder<'_, '_> {
    pub(super) fn bind_variable_declaration(
        &mut self,
        node: NodeIndex,
        declaration: VariableDeclaration,
    ) {
        // The initializer is bound before the name is declared, so it can only read names
        // declared earlier. This rejects both `let a = a;` and reading a name before its
        // declaration, which Swift and Kotlin reject too and TypeScript throws on at runtime.
        self.bind_expression(declaration.init);
        if !declaration.type_annotation.is_null() {
            self.bind_type(declaration.type_annotation);
        }

        let symbol = Symbol {
            declaration: node,
            kind: SymbolKind::Variable,
            mutable: declaration.mutable,
        };
        self.declare(declaration.binding, symbol);
    }
}
