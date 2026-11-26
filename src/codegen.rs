mod kotlin;
mod swift;
mod typescript;

use crate::analyzer::Semantic;
use crate::ast::{Node, NodeIndex, Tree};
use crate::keyword::RESERVED_WORD;

/// A language that skank compiles to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Swift,
    Kotlin,
    TypeScript,
}

impl Target {
    /// Every target, in the order fixture sections list them.
    pub const ALL: [Target; 3] = [Target::Swift, Target::Kotlin, Target::TypeScript];

    /// The lowercase name of the target, as fixture sections spell it.
    pub const fn name(self) -> &'static str {
        match self {
            Target::Swift => "swift",
            Target::Kotlin => "kotlin",
            Target::TypeScript => "typescript",
        }
    }

    /// The name of the file a program in this target is written to.
    pub const fn file_name(self) -> &'static str {
        match self {
            Target::Swift => "main.swift",
            Target::Kotlin => "Main.kt",
            Target::TypeScript => "main.ts",
        }
    }
}

/// Generates a program in `target` from an analyzed tree. The tree must be free of errors,
/// because codegen relies on the parser and analyzer having rejected every invalid program.
pub fn generate(tree: &Tree<'_>, semantic: &Semantic, target: Target) -> String {
    debug_assert!(tree.diagnostics.is_empty());

    match target {
        Target::Swift => swift::generate(tree, semantic),
        Target::Kotlin => kotlin::generate(tree, semantic),
        Target::TypeScript => typescript::generate(tree, semantic),
    }
}

/// The operand at `node`, with any parentheses written around it in the source removed, and
/// whether it must be wrapped in parentheses when emitted.
///
/// The targets disagree on precedence: Swift ranks `<<` above `*`, and Kotlin has no bitwise
/// operators, only infix functions that share one precedence level. So instead of relying on
/// any target's precedence, every operand that is itself an operation is wrapped in
/// parentheses, which spells out the grouping of the skank tree. Literals are never wrapped.
fn operand(tree: &Tree<'_>, mut node: NodeIndex) -> (NodeIndex, bool) {
    while let Node::ParenthesizedExpression(expression) = *tree.node(node) {
        node = expression.expression;
    }
    let is_operation = matches!(
        tree.node(node),
        Node::BinaryExpression(_) | Node::UnaryExpression(_)
    );
    (node, is_operation)
}

/// The statements of the function body at `body` that can run: every statement up to and
/// including the first `return`. Swift and Kotlin warn about the statements after it, which
/// skank accepts, so they are not emitted.
fn reachable_statements<'a>(tree: &'a Tree<'_>, body: NodeIndex) -> &'a [NodeIndex] {
    let Node::FunctionBody(body) = *tree.node(body) else {
        unreachable!("not a function body: {body:?}");
    };
    let statements = tree.children(body.body);
    let end = statements
        .iter()
        .position(|&statement| matches!(tree.node(statement), Node::ReturnStatement(_)))
        .map_or(statements.len(), |position| position + 1);
    &statements[..end]
}

/// The parameters of the function whose parameter list is at `params`.
fn parameters<'a>(tree: &'a Tree<'_>, params: NodeIndex) -> &'a [NodeIndex] {
    let Node::FormalParameters(params) = *tree.node(params) else {
        unreachable!("not a parameter list: {params:?}");
    };
    tree.children(params.items)
}

/// The width of one level of indentation, which is the same in every target.
const INDENT: &str = "    ";

/// The name to emit in place of the name at `node`, a binding or a reference, when its symbol
/// shadows a symbol of an enclosing scope, see [`Symbol::shadows`](crate::analyzer::Symbol).
///
/// The targets scope a name differently from skank, where a declaration only takes effect
/// after it. Swift and TypeScript hoist a nested function to the top of its body, so a call
/// before it to the function it shadows would call it instead, and TypeScript rejects a
/// reference before a `let` or `const` anywhere in its block, so a read before it of the
/// variable it shadows would not compile. So a shadowing symbol gets a name of its own, the
/// original name followed by [`RESERVED_WORD`] and the symbol id, which no skank name and no
/// other symbol's name can be.
fn shadowing_name(tree: &Tree<'_>, semantic: &Semantic, node: NodeIndex) -> Option<String> {
    let symbol = semantic.node_symbol(node);
    if symbol.is_null() || !semantic.symbol(symbol).shadows {
        return None;
    }
    Some(format!(
        "{}{RESERVED_WORD}{}",
        tree.text(node),
        symbol.as_u32()
    ))
}
