mod kotlin;
mod swift;
mod typescript;

use crate::analyzer::{Semantic, StructId, SymbolKind, Type, completes_normally};
use crate::ast::{
    AssignmentOperator, FunctionDeclaration, MatchArm, Node, NodeIndex, SelfParameter, Tree,
};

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

/// The statements of the block at `block`, a function body, a branch of an `if` or the body
/// of a loop, that can run: every statement up to and including the first that cannot end
/// without jumping, see [`completes_normally`]. Swift warns about the statements after it,
/// which skank accepts, so they are not emitted.
fn reachable_statements<'a>(tree: &'a Tree<'_>, block: NodeIndex) -> &'a [NodeIndex] {
    let Node::BlockStatement(block) = *tree.node(block) else {
        unreachable!("not a block: {block:?}");
    };
    let statements = tree.children(block.body);
    let end = statements
        .iter()
        .position(|&statement| !completes_normally(tree, statement))
        .map_or(statements.len(), |position| position + 1);
    &statements[..end]
}

/// The tail of the block at `block`, see [`BlockStatement::tail`](crate::ast::BlockStatement),
/// when it can run, which it cannot after a statement that cannot end without jumping, see
/// [`reachable_statements`].
fn block_tail(tree: &Tree<'_>, block: NodeIndex) -> Option<NodeIndex> {
    let Node::BlockStatement(block) = *tree.node(block) else {
        unreachable!("not a block: {block:?}");
    };
    if block.tail.is_null() {
        return None;
    }
    let completes = tree
        .children(block.body)
        .iter()
        .all(|&statement| completes_normally(tree, statement));
    completes.then_some(block.tail)
}

/// Where the value of a block, or of an `if`, goes, which is what the tail of each branch does
/// with its value.
///
/// Swift and TypeScript cannot produce a value from an `if` whose branches hold statements, so
/// every target lowers an `if` that produces a value by sending the value of each branch to
/// where the `if`'s value goes: `let a = if c { x } else { y };` becomes a declaration without
/// a value, followed by an `if` that assigns `x` or `y` to `a`. This also keeps a `return`,
/// `break` or `continue` in a branch meaning what it does in skank. The analyzer accepts an
/// `if` that produces a value only where it can be lowered this way.
#[derive(Clone, Copy, Debug)]
enum Destination {
    /// The value, if any, is discarded, as for the body of a loop or an `if` statement.
    Discard,
    /// The value is returned, as from the body of a function with a return type.
    Return,
    /// The value is assigned to `target` with `operator`, as in `a += if c { 1 } else { 2 };`.
    Assign {
        target: NodeIndex,
        operator: AssignmentOperator,
    },
    /// The value initializes the variable that the `BindingIdentifier` at the index declares.
    Initialize(NodeIndex),
}

impl Destination {
    /// Where the value of the body of the function goes.
    fn of_body(declaration: FunctionDeclaration) -> Destination {
        match declaration.return_type.is_null() {
            true => Destination::Discard,
            false => Destination::Return,
        }
    }
}

/// The parameters of the function whose parameter list is at `params`.
fn parameters<'a>(tree: &'a Tree<'_>, params: NodeIndex) -> &'a [NodeIndex] {
    let Node::FormalParameters(params) = *tree.node(params) else {
        unreachable!("not a parameter list: {params:?}");
    };
    tree.children(params.items)
}

/// The struct that the type annotation at `node`, a `TypeReference`, names. It is also how the
/// name of a struct literal resolves.
fn type_struct(semantic: &Semantic, node: NodeIndex) -> StructId {
    let symbol = semantic.node_symbol(node);
    match semantic.symbol_type(symbol) {
        Type::Struct(id) => id,
        other => unreachable!("not a struct type: {other:?}"),
    }
}

/// The struct the declaration at `node`, a `StructDeclaration`, declares.
fn declared_struct(tree: &Tree<'_>, semantic: &Semantic, node: NodeIndex) -> StructId {
    let Node::StructDeclaration(declaration) = *tree.node(node) else {
        unreachable!("not a struct declaration: {node:?}");
    };
    type_struct(semantic, declaration.name)
}

/// The name of the struct with the given id, as written in skank.
fn struct_name<'source>(tree: &Tree<'source>, semantic: &Semantic, id: StructId) -> &'source str {
    let Node::StructDeclaration(declaration) = *tree.node(semantic.struct_info(id).declaration)
    else {
        unreachable!("a struct is declared by a struct declaration");
    };
    tree.text(declaration.name)
}

