use super::{BlockValue, Checker, FunctionContext, Usage};
use crate::analyzer::semantic::{SymbolKind, Type};
use crate::ast::{CallExpression, FunctionDeclaration, Node, NodeIndex, ReturnStatement};

impl Checker<'_, '_> {
    /// The type the function returns, [`Type::Void`] when it has no return type.
    pub(super) fn return_type(&self, declaration: FunctionDeclaration) -> Type {
        match declaration.return_type.is_null() {
            true => Type::Void,
            false => self.resolve_type(declaration.return_type),
        }
    }

    /// Records the type the function returns as the type of its symbol, so calls can be
    /// checked before its body is. A redeclared function has no symbol, and neither has a
    /// method, whose calls read the type from its declaration.
    pub(super) fn check_function_signature(&mut self, declaration: FunctionDeclaration) {
        let symbol = self.semantic.node_symbol(declaration.name);
        if !symbol.is_null() {
            let return_type = self.return_type(declaration);
            self.semantic.set_symbol_type(symbol, return_type);
        }
    }

    /// Computes the type of every parameter and checks the body of the function. A function
    /// with a return type must return a value on every path, with a `return` or as the tail of
    /// its body, whose value it returns, see [`Checker::check_block`]. The body of a function
    /// without one must not end with a value.
    ///
    /// A method's `self` has the type of the struct of its `impl` block.
    pub(super) fn check_function_body(&mut self, declaration: FunctionDeclaration) {
        let Node::FormalParameters(params) = *self.tree.node(declaration.params) else {
            unreachable!("a function has a parameter list");
        };
        if !params.receiver.is_null() {
            let symbol = self.semantic.node_symbol(params.receiver);
            self.semantic.set_symbol_type(symbol, self.self_type);
        }
        for position in 0..params.items.len {
            let parameter = self.tree.children(params.items)[position as usize];
            let Node::FormalParameter(formal) = *self.tree.node(parameter) else {
                unreachable!("a parameter list holds parameters");
            };
            // A redeclared parameter has no symbol.
            let symbol = self.semantic.node_symbol(formal.binding);
            if !symbol.is_null() {
                let parameter_type = self.resolve_type(formal.type_annotation);
                self.semantic.set_symbol_type(symbol, parameter_type);
            }
        }

        let return_type = self.return_type(declaration);
        self.functions.push(FunctionContext {
            name: declaration.name,
            return_type,
        });
        let usage = match return_type {
            Type::Void => Usage::Discarded,
            _ => Usage::Value,
        };
        let value = self.check_block(declaration.body, usage);
        self.functions.pop();

        let Node::BlockStatement(body) = *self.tree.node(declaration.body) else {
            unreachable!("a function has a body");
        };
        let name = self.tree.text(declaration.name);
        match (usage, value) {
            (Usage::Discarded, BlockValue::Value(tail_type)) if tail_type != Type::Error => {
                self.report(
                    self.tree.span(body.tail),
                    format!("Function `{name}` does not return a value"),
                    Some(
                        "Add `;` after the expression, or add a return type, such as \
                         `-> Float64`",
                    ),
                );
            }
            (Usage::Value, BlockValue::Value(tail_type)) => {
                self.check_assignable(tail_type, return_type, body.tail);
            }
            (Usage::Value, BlockValue::NoValue) => {
                self.report(
                    self.tree.span(declaration.return_type),
                    format!(
                        "Function `{name}` must return a value of type `{}`",
                        self.type_name(return_type)
                    ),
                    Some("Add a `return` statement, or end the body with a value"),
                );
            }
            _ => {}
        }
    }

    /// Checks a function declared in a function body, where it is checked in order, after
    /// every statement before it.
    pub(super) fn check_nested_function(&mut self, declaration: FunctionDeclaration) {
        self.check_function_signature(declaration);
        self.check_function_body(declaration);
    }

