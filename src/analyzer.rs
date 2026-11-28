mod binder;
mod checker;
mod semantic;

pub use semantic::{
    Field, Member, Semantic, Struct, StructId, Symbol, SymbolId, SymbolKind, SymbolUsage, Type,
};

use crate::ast::{DoWhileStatement, Node, NodeIndex, Tree};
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

/// Whether the statement at `statement` can end without jumping, so the statement after it
/// can run. A statement cannot when every path through it jumps: a `return`, `break` or
/// `continue`, a block with such a statement or tail, an `if` with an `else` whose every
/// branch jumps, a `match` whose every arm jumps, or a `do`-`while` whose body jumps out of
/// it, see
/// [`do_while_completes_normally`]. A `while` always can, since its body may not run at all.
///
/// It also answers for an expression, such as the tail of a block: an `if` or `match` is as
/// above, and any other expression can, unless a value it is made of is an `if` or `match`
/// that cannot. Under the analyzer's rules, those produce a value only as the initializer of
/// a variable, the value of an assignment, the argument of a `return`, the tail of a block or
/// the body of a `match` arm, so only those are looked into.
///
/// A `break` or `continue` cannot leave a function, so a function body that cannot end
/// without jumping returns on every path.
///
/// Only the structure counts, not the values of the conditions, as in Kotlin, which rejects a
/// function whose only `return` is in `if (true) { ... }`. A `while true { ... }` is no
/// exception, so a function with a return type still needs a `return` after one.
pub(crate) fn completes_normally(tree: &Tree<'_>, statement: NodeIndex) -> bool {
    match *tree.node(statement) {
        Node::ReturnStatement(_) | Node::BreakStatement(_) | Node::ContinueStatement(_) => false,
        Node::BlockStatement(block) => {
            tree.children(block.body)
                .iter()
                .all(|&statement| completes_normally(tree, statement))
                && (block.tail.is_null() || completes_normally(tree, block.tail))
        }
        Node::IfExpression(expression) => {
            expression.alternate.is_null()
                || completes_normally(tree, expression.consequent)
                || completes_normally(tree, expression.alternate)
        }
        // Every `match` covers every value, which the checker requires, so one arm runs. One
        // without arms is reported, and taken to complete so nothing after it is lost.
        Node::MatchExpression(expression) => {
            expression.arms.len == 0
                || tree.children(expression.arms).iter().any(|&arm| {
                    let Node::MatchArm(arm) = *tree.node(arm) else {
                        unreachable!("a match holds arms");
                    };
                    completes_normally(tree, arm.body)
                })
        }
        Node::DoWhileStatement(statement) => do_while_completes_normally(tree, statement, None),
        Node::LabeledStatement(statement) => match *tree.node(statement.body) {
            Node::DoWhileStatement(body) => {
                do_while_completes_normally(tree, body, Some(tree.text(statement.label)))
            }
            _ => completes_normally(tree, statement.body),
        },
        Node::ExpressionStatement(statement) => completes_normally(tree, statement.expression),
        Node::VariableDeclaration(declaration) => completes_normally(tree, declaration.init),
        Node::AssignmentExpression(expression) => completes_normally(tree, expression.value),
        Node::ParenthesizedExpression(expression) => {
            completes_normally(tree, expression.expression)
        }
        _ => true,
    }
}

/// Whether a `do`-`while` with the given `label` can end without jumping. Its body runs at
/// least once, so it can when its body can, then leaves the loop once the condition is false,
/// or when a `break` or `continue` that can run jumps to it, the `continue` by way of the
/// condition.
fn do_while_completes_normally(
    tree: &Tree<'_>,
    statement: DoWhileStatement,
    label: Option<&str>,
) -> bool {
    completes_normally(tree, statement.body) || jumps_to(tree, statement.body, label, true)
}

/// Whether a `break` or `continue` that can run in the statement at `statement` jumps to the
/// loop with the given `label` around it. `innermost` is whether no other loop is in between,
/// so a jump without a label goes to that loop too. A label names one loop only, since an
/// inner loop cannot reuse the label of an outer one, and a jump cannot leave a function, so
/// nested functions are not searched. An `if` or `match` that produces a value is searched
/// where [`completes_normally`] looks for one.
fn jumps_to(tree: &Tree<'_>, statement: NodeIndex, label: Option<&str>, innermost: bool) -> bool {
    let targets = |jump: NodeIndex| match jump.is_null() {
        true => innermost,
        false => Some(tree.text(jump)) == label,
    };
    match *tree.node(statement) {
        Node::BreakStatement(statement) => targets(statement.label),
        Node::ContinueStatement(statement) => targets(statement.label),
        Node::ReturnStatement(statement) => {
            !statement.argument.is_null() && jumps_to(tree, statement.argument, label, innermost)
        }
        Node::BlockStatement(block) => {
            for &statement in tree.children(block.body) {
                if jumps_to(tree, statement, label, innermost) {
                    return true;
                }
                // The statements after this one cannot run.
                if !completes_normally(tree, statement) {
                    return false;
                }
            }
            !block.tail.is_null() && jumps_to(tree, block.tail, label, innermost)
        }
        Node::IfExpression(expression) => {
            jumps_to(tree, expression.consequent, label, innermost)
                || (!expression.alternate.is_null()
                    && jumps_to(tree, expression.alternate, label, innermost))
        }
        Node::MatchExpression(expression) => tree.children(expression.arms).iter().any(|&arm| {
            let Node::MatchArm(arm) = *tree.node(arm) else {
                unreachable!("a match holds arms");
            };
            jumps_to(tree, arm.body, label, innermost)
        }),
        Node::WhileStatement(statement) => jumps_to(tree, statement.body, label, false),
        Node::DoWhileStatement(statement) => jumps_to(tree, statement.body, label, false),
        Node::LabeledStatement(statement) => jumps_to(tree, statement.body, label, innermost),
        Node::ExpressionStatement(statement) => {
            jumps_to(tree, statement.expression, label, innermost)
        }
        Node::VariableDeclaration(declaration) => {
            jumps_to(tree, declaration.init, label, innermost)
        }
        Node::AssignmentExpression(expression) => {
            jumps_to(tree, expression.value, label, innermost)
        }
        Node::ParenthesizedExpression(expression) => {
            jumps_to(tree, expression.expression, label, innermost)
        }
        _ => false,
    }
}
