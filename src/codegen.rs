mod kotlin;
mod swift;
mod typescript;

use crate::ast::Tree;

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
pub fn generate(tree: &Tree<'_>, target: Target) -> String {
    debug_assert!(tree.diagnostics.is_empty());

    match target {
        Target::Swift => swift::generate(tree),
        Target::Kotlin => kotlin::generate(tree),
        Target::TypeScript => typescript::generate(tree),
    }
}