    /// Checks that a `return` gives a value exactly when the function it is in has a return
    /// type, and that the value fits that type.
    pub(super) fn check_return_statement(&mut self, node: NodeIndex, statement: ReturnStatement) {
        // The parser only accepts `return` inside a function.
        let function = *self
            .functions
            .last()
            .expect("a return is inside a function");
        let name = self.tree.text(function.name);

        if statement.argument.is_null() {
            if function.return_type != Type::Void {
                self.report(
                    self.tree.span(node),
                    format!(
                        "Function `{name}` must return a value of type `{}`",
                        self.type_name(function.return_type)
                    ),
                    Some("Return a value after `return`"),
                );
            }
            return;
        }

        if function.return_type == Type::Void {
            // Any type is accepted here, so a void call is not reported a second time. An `if`
            // or `match` is checked as a value, since it is in a place where it may produce one.
            match *self.tree.node(statement.argument) {
                Node::IfExpression(_) | Node::MatchExpression(_) => {
                    self.check_block_like(statement.argument, Usage::Value);
                }
                _ => {
                    self.check_expression(statement.argument);
                }
            }
            self.report(
                self.tree.span(statement.argument),
                format!("Function `{name}` does not return a value"),
                Some("Remove the value, or add a return type, such as `-> Float64`"),
            );
            return;
        }

        let argument_type = self.check_produced_value(statement.argument);
        self.check_assignable(argument_type, function.return_type, statement.argument);
    }

    /// The type a call produces, which is the type its function returns. The callee must be a
    /// name that refers to a function, or a member access that names a method, see
    /// [`Checker::check_method_call`], and the arguments must match its parameters in number
    /// and, by position, in type.
    pub(super) fn check_call_expression(
        &mut self,
        node: NodeIndex,
        expression: CallExpression,
    ) -> Type {
        let callee = expression.callee;
        if let Node::MemberExpression(member) = *self.tree.node(callee) {
            return self.check_method_call(node, expression, member);
        }
        if *self.tree.node(callee) != Node::IdentifierReference {
            // Any type is accepted here, so a void call is not reported a second time, and an
            // error has been reported already, such as a function read as a value in `(f)()`.
            if self.check_expression(callee) != Type::Error {
                self.report(
                    self.tree.span(callee),
                    "Only a function can be called".to_owned(),
                    None,
                );
            }
            self.check_arguments(expression, &[]);
            return Type::Error;
        }

        // The binder has reported an unresolved name already.
        let symbol = self.semantic.node_symbol(callee);
        if symbol.is_null() {
            self.check_arguments(expression, &[]);
            return Type::Error;
        }
        let symbol_kind = self.semantic.symbol(symbol).kind;
        if symbol_kind != SymbolKind::Function {
            let name = self.tree.text(callee);
            self.report(
                self.tree.span(callee),
                format!("`{name}` is a {}, not a function", symbol_kind.name()),
                None,
            );
            self.check_arguments(expression, &[]);
            return Type::Error;
        }

        let Node::FunctionDeclaration(declaration) =
            *self.tree.node(self.semantic.symbol(symbol).declaration)
        else {
            unreachable!("a function symbol is declared by a function");
        };
        self.check_call_signature(node, expression, declaration);

        // Calls only resolve to functions whose signatures are checked already: every
        // top-level one before any body, and a nested one before the statements after it.
        let return_type = self.semantic.symbol_type(symbol);
        debug_assert_ne!(return_type, Type::Unresolved);
        return_type
    }

    /// Checks that the arguments of the call at `node` match the parameters of the function
    /// declared by `declaration` in number and, by position, in type. A method's `self` is
    /// not among them, because it is the object the method is called on.
    pub(super) fn check_call_signature(
        &mut self,
        node: NodeIndex,
        expression: CallExpression,
        declaration: FunctionDeclaration,
    ) {
        let Node::FormalParameters(params) = *self.tree.node(declaration.params) else {
            unreachable!("a function has a parameter list");
        };
        let parameter_types: Vec<Type> = self
            .tree
            .children(params.items)
            .iter()
            .map(|&parameter| {
                let Node::FormalParameter(formal) = *self.tree.node(parameter) else {
                    unreachable!("a parameter list holds parameters");
                };
                self.resolve_type(formal.type_annotation)
            })
            .collect();

        if expression.arguments.len as usize != parameter_types.len() {
            let expected = parameter_types.len();
            let found = expression.arguments.len;
            let noun = if expected == 1 {
                "argument"
            } else {
                "arguments"
            };
            self.report(
                self.tree.span(node),
                format!("Expected {expected} {noun}, but found {found}"),
                None,
            );
        }
        self.check_arguments(expression, &parameter_types);
    }

    /// Checks every argument of the call, and that each one fits the parameter type at its
    /// position, where there is one.
    pub(super) fn check_arguments(&mut self, expression: CallExpression, parameter_types: &[Type]) {
        // Children are read by position because reporting mutates the tree.
        for position in 0..expression.arguments.len {
            let argument = self.tree.children(expression.arguments)[position as usize];
            let argument_type = self.check_value(argument);
            if let Some(&parameter_type) = parameter_types.get(position as usize) {
                self.check_assignable(argument_type, parameter_type, argument);
            }
        }
    }
}
