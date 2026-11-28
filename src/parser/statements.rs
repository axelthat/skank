use super::{Context, Parser};
use crate::ast::{
    BlockStatement, BreakStatement, ContinueStatement, DoWhileStatement, ExpressionStatement,
    LabeledStatement, Node, NodeIndex, ReturnStatement, WhileStatement,
};
use crate::token::{Span, TokenKind};

/// An item of a block: a statement, or the tail that ends the block, see
/// [`BlockStatement::tail`].
#[derive(Clone, Copy, Debug)]
pub(super) enum BlockItem {
    Statement(NodeIndex),
    Tail(NodeIndex),
}

impl Parser<'_> {
    /// Parses an item of a block. An expression is the block's tail when the `}` of the block
    /// follows it instead of a `;`, and so is an `if` or `match` that the `}` follows.
    pub(super) fn parse_statement(&mut self) -> Option<BlockItem> {
        if self.current_token.kind == TokenKind::Identifier && self.is_at_label() {
            return self.parse_labeled_statement();
        }
        let statement = match self.current_token.kind {
            TokenKind::Let => self.parse_variable_declaration(),
            TokenKind::Fn => self.parse_function_declaration(),
            TokenKind::Return => self.parse_return_statement(),
            TokenKind::If | TokenKind::Match => return self.parse_block_like_item(),
            TokenKind::While => self.parse_while_statement(),
            TokenKind::Do => self.parse_do_while_statement(),
            TokenKind::Break | TokenKind::Continue => self.parse_jump_statement(),
            TokenKind::Else => {
                self.report(
                    self.current_token.span,
                    "`else` can only follow the block of an `if`".to_owned(),
                    Some("Remove the `else`, or move it right after the `}` of an `if`"),
                );
                None
            }
            TokenKind::Struct | TokenKind::Impl => self.parse_nested_type_declaration(),
            _ => return self.parse_expression_statement(),
        };
        statement.map(BlockItem::Statement)
    }

    /// Parses an `if` or `match` in statement position, which takes no `;`. It is parsed on
    /// its own rather than as the start of an expression, as in Rust, so no operator after its
    /// closing brace continues it: `if a { ... } -b;` is an `if` and then `-b;`.
    fn parse_block_like_item(&mut self) -> Option<BlockItem> {
        let expression = match self.current_token.kind {
            TokenKind::If => self.parse_if_expression()?,
            _ => self.parse_match_expression()?,
        };
        if self.current_token.kind == TokenKind::RightBrace {
            return Some(BlockItem::Tail(expression));
        }
        let statement = ExpressionStatement { expression };
        let span = self.tree.span(expression);
        let statement = self
            .tree
            .add_node(Node::ExpressionStatement(statement), span);
        Some(BlockItem::Statement(statement))
    }

    /// Parses a `struct` or `impl` declaration in a function body, which is reported because
    /// they are only allowed at the top level. It is still parsed, as yuku does, so that
    /// parsing resumes after it.
    fn parse_nested_type_declaration(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        let is_struct = token.kind == TokenKind::Struct;
        let message = if is_struct {
            "A struct can only be declared at the top level"
        } else {
            "An impl block can only be declared at the top level"
        };
        self.report(
            token.span,
            message.to_owned(),
            Some("Move it out of the function"),
        );
        if is_struct {
            self.parse_struct_declaration()
        } else {
            self.parse_impl_declaration()
        }
    }

    /// Parses `expression;`, which includes assignments such as `a += 1;`, or the expression
    /// that is the tail of the block, which the `}` of the block follows instead of a `;`.
    fn parse_expression_statement(&mut self) -> Option<BlockItem> {
        let expression = self.parse_expression()?;
        if self.current_token.kind == TokenKind::RightBrace {
            return Some(BlockItem::Tail(expression));
        }
        let semicolon = self.expect(TokenKind::Semicolon, "`;` after the expression", None)?;
        let span = Span {
            start: self.tree.span(expression).start,
            end: semicolon.span.end,
        };
        let statement = ExpressionStatement { expression };
        let statement = self
            .tree
            .add_node(Node::ExpressionStatement(statement), span);
        Some(BlockItem::Statement(statement))
    }

    /// Parses `return [argument];`.
    fn parse_return_statement(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Return);
        let start = self.current_token.span.start;
        // The statement is still parsed, as yuku does, so its argument is checked too.
        if !self.context.contains(Context::IN_FUNCTION) {
            self.report(
                self.current_token.span,
                "`return` can only be used inside a function".to_owned(),
                Some("Remove the `return` statement"),
            );
        }
        self.advance()?;

        // No expression starts with `}`, and none follows the end of the file, so a `return`
        // before either is a bare `return` that misses its `;`, rather than one that misses
        // its value.
        let mut argument = NodeIndex::NULL;
        if !matches!(
            self.current_token.kind,
            TokenKind::Semicolon | TokenKind::RightBrace | TokenKind::Eof
        ) {
            argument = self.parse_expression()?;
        }
        let semicolon =
            self.expect(TokenKind::Semicolon, "`;` after the return statement", None)?;

        let span = Span {
            start,
            end: semicolon.span.end,
        };
        let statement = ReturnStatement { argument };
        Some(self.tree.add_node(Node::ReturnStatement(statement), span))
    }

    /// Whether the identifier that is the current token is a label, that is, a `:` follows it.
    /// No expression starts that way. The lexer is rewound after scanning ahead, as in
    /// [`Parser::is_at_struct_fields`].
    fn is_at_label(&mut self) -> bool {
        debug_assert_eq!(self.current_token.kind, TokenKind::Identifier);
        let checkpoint = self.lexer.cursor();
        let next = self.lexer.next_token().map(|token| token.kind);
        self.lexer.rewind(checkpoint);
        next == Ok(TokenKind::Colon)
    }

    /// Parses `label: loop`. A label on any other statement is reported, and the statement is
    /// still parsed, without its label, so that parsing resumes after it.
    fn parse_labeled_statement(&mut self) -> Option<BlockItem> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Identifier);
        let token = self.current_token;
        self.advance()?;
        debug_assert_eq!(self.current_token.kind, TokenKind::Colon);
        self.advance()?;

        if !matches!(self.current_token.kind, TokenKind::While | TokenKind::Do) {
            self.report(
                token.span,
                "Only a loop can have a label".to_owned(),
                Some("Remove the label, or move it right before a `while` or `do`"),
            );
            return self.parse_statement();
        }
        let label = self.tree.add_node(Node::LabelIdentifier, token.span);
        let body = match self.current_token.kind {
            TokenKind::While => self.parse_while_statement()?,
            _ => self.parse_do_while_statement()?,
        };

        let span = Span {
            start: token.span.start,
            end: self.tree.span(body).end,
        };
        let statement = LabeledStatement { label, body };
        let statement = self.tree.add_node(Node::LabeledStatement(statement), span);
        Some(BlockItem::Statement(statement))
    }

    /// Parses `break [label];` or `continue [label];`. Whether it is in a loop, and whether
    /// its label names one, is checked by the binder, which knows the enclosing loops.
    fn parse_jump_statement(&mut self) -> Option<NodeIndex> {
        let keyword = self.current_token;
        debug_assert!(matches!(
            keyword.kind,
            TokenKind::Break | TokenKind::Continue
        ));
        self.advance()?;

        let mut label = NodeIndex::NULL;
        if self.current_token.kind == TokenKind::Identifier {
            label = self
                .tree
                .add_node(Node::LabelIdentifier, self.current_token.span);
            self.advance()?;
        }
        let expected = if keyword.kind == TokenKind::Break {
            "`;` after the break statement"
        } else {
            "`;` after the continue statement"
        };
        let semicolon = self.expect(TokenKind::Semicolon, expected, None)?;

        let span = Span {
            start: keyword.span.start,
            end: semicolon.span.end,
        };
        let node = if keyword.kind == TokenKind::Break {
            Node::BreakStatement(BreakStatement { label })
        } else {
            Node::ContinueStatement(ContinueStatement { label })
        };
        Some(self.tree.add_node(node, span))
    }

    /// Parses `while test { ... }`.
    fn parse_while_statement(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::While);
        let start = self.current_token.span.start;
        self.advance()?;

        // A `{` after a name in the test starts the body, not a struct literal.
        let context = self
            .context
            .with(Context::NO_STRUCT_LITERAL)
            .with(Context::IN_WHILE_TEST);
        let test = self.with_context(context, Self::parse_expression)?;

        if self.current_token.kind != TokenKind::LeftBrace {
            self.report_expected(
                "`{` after the `while` condition",
                Some("The body of a `while` must be in braces, such as `while a > 0 { ... }`"),
            );
            return None;
        }
        let body = self.parse_block_statement("`}` to close the block")?;

        let span = Span {
            start,
            end: self.tree.span(body).end,
        };
        let statement = WhileStatement { test, body };
        Some(self.tree.add_node(Node::WhileStatement(statement), span))
    }

    /// Parses `do { ... } while test;`. Nothing follows the test but the `;`, so a struct
    /// literal in it is unambiguous and needs no parentheses.
    fn parse_do_while_statement(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Do);
        let start = self.current_token.span.start;
        self.advance()?;

        if self.current_token.kind != TokenKind::LeftBrace {
            self.report_expected(
                "`{` after `do`",
                Some("The body of a `do` must be in braces, such as `do { ... } while a > 0;`"),
            );
            return None;
        }
        let body = self.parse_block_statement("`}` to close the block")?;

        self.expect(
            TokenKind::While,
            "`while` after the body of a `do`",
            Some(
                "A `do` body must be followed by its condition, such as `do { ... } while a > 0;`",
            ),
        )?;
        let test = self.parse_expression()?;
        let semicolon = self.expect(
            TokenKind::Semicolon,
            "`;` after the `do`-`while` condition",
            None,
        )?;

        let span = Span {
            start,
            end: semicolon.span.end,
        };
        let statement = DoWhileStatement { body, test };
        Some(self.tree.add_node(Node::DoWhileStatement(statement), span))
    }

    /// Parses `{ statements [tail] }`, a function body or the block of an `if`, `else`,
    /// `while` or `do`, with the `{` as the current token. `closing` is what is expected when the file ends before the
    /// `}`, such as "`}` to close the function body". A failed statement is reported and
    /// skipped, see [`Parser::recover`], so one mistake does not hide the rest of the block.
    pub(super) fn parse_block_statement(&mut self, closing: &str) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::LeftBrace);
        let start = self.current_token.span.start;
        self.advance()?;

        let mut tail = NodeIndex::NULL;
        let body = self.with_scratch(|parser| {
            while !matches!(
                parser.current_token.kind,
                TokenKind::RightBrace | TokenKind::Eof
            ) {
                match parser.parse_statement() {
                    Some(BlockItem::Statement(statement)) => parser.scratch.push(statement),
                    // A tail is only parsed with the `}` as the current token, which ends the
                    // loop.
                    Some(BlockItem::Tail(expression)) => tail = expression,
                    None => parser.recover(Some(TokenKind::RightBrace)),
                }
            }
            if parser.current_token.kind == TokenKind::Eof {
                parser.report_expected(closing, None);
                return None;
            }
            Some(())
        })?;

        let end = self.close_braces();
        let span = Span { start, end };
        Some(
            self.tree
                .add_node(Node::BlockStatement(BlockStatement { body, tail }), span),
        )
    }
}
