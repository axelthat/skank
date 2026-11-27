use super::Checker;
use crate::analyzer::assignment_root;
use crate::analyzer::semantic::{Member, StructId, SymbolId, SymbolKind, Type};
use crate::ast::{
    CallExpression, ImplDeclaration, MemberExpression, Node, NodeIndex, StructDeclaration,
    StructExpression,
};

impl Checker<'_, '_> {
    /// Computes the type of every field of the struct. A field that redeclares a member has
    /// no place among the struct's fields, but its type is still resolved.
    pub(super) fn check_fields(&mut self, declaration: StructDeclaration) {
        let Some(id) = self.declared_struct(declaration.name) else {
            return;
        };
        for position in 0..self.semantic.struct_info(id).fields.len() {
            let field = self.semantic.struct_info(id).fields[position];
            let field_type = self.resolve_type(field.type_annotation);
            self.semantic.struct_info_mut(id).fields[position].field_type = field_type;
        }
    }

    /// Reports every field that makes its struct contain itself, directly or through the
    /// fields of other structs. A value of such a struct could never be created, because skank
    /// has no optional type to end the chain.
    pub(super) fn check_struct_cycles(&mut self) {
        for id in self.semantic.struct_ids() {
            for position in 0..self.semantic.struct_info(id).fields.len() {
                let field = self.semantic.struct_info(id).fields[position];
                let Type::Struct(field_struct) = field.field_type else {
                    continue;
                };
                if !self.contains(field_struct, id) {
                    continue;
                }
                let field_name = self.tree.text(field.name);
                let struct_name = self.type_name(Type::Struct(id));
                self.report(
                    self.tree.span(field.type_annotation),
                    format!("Field `{field_name}` makes `{struct_name}` contain itself"),
                    Some(
                        "A struct cannot contain itself, directly or through other structs, \
                         because its values would never end",
                    ),
                );
            }
        }
    }

    /// Whether a value of struct `outer` contains a value of struct `inner`: whether `outer`
    /// is `inner`, or one of its fields contains it.
    fn contains(&self, outer: StructId, inner: StructId) -> bool {
        let mut visited = vec![false; self.semantic.struct_count() as usize];
        let mut pending = vec![outer];
        while let Some(id) = pending.pop() {
            if id == inner {
                return true;
            }
            if std::mem::replace(&mut visited[id.as_u32() as usize], true) {
                continue;
            }
            for field in &self.semantic.struct_info(id).fields {
                if let Type::Struct(field_struct) = field.field_type {
                    pending.push(field_struct);
                }
            }
        }
        false
    }

    /// Checks every method of the `impl` block, in which `self` has the type of its struct.
    pub(super) fn check_methods(&mut self, declaration: ImplDeclaration) {
        let self_type = self.resolve_type(declaration.target);
        let saved = std::mem::replace(&mut self.self_type, self_type);
        for position in 0..declaration.methods.len {
            let method = self.tree.children(declaration.methods)[position as usize];
            let Node::FunctionDeclaration(function) = *self.tree.node(method) else {
                unreachable!("an impl block holds functions");
            };
            self.check_function_body(function);
        }
        self.self_type = saved;
    }

    /// The struct the `BindingIdentifier` of a struct declaration declares, or `None` when it
    /// redeclares a name and so declares nothing.
    fn declared_struct(&self, name: NodeIndex) -> Option<StructId> {
        let symbol = self.semantic.node_symbol(name);
        if symbol.is_null() {
            return None;
        }
        match self.semantic.symbol_type(symbol) {
            Type::Struct(id) => Some(id),
            _ => None,
        }
    }

