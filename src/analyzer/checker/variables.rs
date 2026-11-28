use super::Checker;
use crate::ast::VariableDeclaration;

impl Checker<'_, '_> {
    /// Computes the type of the declared symbol. An annotated declaration takes the annotated
    /// type, and its initializer must fit it. Otherwise the type is inferred from the
    /// initializer.
    pub(super) fn check_variable_declaration(&mut self, declaration: VariableDeclaration) {
        let init_type = self.check_produced_value(declaration.init);

        let mut declared_type = init_type;
        if !declaration.type_annotation.is_null() {
            declared_type = self.resolve_type(declaration.type_annotation);
            self.check_assignable(init_type, declared_type, declaration.init);
        }

        // A redeclared binding has no symbol, but its initializer is still checked above.
        let symbol = self.semantic.node_symbol(declaration.binding);
        if !symbol.is_null() {
            self.semantic.set_symbol_type(symbol, declared_type);
        }
    }
}
