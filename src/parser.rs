mod assignments;
mod expressions;
mod literals;
mod statements;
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
        }
    }

    fn parse_program(mut self) -> Tree<'source> {
        if self.advance().is_none() {
            self.current_token = self.recover_next_token();
        }

        let body = self
            .with_scratch(|parser| {
                while parser.current_token.kind != TokenKind::Eof {
                    match parser.parse_statement() {
                        Some(statement) => parser.scratch.push(statement),
                        None => parser.recover(),
                    }
                }
                Some(())
            })
            .expect("a program body recovers from every failed statement");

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

    /// Consumes the current token if it is of `kind`, otherwise reports what was expected.
    /// Only kinds with fixed text can be expected.
    fn expect(&mut self, kind: TokenKind) -> Option<Token> {
        let token = self.current_token;
        if token.kind != kind {
            let lexeme = kind.lexeme().expect("expected token kinds have fixed text");
            self.report_expected(&format!("`{lexeme}`"), None);
            return None;
        }
        self.advance()?;
        Some(token)
    }

    /// Skips tokens after a failed statement until the start of the next one, which follows
    /// a `;` or begins with `let`. The current token is always skipped, so recovery makes
    /// progress even when the statement failed on a `let`.
    fn recover(&mut self) {
        while self.current_token.kind != TokenKind::Eof {
            let skipped = self.current_token.kind;
            self.previous_token_end = self.current_token.span.end;
            self.current_token = self.recover_next_token();
            if skipped == TokenKind::Semicolon || self.current_token.kind == TokenKind::Let {
                return;
            }
        }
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

    fn report(&mut self, span: Span, message: String, help: Option<&'static str>) {
        self.tree.diagnostics.push(Diagnostic {
            message,
            span,
            help,
        });
    }

    /// Reports that `expected` was expected where the current token is, or right after the last
    /// token when the file ends there.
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
