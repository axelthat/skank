mod assignments;
mod expressions;
mod functions;
mod statements;
mod types;
mod variables;

use super::semantic::{Semantic, Type};
use crate::ast::{Diagnostic, Node, NodeIndex, Tree};
use crate::token::Span;

/// The second analysis pass. Computes the type of every symbol the binder created and reports
/// values whose type does not fit where they are used.
pub(super) struct Checker<'a, 'source> {
    tree: &'a mut Tree<'source>,
    semantic: &'a mut Semantic,
    /// The functions enclosing the current node, innermost last.
    functions: Vec<FunctionContext>,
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
        };

        // Every top-level signature is checked before any body, so a call can be checked
        // whatever the order of the functions. Children are read by position because reporting
        // mutates the tree.
        for pass in [
            Checker::check_function_signature,
            Checker::check_function_body,
        ] {
            for position in 0..program.body.len {
                let node = checker.tree.children(program.body)[position as usize];
                let Node::FunctionDeclaration(declaration) = *checker.tree.node(node) else {
                    unreachable!("the program holds only functions");
                };
                pass(&mut checker, declaration);
            }
        }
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
            // Only a call to a function can be void, and its callee is a name.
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
                source_type.name(),
                target_type.name()
            );
            self.report(self.tree.span(node), message, None);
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