    /// The type of a struct literal. It must set every field of its struct exactly once, in
    /// declaration order, because the targets that construct a struct by position evaluate
    /// the values in that order.
    pub(super) fn check_struct_expression(&mut self, expression: StructExpression) -> Type {
        let struct_type = self.resolve_type(expression.name);
        let Type::Struct(id) = struct_type else {
            // The binder has reported a name that is no struct, so only the values are checked.
            for position in 0..expression.fields.len {
                let field = self.tree.children(expression.fields)[position as usize];
                let Node::FieldInitializer(field) = *self.tree.node(field) else {
                    unreachable!("a struct literal holds field initializers");
                };
                self.check_value(field.value);
            }
            return Type::Error;
        };
        let struct_name = self.type_name(struct_type);

        let field_count = self.semantic.struct_info(id).fields.len();
        let mut is_set = vec![false; field_count];
        // The position of the last field set in declaration order, which every later field
        // must follow.
        let mut last: Option<usize> = None;
        // Children are read by position because reporting mutates the tree.
        for position in 0..expression.fields.len {
            let initializer = self.tree.children(expression.fields)[position as usize];
            let Node::FieldInitializer(initializer) = *self.tree.node(initializer) else {
                unreachable!("a struct literal holds field initializers");
            };
            let value_type = self.check_value(initializer.value);

            let name = self.tree.text(initializer.name);
            let name_span = self.tree.span(initializer.name);
            let index = match self.semantic.struct_info(id).member(self.tree, name) {
                Member::Field(index) => index as usize,
                Member::Method(_) => {
                    self.report(
                        name_span,
                        format!("`{name}` is a method of `{struct_name}`, not a field"),
                        None,
                    );
                    continue;
                }
                Member::None => {
                    self.report(
                        name_span,
                        format!("`{struct_name}` has no field `{name}`"),
                        None,
                    );
                    continue;
                }
            };

            if is_set[index] {
                self.report(
                    name_span,
                    format!("Field `{name}` is already set"),
                    Some("Remove one of the values"),
                );
                continue;
            }
            is_set[index] = true;
            match last {
                Some(last) if index < last => {
                    let field = self.semantic.struct_info(id).fields[last];
                    let last_name = self.tree.text(field.name);
                    self.report(
                        name_span,
                        format!("Field `{name}` must come before field `{last_name}`"),
                        Some("Set the fields in the order the struct declares them"),
                    );
                }
                _ => last = Some(index),
            }

            let field_type = self.semantic.struct_info(id).fields[index].field_type;
            self.check_assignable(value_type, field_type, initializer.value);
        }

        let missing: Vec<String> = (0..field_count)
            .filter(|&index| !is_set[index])
            .map(|index| {
                let field = self.semantic.struct_info(id).fields[index];
                format!("`{}`", self.tree.text(field.name))
            })
            .collect();
        if !missing.is_empty() {
            let noun = if missing.len() == 1 {
                "field"
            } else {
                "fields"
            };
            self.report(
                self.tree.span(expression.name),
                format!("Missing {noun} {} in `{struct_name}`", join(&missing)),
                Some("Set every field of the struct"),
            );
        }
        struct_type
    }

    /// The type of the field that a member access used as a value reads. A method cannot be
    /// read as a value, because skank has no function types, so it can only be called, which
    /// [`Checker::check_method_call`] handles without reading it here.
    pub(super) fn check_member_value(
        &mut self,
        node: NodeIndex,
        expression: MemberExpression,
    ) -> Type {
        let name = self.tree.text(expression.property);
        let property_span = self.tree.span(expression.property);

        if let Some(struct_type) = self.type_object(expression.object) {
            if let Type::Struct(id) = struct_type
                && let Member::Method(_) = self.semantic.struct_info(id).member(self.tree, name)
            {
                self.report(
                    self.tree.span(node),
                    format!("`{name}` is a method and cannot be used as a value"),
                    Some("Call the method with `()`"),
                );
            } else if struct_type != Type::Error {
                let struct_name = self.type_name(struct_type);
                self.report(
                    self.tree.span(expression.object),
                    format!("`{struct_name}` is a struct and cannot be used as a value"),
                    Some("Read fields from a value of the struct"),
                );
            }
            return Type::Error;
        }

        let object_type = self.check_value(expression.object);
        let Type::Struct(id) = object_type else {
            if object_type != Type::Error {
                let type_name = self.type_name(object_type);
                self.report(
                    property_span,
                    format!("`{type_name}` has no field `{name}`"),
                    None,
                );
            }
            return Type::Error;
        };
        match self.semantic.struct_info(id).member(self.tree, name) {
            Member::Field(index) => {
                self.semantic.set_node_member(node, Member::Field(index));
                self.semantic.struct_info(id).fields[index as usize].field_type
            }
            Member::Method(_) => {
                self.report(
                    self.tree.span(node),
                    format!("`{name}` is a method and cannot be used as a value"),
                    Some("Call the method with `()`"),
                );
                Type::Error
            }
            Member::None => {
                let struct_name = self.type_name(object_type);
                self.report(
                    property_span,
                    format!("`{struct_name}` has no field `{name}`"),
                    None,
                );
                Type::Error
            }
        }
    }

