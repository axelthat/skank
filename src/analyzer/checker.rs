mod assignments;
mod expressions;
mod functions;
mod statements;
mod structs;
mod types;
mod variables;

use super::semantic::{Semantic, SymbolId, Type};
use crate::ast::{Diagnostic, Node, NodeIndex, Tree};
use crate::token::Span;

/// The second analysis pass. Computes the type of every symbol the binder created and reports
/// values whose type does not fit where they are used.
pub(super) struct Checker<'a, 'source> {
    tree: &'a mut Tree<'source>,
    semantic: &'a mut Semantic,
    /// The functions enclosing the current node, innermost last.
    functions: Vec<FunctionContext>,
    /// The type of `self` in the methods of the current `impl` block, [`Type::Error`] when the
    /// block's struct is unknown, which has been reported already.
    self_type: Type,
    /// Whether the current node can run, as in the binder. Only the checker knows which calls
    /// change their object, so it records those, see [`Semantic::symbol_usage`].
    reachable: bool,
}

/// What the value of a block, or of an `if`, is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Usage {
    /// The value is not used, as for the body of a loop or an `if` statement, so the block
    /// must not produce one.
    Discarded,
    /// The value is used, as for the body of a function with a return type, or the initializer
    /// of a variable.
    Value,
}

/// What a block, or an `if`, produces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BlockValue {
    /// A value of the given type, which is [`Type::Error`] when a mistake in it has been
    /// reported.
    Value(Type),
    /// No value, as when the block has no tail and can end without jumping.
    NoValue,
    /// Nothing, because every path through it jumps, see
    /// [`completes_normally`](crate::analyzer::completes_normally), so it fits wherever a value
    /// is expected.
    Diverges,
}

/// A function whose body is being checked.
#[derive(Clone, Copy, Debug)]
struct FunctionContext {
    /// The function's `BindingIdentifier`, which names it in diagnostics.
    name: NodeIndex,
    /// The type a `return` in the body must give, [`Type::Void`] for none.
    return_type: Type,
}

impl<'a, 'source> Checker<'a, 'source> {
    pub(super) fn check(tree: &'a mut Tree<'source>, semantic: &'a mut Semantic) {
        let Node::Program(program) = *tree.node(tree.root) else {
            unreachable!("the root is a program");
        };
        let mut checker = Checker {
            tree,
            semantic,
            functions: Vec::new(),
            self_type: Type::Error,
            reachable: true,
        };

        // Every top-level signature and field type is checked before any body, so a body can
        // use any function or field, whatever the order of the declarations. Children are read
        // by position because reporting mutates the tree.
        for position in 0..program.body.len {
            let node = checker.tree.children(program.body)[position as usize];
            match *checker.tree.node(node) {
                Node::FunctionDeclaration(declaration) => {
                    checker.check_function_signature(declaration);
                }
                Node::StructDeclaration(declaration) => checker.check_fields(declaration),
                _ => {}
            }
        }
        checker.check_struct_cycles();
        for position in 0..program.body.len {
            let node = checker.tree.children(program.body)[position as usize];
            match *checker.tree.node(node) {
                Node::FunctionDeclaration(declaration) => checker.check_function_body(declaration),
                Node::ImplDeclaration(declaration) => checker.check_methods(declaration),
                _ => {}
            }
        }
    }

    /// The type as written in skank source, for diagnostics.
    fn type_name(&self, value_type: Type) -> &'source str {
        let Type::Struct(id) = value_type else {
            return value_type.name();
        };
        let declaration = self.semantic.struct_info(id).declaration;
        let Node::StructDeclaration(declaration) = *self.tree.node(declaration) else {
            unreachable!("a struct is declared by a struct declaration");
        };
        self.tree.text(declaration.name)
    }

    /// The type of the expression at `node`, which is used as a value. An expression that
    /// produces no value, a void call or an assignment, is reported and typed as an error, so
    /// the mistake is not reported again where the value is used.
    fn check_value(&mut self, node: NodeIndex) -> Type {
        let value_type = self.check_expression(node);
        if value_type != Type::Void {
            return value_type;
        }

        let mut inner = node;
        while let Node::ParenthesizedExpression(expression) = *self.tree.node(inner) {
            inner = expression.expression;
        }
        let (message, help) = match *self.tree.node(inner) {
            // Only a call to a function or a method can be void, and its callee is a name or a
            // member access.
            Node::CallExpression(expression) => {
                let name = self.tree.text(expression.callee);
                (format!("`{name}` does not return a value"), None)
            }
            Node::AssignmentExpression(_) => (
                "An assignment does not produce a value".to_owned(),
                Some("Assign in a statement of its own, such as `a = 1;`"),
            ),
            _ => unreachable!("only calls and assignments are void: {inner:?}"),
        };
        self.report(self.tree.span(node), message, help);
        Type::Error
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
                self.type_name(source_type),
                self.type_name(target_type)
            );
            self.report(self.tree.span(node), message, None);
        }
    }

    /// Records that the symbol with the given id is changed, when the current node can run.
    fn mark_assigned(&mut self, symbol: SymbolId) {
        if self.reachable {
            self.semantic.mark_assigned(symbol);
        }
    }

    fn report(&mut self, span: Span, message: String, help: Option<&'static str>) {
        self.tree.diagnostics.push(Diagnostic {
            message,
            span,
            help,
        });
    }
}
