# AGENTS.md

Unless explicitly instructed otherwise by the user, all guidelines
and rules in this document must be followed at all times.

## Introduction

skank is a language implemented in Rust (2024 edition) that
transpiles to the following target languages:

- Swift (6+)
- Kotlin (2.4+)
- TypeScript (ECMAScript 2022 / ES2022)

skank exists to express structured data and logic in a readable,
maintainable syntax where traditional data formats become cumbersome.

Although skank resembles a programming language, generated code runs
natively in the target language and its environment, with no
interpreter or virtual machine.

Where the targets' built-in behavior differs and skank must behave the
same everywhere, such as converting a number to text, generated code
calls the skank runtime library. The library lives in `runtime/`, with
one package per target:

    runtime/
    ├── kotlin/  Gradle project, package `skank`
    ├── swift/   Swift package, module `skank`
    └── ts/      npm package `skank`, built with Vite

- Generated code reaches the runtime only through the `skank` namespace,
  such as `skank.formatNumber(x)`. No skank name can contain `skank`,
  so the namespace never collides with a user's names.
- Generated code depends on the runtime only when a program uses one of
  its features.
- Every runtime feature exists in all three packages with the same
  behavior. A target whose built-in behavior already matches may call it
  directly instead of the runtime.

## Compiler Design

- Follow the compiler design, architecture, and implementation
  techniques of [yuku](https://github.com/yuku-toolchain/yuku).
  A local copy of yuku is provided in the repository root.
- Adapt its techniques to Rust and skank's requirements rather than
  directly translating its Zig implementation.

## Development Workflow

- Implement features one compiler phase at a time, following the
  applicable order: lexer, parser, analyzer, and codegen.
- Changes to earlier phases are allowed when required by the
  current phase.
- After completing a phase, stop and wait for the user's review
  and explicit approval before proceeding to the next phase.

## Rules

- Always use fixed-width integer types (e.g., `u32`, `i32`) instead
  of platform-dependent types (`usize`, `isize`) wherever we own
  the type.
- Always verify target language behavior by compiling and/or executing
  examples using the actual target toolchain. Never guess or assume
  behavior; explicitly report if verification is not possible.

## Testing

- Write tests only after completing all applicable compiler phases
  for a feature. Do not write tests during intermediate phases.
- Use end-to-end fixture-based testing through the complete compiler
  pipeline.
- Each fixture consists of a `.skank` source file, expected skank
  compiler stderr, and expected target stdout and stderr files.
- Compare actual output against expected output exactly.
- Keep expected output files and target sections present even when empty.
- Never modify expected outputs merely to make failing tests pass.
- Test runtime features with unit tests in each runtime package, using
  that ecosystem's test framework (Vitest, Swift Testing, `kotlin.test`),
  not with fixtures. Each package tests the same cases.

Fixtures must follow this directory structure:

    tests/
    └── fixtures/
        └── <fixture_name>/
            ├── input.skank
            ├── stderr.txt
            ├── targets.stdout.txt
            └── targets.stderr.txt

Both target output files must use the following section delimiters
in this order:

    === swift ===
    === kotlin ===
    === typescript ===

Fixtures that fail during skank compilation do not require
target output files.

## Git and Commits

- All commit messages must follow the Conventional Commits specification.
- The available commit scopes are:
    - `lexer`
    - `parser`
    - `analyzer`
    - `codegen`
    - `runtime`
- The scope may be omitted if the changes cover all scopes or do not
  affect any of the available scopes.
- Never commit automatically. Only create commits when explicitly
  instructed by the user.
