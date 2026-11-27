use super::{Binder, SelfStruct};
use crate::analyzer::semantic::{Field, Member, StructId, Symbol, SymbolId, SymbolKind, Type};
use crate::ast::{ImplDeclaration, Node, NodeIndex, StructDeclaration};

impl Binder<'_, '_> {
    /// Declares the struct at `node` in the top-level scope. Its symbol type is known at once,
    /// so it is set here rather than by the checker.
    pub(super) fn declare_struct(&mut self, node: NodeIndex, declaration: StructDeclaration) {
        let symbol = Symbol {
            declaration: node,
            kind: SymbolKind::Struct,
            mutable: false,
        };
        self.declare(declaration.name, symbol);
        // A redeclared struct has no symbol, and no members, so its uses stay silent.
        let symbol = self.semantic.node_symbol(declaration.name);
        if !symbol.is_null() {
            let id = self.semantic.add_struct(node);
            self.semantic.set_symbol_type(symbol, Type::Struct(id));
        }
    }

    /// Declares every field of the struct and binds its type. `Self` names the struct itself,
    /// as in Rust, although a field of that type is reported by the checker as a cycle.
    pub(super) fn bind_fields(&mut self, declaration: StructDeclaration) {
        let symbol = self.semantic.node_symbol(declaration.name);
        let id = self.struct_id(symbol);
        let self_struct = match symbol.is_null() {
            true => SelfStruct::Unknown,
            false => SelfStruct::Struct(symbol),
        };
        let saved = std::mem::replace(&mut self.self_struct, self_struct);

        // Children are read by position because reporting mutates the tree.
        for position in 0..declaration.fields.len {
            let field = self.tree.children(declaration.fields)[position as usize];
            let Node::FieldDeclaration(field) = *self.tree.node(field) else {
                unreachable!("a struct holds fields");
            };
            self.bind_type(field.type_annotation);
            if let Some(id) = id
                && self.declare_member(id, field.name, "Rename this field")
            {
                self.semantic.struct_info_mut(id).fields.push(Field {
                    name: field.name,
                    type_annotation: field.type_annotation,
                    field_type: Type::Unresolved,
                });
            }
        }

        self.self_struct = saved;
    }

    /// Resolves the struct of the `impl` block at `node` and declares its methods as members of
    /// the struct. A struct can only have one `impl` block.
    pub(super) fn declare_methods(&mut self, node: NodeIndex, declaration: ImplDeclaration) {
        let Some(symbol) = self.resolve(declaration.target) else {
            return;
        };
        let symbol_kind = self.semantic.symbol(symbol).kind;
        let Some(id) = self.struct_id(symbol) else {
            let name = self.tree.text(declaration.target);
            self.report(
                self.tree.span(declaration.target),
                format!("`{name}` is a {}, not a struct", symbol_kind.name()),
                Some("An impl block declares the methods of a struct"),
            );
            return;
        };

        if !self.semantic.struct_info(id).implementation.is_null() {
            let name = self.tree.text(declaration.target);
            self.report(
                self.tree.span(declaration.target),
                format!("`{name}` already has an impl block"),
                Some("Declare every method of a struct in a single impl block"),
            );
            return;
        }
        self.semantic.struct_info_mut(id).implementation = node;

        for position in 0..declaration.methods.len {
            let method = self.tree.children(declaration.methods)[position as usize];
            let Node::FunctionDeclaration(function) = *self.tree.node(method) else {
                unreachable!("an impl block holds functions");
            };
            if self.declare_member(id, function.name, "Rename this method") {
                self.semantic.struct_info_mut(id).methods.push(method);
            }
        }
    }

    /// Binds the body of every method of the `impl` block, where `Self` names its struct.
    pub(super) fn bind_methods(&mut self, declaration: ImplDeclaration) {
        // An unknown or non-struct target has been reported by declare_methods.
        let symbol = self.semantic.node_symbol(declaration.target);
        let self_struct = match self.struct_id(symbol) {
            Some(_) => SelfStruct::Struct(symbol),
            None => SelfStruct::Unknown,
        };
        let saved = std::mem::replace(&mut self.self_struct, self_struct);

        for position in 0..declaration.methods.len {
            let method = self.tree.children(declaration.methods)[position as usize];
            let Node::FunctionDeclaration(function) = *self.tree.node(method) else {
                unreachable!("an impl block holds functions");
            };
            self.bind_function_body(function);
        }

        self.self_struct = saved;
    }

