mod assignments;
mod expressions;
mod functions;
mod literals;
mod statements;
mod structs;
mod types;
mod variables;

use crate::ast::{Diagnostic, IndexRange, Node, NodeIndex, Program, Tree};
use crate::lexer::{Lexer, LexicalError};
use crate::token::{Span, Token, TokenKind};

/// Parses `source` into a tree. Syntax errors are collected in [`Tree::diagnostics`].
pub fn parse(source: &str) -> Tree<'_> {
    Parser::new(source).parse_program()
}

struct Parser<'source> {
    lexer: Lexer<'source>,
    tree: Tree<'source>,
    current_token: Token,
    /// Where the last consumed token ended. An error at the end of the file is placed here,
    /// right after the last token, instead of past the trailing whitespace.
    previous_token_end: u32,
    /// Child lists under construction, see [`Parser::with_scratch`].
    scratch: Vec<NodeIndex>,
    /// The grammar contexts the current token is in, see [`Parser::with_context`].
    context: Context,
}

/// Grammar contexts that decide what may be parsed, such as whether `return` is allowed. Each
/// context is one bit, as yuku packs its context flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Context(u8);

impl Context {
    /// Outside every context, as at the top level.
    const NONE: Context = Context(0);
    /// Inside a function body, where `return` is allowed.
    const IN_FUNCTION: Context = Context(1 << 0);
    /// Inside the braces of an `impl` block, where a function is a method, so it may take a
    /// `self` parameter. It does not cross into a method body, so a function nested in a
    /// method is not a method.
    const IN_IMPL: Context = Context(1 << 1);
    /// Inside the test of an `if` or `while`, or the discriminant of a `match`, where a `{`
    /// after a name starts the block or the arms rather than a struct literal, as in Rust. It
    /// does not cross into delimiters that end an expression unambiguously, such as
    /// parentheses, see [`Parser::parse_delimited_expression`].
    const NO_STRUCT_LITERAL: Context = Context(1 << 2);
    /// Set with [`Context::NO_STRUCT_LITERAL`] in the test of a `while` rather than an `if`,
    /// only so that a struct literal there is reported with the right keyword.
    const IN_WHILE_TEST: Context = Context(1 << 3);
    /// Set with [`Context::NO_STRUCT_LITERAL`] in the discriminant of a `match`, for the same
    /// reason as [`Context::IN_WHILE_TEST`].
    const IN_MATCH_DISCRIMINANT: Context = Context(1 << 4);

    /// Whether every context of `other` is set in `self`.
    const fn contains(self, other: Context) -> bool {
        self.0 & other.0 == other.0
    }

    /// `self` with the contexts of `other` added.
    const fn with(self, other: Context) -> Context {
        Context(self.0 | other.0)
    }

    /// `self` with the contexts of `other` removed.
    const fn without(self, other: Context) -> Context {
        Context(self.0 & !other.0)
    }
}

impl<'source> Parser<'source> {
    fn new(source: &'source str) -> Parser<'source> {
        Parser {
            lexer: Lexer::new(source),
            tree: Tree::new(source),
            current_token: Token {
                span: Span { start: 0, end: 0 },
                kind: TokenKind::Eof,
            },
            previous_token_end: 0,
            scratch: Vec::new(),
            context: Context::NONE,
        }
    }

    fn parse_program(mut self) -> Tree<'source> {
        if self.advance().is_none() {
            self.current_token = self.recover_next_token();
        }

        let body = self
            .with_scratch(|parser| {
                while parser.current_token.kind != TokenKind::Eof {
                    let declaration = match parser.current_token.kind {
                        TokenKind::Fn => parser.parse_function_declaration(),
                        TokenKind::Struct => parser.parse_struct_declaration(),
                        TokenKind::Impl => parser.parse_impl_declaration(),
                        _ => {
                            parser.report_expected(
                                "a declaration",
                                Some(
                                    "Only functions, structs and impl blocks can be declared at \
                                     the top level",
                                ),
                            );
                            None
                        }
                    };
                    match declaration {
                        Some(declaration) => parser.scratch.push(declaration),
                        None => parser.recover(None),
                    }
                }
                Some(())
            })
            .expect("a program body recovers from every failed declaration");

        let span = Span {
            start: 0,
            end: self.current_token.span.end,
        };
        self.tree.root = self.tree.add_node(Node::Program(Program { body }), span);
        self.tree
    }

    /// Moves to the next token. On a lexical error, the error is reported, the current token
    /// is left unchanged, and `None` is returned so the caller abandons its statement.
    fn advance(&mut self) -> Option<()> {
        match self.lexer.next_token() {
            Ok(token) => {
                self.previous_token_end = self.current_token.span.end;
                self.current_token = token;
                Some(())
            }
            Err(error) => {
                self.report_lexical_error(error);
                None
            }
        }
    }

    /// Consumes the current token if it is of `kind`, otherwise reports `expected`, as
    /// [`Parser::report_expected`] does.
    fn expect(
        &mut self,
        kind: TokenKind,
        expected: &str,
        help: Option<&'static str>,
    ) -> Option<Token> {
        let token = self.current_token;
        if token.kind != kind {
            self.report_expected(expected, help);
            return None;
        }
        self.advance()?;
        Some(token)
    }

