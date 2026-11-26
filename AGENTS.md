# AGENTS.md

Unless explicitly instructed otherwise by the user, all guidelines
and rules in this document must be followed at all times.

## Introduction

skank is a runtime-free language implemented in Rust (2024 edition)
that transpiles to the following target languages:

- Swift (6+)
- Kotlin (2.4+)
- TypeScript (ECMAScript 2022 / ES2022)

skank exists to express structured data and logic in a readable,
maintainable syntax where traditional data formats become cumbersome.

Although skank resembles a programming language, it has no runtime
of its own. Execution is entirely delegated to the target language
and its environment.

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
- The scope may be omitted if the changes cover all scopes or do not
  affect any of the available scopes.
- Never commit automatically. Only create commits when explicitly
  instructed by the user.