    /// Records that `Self` at `node` names the struct it is in, or reports that it is in none.
    pub(super) fn bind_self_type(&mut self, node: NodeIndex) {
        match self.self_struct {
            SelfStruct::Struct(symbol) => self.semantic.set_node_symbol(node, symbol),
            SelfStruct::Unknown => {}
            SelfStruct::None => self.report(
                self.tree.span(node),
                "`Self` can only be used in an impl block or a struct declaration".to_owned(),
                Some("Name the struct instead"),
            ),
        }
    }

    /// Resolves `self` at `node` to the receiver of the enclosing method, or reports that there
    /// is none. A function nested in a method sees the method's `self`, as it sees its other
    /// parameters.
    pub(super) fn resolve_self(&mut self, node: NodeIndex) -> Option<SymbolId> {
        let symbol = self.scopes.iter().rev().find_map(|scope| scope.get("self"));
        if let Some(&symbol) = symbol {
            self.semantic.set_node_symbol(node, symbol);
            return Some(symbol);
        }
        let (message, help) = match self.self_struct {
            SelfStruct::None => ("`self` can only be used in a method", None),
            SelfStruct::Struct(_) | SelfStruct::Unknown => (
                "A static method has no `self`",
                Some("Take `self` as the first parameter, such as `&self`"),
            ),
        };
        self.report(self.tree.span(node), message.to_owned(), help);
        None
    }

    /// Resolves the struct that the type annotation, or the name of a struct literal, at `node`
    /// names, if it names one. A name that refers to anything but a struct is reported here,
    /// once, and the checker gives it the error type.
    pub(super) fn bind_type(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::TypeReference => {
                let Some(symbol) = self.resolve(node) else {
                    return;
                };
                let kind = self.semantic.symbol(symbol).kind;
                if kind != SymbolKind::Struct {
                    let name = self.tree.text(node);
                    self.report(
                        self.tree.span(node),
                        format!("`{name}` is a {}, not a struct", kind.name()),
                        None,
                    );
                }
            }
            Node::SelfType => self.bind_self_type(node),
            _ => {}
        }
    }

    /// Declares the self parameter at `receiver` in the current scope, under the name `self`,
    /// which no other name can take because it is a keyword.
    pub(super) fn declare_self(&mut self, receiver: NodeIndex) {
        let Node::SelfParameter(parameter) = *self.tree.node(receiver) else {
            unreachable!("not a self parameter: {receiver:?}");
        };
        let symbol = Symbol {
            declaration: receiver,
            kind: SymbolKind::SelfParameter,
            mutable: parameter.mutable,
        };
        let id = self.semantic.add_symbol(symbol, receiver);
        self.scopes
            .last_mut()
            .expect("the top-level scope is never left")
            .insert("self", id);
    }

    /// The struct the symbol declares, or `None` when it is null or declares no struct.
    fn struct_id(&self, symbol: SymbolId) -> Option<StructId> {
        if symbol.is_null() {
            return None;
        }
        match self.semantic.symbol_type(symbol) {
            Type::Struct(id) if self.semantic.symbol(symbol).kind == SymbolKind::Struct => Some(id),
            _ => None,
        }
    }

    /// Whether the member called as `name`, an `IdentifierName`, can be added to the struct,
    /// which it cannot when the struct already has a member of that name. That is reported,
    /// with `help` saying what to rename.
    fn declare_member(&mut self, id: StructId, name: NodeIndex, help: &'static str) -> bool {
        let text = self.tree.text(name);
        if self.semantic.struct_info(id).member(self.tree, text) == Member::None {
            return true;
        }
        let declaration = self.semantic.struct_info(id).declaration;
        let Node::StructDeclaration(declaration) = *self.tree.node(declaration) else {
            unreachable!("a struct is declared by a struct declaration");
        };
        let struct_name = self.tree.text(declaration.name);
        self.report(
            self.tree.span(name),
            format!("`{text}` is already declared in `{struct_name}`"),
            Some(help),
        );
        false
    }
}
