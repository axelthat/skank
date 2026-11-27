mod kotlin;
mod swift;
mod typescript;

use crate::analyzer::{Semantic, StructId, SymbolKind, Type};
use crate::ast::{FunctionDeclaration, Node, NodeIndex, SelfParameter, Tree};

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

/// The struct that the type annotation at `node`, a `TypeReference` or `SelfType`, names. It is
/// also how the name of a struct literal resolves.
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
/// value, as `User` and `Self` are in `User.new()` and `Self.new()`.
fn type_object(tree: &Tree<'_>, semantic: &Semantic, object: NodeIndex) -> Option<StructId> {
    match *tree.node(object) {
        Node::SelfType => Some(type_struct(semantic, object)),
        Node::IdentifierReference => {
            let symbol = semantic.node_symbol(object);
            if semantic.symbol(symbol).kind != SymbolKind::Struct {
                return None;
            }
            match semantic.symbol_type(symbol) {
                Type::Struct(id) => Some(id),
                other => unreachable!("a struct symbol has a struct type: {other:?}"),
            }
        }
        _ => None,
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
/// `skank`, so it never collides.
const SELF_COPY: &str = "skankSelf";

/// The width of one level of indentation, which is the same in every target.
const INDENT: &str = "    ";