    /// Skips tokens after a failed statement or declaration until the start of the next one,
    /// which follows a `;` or begins with `let`, `fn`, `return`, `if`, `match`, `while`, `do`,
    /// `break`, `continue`, `struct` or `impl`, or until `terminator`, the token that closes
    /// the enclosing body, such as the `}` of a function body. The program body has no
    /// terminator.
    ///
    /// Braces are counted, so a block inside the failed statement, such as the body of a
    /// nested function, is skipped whole instead of its `}` being taken for the terminator. The
    /// current token is always skipped, so recovery makes progress even when the statement
    /// failed on a `let`, unless it is the terminator, which is left for the body to consume.
    fn recover(&mut self, terminator: Option<TokenKind>) {
        if Some(self.current_token.kind) == terminator {
            return;
        }
        let mut depth: u32 = 0;
        while self.current_token.kind != TokenKind::Eof {
            let skipped = self.current_token.kind;
            match skipped {
                TokenKind::LeftBrace => depth += 1,
                // a stray `}` at the top level closes nothing
                TokenKind::RightBrace => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.skip_token();
            if depth > 0 {
                continue;
            }
            if skipped == TokenKind::Semicolon {
                return;
            }
            let kind = self.current_token.kind;
            if Some(kind) == terminator
                || matches!(
                    kind,
                    TokenKind::Let
                        | TokenKind::Fn
                        | TokenKind::Return
                        | TokenKind::If
                        | TokenKind::Match
                        | TokenKind::While
                        | TokenKind::Do
                        | TokenKind::Break
                        | TokenKind::Continue
                        | TokenKind::Struct
                        | TokenKind::Impl
                )
            {
                return;
            }
        }
    }

    /// Consumes the `}` that is the current token and closes a declaration or a block, such as
    /// a function body, and returns where it ends. A lexical error right after the `}` belongs
    /// to whatever follows, so it is reported without losing the declaration or block, which is
    /// complete.
    fn close_braces(&mut self) -> u32 {
        debug_assert_eq!(self.current_token.kind, TokenKind::RightBrace);
        let end = self.current_token.span.end;
        if self.advance().is_none() {
            self.skip_token();
        }
        end
    }

    /// Skips tokens after an error inside braces that are open in an expression, such as those
    /// of a struct literal, through the `}` that closes them. Otherwise [`Parser::recover`]
    /// would take that `}` for the one closing the enclosing body. A `;` outside any inner
    /// braces stops the skipping before it, because no expression holds one, so the braces
    /// were left unclosed, and the `;` ends the statement.
    fn skip_to_closing_brace(&mut self) {
        let mut depth: u32 = 1;
        while self.current_token.kind != TokenKind::Eof {
            match self.current_token.kind {
                TokenKind::LeftBrace => depth += 1,
                TokenKind::RightBrace => depth -= 1,
                TokenKind::Semicolon if depth == 1 => return,
                _ => {}
            }
            self.skip_token();
            if depth == 0 {
                return;
            }
        }
    }

    /// Moves past the current token while recovering, skipping any lexical errors silently.
    fn skip_token(&mut self) {
        self.previous_token_end = self.current_token.span.end;
        self.current_token = self.recover_next_token();
    }

    // Every lexical error moves the lexer past the offending text, so this loop ends at Eof
    // at the latest. Only the first error of a broken statement is reported.
    fn recover_next_token(&mut self) -> Token {
        loop {
            if let Ok(token) = self.lexer.next_token() {
                return token;
            }
        }
    }

    /// Runs `body`, which pushes a child list onto the scratch list, and flushes that list into
    /// the tree. The scratch list is truncated back to where it was in both outcomes, even when
    /// `body` fails early through `?`, so nested lists can share it.
    fn with_scratch(&mut self, body: impl FnOnce(&mut Self) -> Option<()>) -> Option<IndexRange> {
        let checkpoint = self.scratch.len();
        let result = body(self).map(|()| self.tree.add_children(&self.scratch[checkpoint..]));
        self.scratch.truncate(checkpoint);
        result
    }

    /// Runs `body` in `context`, which replaces the current contexts rather than adding to
    /// them, so a context that does not cross into a function body cannot leak into one. The
    /// previous contexts are restored in both outcomes, even when `body` fails early through `?`.
    fn with_context<T>(
        &mut self,
        context: Context,
        body: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<T> {
        let saved = self.context;
        self.context = context;
        let result = body(self);
        self.context = saved;
        result
    }

    fn report(&mut self, span: Span, message: String, help: Option<&'static str>) {
        self.tree.diagnostics.push(Diagnostic {
            message,
            span,
            help,
        });
    }

    /// Reports that `expected` was expected where the current token is, or right after the last
    /// token when the file ends there. `expected` says what was expected and, where it helps,
    /// why, such as "`)` to close the argument list", and the token found is appended to it.
    fn report_expected(&mut self, expected: &str, help: Option<&'static str>) {
        let token = self.current_token;
        let (span, found) = match token.kind {
            TokenKind::Eof => {
                let end = self.previous_token_end;
                (Span { start: end, end }, "end of file".to_owned())
            }
            _ => (token.span, format!("`{}`", token.text(self.tree.source()))),
        };
        self.report(
            span,
            format!("Expected {expected}, but found {found}"),
            help,
        );
    }

    #[cold]
    fn report_lexical_error(&mut self, error: LexicalError) {
        self.report(
            error.span,
            error.kind.message().to_owned(),
            Some(error.kind.help()),
        );
    }
}

/// The help for a `&` anywhere but before `self`.
const AMPERSAND_HELP: &str = "`&` can only be used before `self`, as in `&self` or `&mut self`";