    /// The type a method call produces, which is the type its method returns. A static method
    /// is called on its struct, as in `User.new()`, and any other on a value of the struct, as
    /// in `user.name()`. A `&mut self` method changes its object, which must be mutable.
    pub(super) fn check_method_call(
        &mut self,
        node: NodeIndex,
        call: CallExpression,
        callee: MemberExpression,
    ) -> Type {
        let name = self.tree.text(callee.property);
        let property_span = self.tree.span(callee.property);

        let type_object = self.type_object(callee.object);
        let is_static_call = type_object.is_some();
        let object_type = match type_object {
            Some(struct_type) => struct_type,
            None => self.check_value(callee.object),
        };
        let Type::Struct(id) = object_type else {
            if object_type != Type::Error {
                let type_name = self.type_name(object_type);
                self.report(
                    property_span,
                    format!("`{type_name}` has no method `{name}`"),
                    None,
                );
            }
            self.check_arguments(call, &[]);
            return Type::Error;
        };

        let method = match self.semantic.struct_info(id).member(self.tree, name) {
            Member::Method(method) => method,
            Member::Field(_) if !is_static_call => {
                self.report(
                    property_span,
                    format!("`{name}` is a field, not a method"),
                    None,
                );
                self.check_arguments(call, &[]);
                return Type::Error;
            }
            Member::Field(_) | Member::None => {
                let struct_name = self.type_name(object_type);
                self.report(
                    property_span,
                    format!("`{struct_name}` has no method `{name}`"),
                    None,
                );
                self.check_arguments(call, &[]);
                return Type::Error;
            }
        };
        self.semantic
            .set_node_member(call.callee, Member::Method(method));

        let Node::FunctionDeclaration(declaration) = *self.tree.node(method) else {
            unreachable!("a method is declared by a function");
        };
        let Node::FormalParameters(params) = *self.tree.node(declaration.params) else {
            unreachable!("a function has a parameter list");
        };
        let struct_name = self.type_name(object_type);
        if is_static_call && !params.receiver.is_null() {
            self.report(
                self.tree.span(call.callee),
                format!(
                    "`{name}` takes `self`, so it must be called on a value of `{struct_name}`"
                ),
                None,
            );
        } else if !is_static_call && params.receiver.is_null() {
            self.report(
                self.tree.span(call.callee),
                format!("`{name}` is a static method, so it must be called on `{struct_name}`"),
                None,
            );
        } else if !params.receiver.is_null()
            && let Node::SelfParameter(receiver) = *self.tree.node(params.receiver)
            && receiver.reference
            && receiver.mutable
        {
            let action = format!("call `{name}`, which takes `&mut self`");
            if let Some(root) = self.check_mutable_place(callee.object, call.callee, &action) {
                self.mark_assigned(root);
            }
        }

        self.check_call_signature(node, call, declaration);
        self.return_type(declaration)
    }

    /// The struct type that the object of a member access names when it is a struct rather
    /// than a value, as `User` and `Self` are in `User.new()` and `Self.new()`, or `None` when
    /// it is a value. A struct is written as a name, so a parenthesized one is a value.
    fn type_object(&self, object: NodeIndex) -> Option<Type> {
        match *self.tree.node(object) {
            Node::SelfType => Some(self.resolve_type(object)),
            Node::IdentifierReference => {
                let symbol = self.semantic.node_symbol(object);
                if symbol.is_null() || self.semantic.symbol(symbol).kind != SymbolKind::Struct {
                    return None;
                }
                Some(self.semantic.symbol_type(symbol))
            }
            _ => None,
        }
    }

    /// Reports when the place whose fields are read from `object` cannot be changed, which is
    /// what `action` does, such as "assign to `a.b`", and the error is placed at `span_node`.
    /// The place can be changed when its root is a mutable variable, or a mutable `self`.
    /// Returns the root's symbol when it can be changed.
    pub(super) fn check_mutable_place(
        &mut self,
        object: NodeIndex,
        span_node: NodeIndex,
        action: &str,
    ) -> Option<SymbolId> {
        let root = assignment_root(self.tree, object);
        let span = self.tree.span(span_node);
        let root_text = self.tree.text(root);
        match *self.tree.node(root) {
            Node::IdentifierReference | Node::SelfExpression => {
                // An unresolved root has been reported by the binder.
                let symbol = self.semantic.node_symbol(root);
                if symbol.is_null() {
                    return None;
                }
                let declared = self.semantic.symbol(symbol);
                let (reason, help) = match declared.kind {
                    _ if declared.mutable => return Some(symbol),
                    SymbolKind::Variable => (
                        "is not mutable",
                        Some("Declare the variable with `let mut`"),
                    ),
                    SymbolKind::Parameter => (
                        "is a parameter",
                        Some("Copy the parameter into a `let mut` variable first"),
                    ),
                    SymbolKind::SelfParameter => (
                        "is not mutable",
                        Some("Take `&mut self` as the first parameter"),
                    ),
                    // A function or a struct cannot be used as a value, which reading the
                    // field has reported already.
                    SymbolKind::Function | SymbolKind::Struct => return None,
                };
                self.report(
                    span,
                    format!("Cannot {action}, because `{root_text}` {reason}"),
                    help,
                );
                None
            }
            // `Self` cannot be used as a value, which reading the field has reported already.
            Node::SelfType => None,
            _ => {
                self.report(
                    span,
                    format!("Cannot {action}, because `{root_text}` is a temporary value"),
                    Some("Store the value in a `let mut` variable first"),
                );
                None
            }
        }
    }
}

/// Joins `items` as a list in prose, such as "`a`, `b` and `c`".
fn join(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}