/// The `FunctionDeclaration` of every method of the struct, in source order.
fn methods<'a>(tree: &'a Tree<'_>, semantic: &Semantic, id: StructId) -> &'a [NodeIndex] {
    let implementation = semantic.struct_info(id).implementation;
    if implementation.is_null() {
        return &[];
    }
    let Node::ImplDeclaration(implementation) = *tree.node(implementation) else {
        unreachable!("an implementation is an impl declaration");
    };
    tree.children(implementation.methods)
}

/// The function declared by the `FunctionDeclaration` at `node`.
fn function(tree: &Tree<'_>, node: NodeIndex) -> FunctionDeclaration {
    let Node::FunctionDeclaration(declaration) = *tree.node(node) else {
        unreachable!("not a function declaration: {node:?}");
    };
    declaration
}

/// The arm declared by the `MatchArm` at `node`.
fn match_arm(tree: &Tree<'_>, node: NodeIndex) -> MatchArm {
    let Node::MatchArm(arm) = *tree.node(node) else {
        unreachable!("not a match arm: {node:?}");
    };
    arm
}

/// The prefix of the name a `match` gives its own copy of its discriminant, followed by a
/// number that is unique in the output, so a nested `match` never shadows it, which Kotlin
/// warns about. No skank name can contain `skank`, so it never collides with one.
const MATCH_SUBJECT: &str = "skankMatch";

/// The `self` parameter of the function, or `None` for a function that is not a method, or a
/// static method.
fn receiver(tree: &Tree<'_>, declaration: FunctionDeclaration) -> Option<SelfParameter> {
    let Node::FormalParameters(params) = *tree.node(declaration.params) else {
        unreachable!("a function has a parameter list");
    };
    if params.receiver.is_null() {
        return None;
    }
    let Node::SelfParameter(parameter) = *tree.node(params.receiver) else {
        unreachable!("a receiver is a self parameter");
    };
    Some(parameter)
}

/// Whether the method works on its own copy of the value it is called on, which it does when
/// it takes `mut self` and changes it. A method that takes `mut self` and never changes it
/// behaves as one that takes `self`, so it needs no copy.
fn copies_self(tree: &Tree<'_>, semantic: &Semantic, declaration: FunctionDeclaration) -> bool {
    let Some(parameter) = receiver(tree, declaration) else {
        return false;
    };
    if parameter.reference || !parameter.mutable {
        return false;
    }
    let Node::FormalParameters(params) = *tree.node(declaration.params) else {
        unreachable!("a function has a parameter list");
    };
    let symbol = semantic.node_symbol(params.receiver);
    semantic.symbol_usage(symbol).assigned
}

/// The struct that the object of a member access names when it is a struct rather than a
/// value, as `User` is in `User.new()`.
fn type_object(tree: &Tree<'_>, semantic: &Semantic, object: NodeIndex) -> Option<StructId> {
    if *tree.node(object) != Node::IdentifierReference {
        return None;
    }
    let symbol = semantic.node_symbol(object);
    if semantic.symbol(symbol).kind != SymbolKind::Struct {
        return None;
    }
    match semantic.symbol_type(symbol) {
        Type::Struct(id) => Some(id),
        other => unreachable!("a struct symbol has a struct type: {other:?}"),
    }
}

/// Whether the expression at `node`, used as a value, must be copied by a target whose structs
/// are classes, so that changing one value never changes another. It must be when it reads a
/// struct that lives somewhere else: a variable, a field, or `self`. A struct literal or a
/// call creates a value no one else holds, which needs no copy.
fn needs_copy(tree: &Tree<'_>, semantic: &Semantic, node: NodeIndex) -> bool {
    if !matches!(semantic.node_type(node), Type::Struct(_)) {
        return false;
    }
    let (node, _) = operand(tree, node);
    matches!(
        tree.node(node),
        Node::IdentifierReference | Node::MemberExpression(_) | Node::SelfExpression
    )
}

/// The name a method gives its copy of `self`, see [`copies_self`]. No skank name can contain
/// `skank`, and no target reserves `Receiver`, so no name escaped with the `skank` prefix is
/// spelled the same.
const SELF_COPY: &str = "skankReceiver";

/// The width of one level of indentation, which is the same in every target.
const INDENT: &str = "    ";
