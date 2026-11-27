use super::{Context, Parser};
use crate::ast::{
    BlockStatement, ExpressionStatement, IfStatement, Node, NodeIndex, ReturnStatement,
};
use crate::token::{Span, TokenKind};

impl Parser<'_> {
    pub(super) fn parse_statement(&mut self) -> Option<NodeIndex> {
        match self.current_token.kind {
            TokenKind::Let => self.parse_variable_declaration(),
            TokenKind::Fn => self.parse_function_declaration(),
            TokenKind::Return => self.parse_return_statement(),
            TokenKind::If => self.parse_if_statement(),
            TokenKind::Else => {
                self.report(
                    self.current_token.span,
                    "`else` can only follow the block of an `if`".to_owned(),
                    Some("Remove the `else`, or move it right after the `}` of an `if`"),
                );
                None
            }
            TokenKind::Struct | TokenKind::Impl => self.parse_nested_type_declaration(),
            _ => self.parse_expression_statement(),
        }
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

    /// Parses `expression;`, which includes assignments such as `a += 1;`.
    fn parse_expression_statement(&mut self) -> Option<NodeIndex> {
        let expression = self.parse_expression()?;
        let semicolon = self.expect(TokenKind::Semicolon, "`;` after the expression", None)?;
        let span = Span {
            start: self.tree.span(expression).start,
            end: semicolon.span.end,
        };
        let statement = ExpressionStatement { expression };
        Some(
            self.tree
                .add_node(Node::ExpressionStatement(statement), span),
        )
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

        let mut argument = NodeIndex::NULL;
        if self.current_token.kind != TokenKind::Semicolon {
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

    /// Parses `if test { ... } [else if test { ... }]* [else { ... }]`. An `else if` is an
    /// `if` statement nested as the alternate of the one before it.
    fn parse_if_statement(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::If);
        let start = self.current_token.span.start;
        self.advance()?;

        // A `{` after a name in the test starts the consequent, not a struct literal.
        let context = self.context.with(Context::NO_STRUCT_LITERAL);
        let test = self.with_context(context, Self::parse_expression)?;

        if self.current_token.kind != TokenKind::LeftBrace {
            self.report_expected(
                "`{` after the `if` condition",
                Some("The body of an `if` must be in braces, such as `if a > 0 { ... }`"),
            );
            return None;
        }
        let consequent = self.parse_block_statement("`}` to close the block")?;
        let mut end = self.tree.span(consequent).end;

        let mut alternate = NodeIndex::NULL;
        if self.current_token.kind == TokenKind::Else {
            self.advance()?;
            alternate = match self.current_token.kind {
                TokenKind::If => self.parse_if_statement()?,
                TokenKind::LeftBrace => self.parse_block_statement("`}` to close the block")?,
                _ => {
                    self.report_expected(
                        "`{` or `if` after `else`",
                        Some("The body of an `else` must be in braces, such as `else { ... }`"),
                    );
                    return None;
                }
            };
            end = self.tree.span(alternate).end;
        }

        let span = Span { start, end };
        let statement = IfStatement {
            test,
            consequent,
            alternate,
        };
        Some(self.tree.add_node(Node::IfStatement(statement), span))
    }

    /// Parses `{ statements }`, a function body or the block of an `if` or `else`, with the
    /// `{` as the current token. `closing` is what is expected when the file ends before the
    /// `}`, such as "`}` to close the function body". A failed statement is reported and
    /// skipped, see [`Parser::recover`], so one mistake does not hide the rest of the block.
    pub(super) fn parse_block_statement(&mut self, closing: &str) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::LeftBrace);
        let start = self.current_token.span.start;
        self.advance()?;

        let body = self.with_scratch(|parser| {
            while !matches!(
                parser.current_token.kind,
                TokenKind::RightBrace | TokenKind::Eof
            ) {
                match parser.parse_statement() {
                    Some(statement) => parser.scratch.push(statement),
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
                .add_node(Node::BlockStatement(BlockStatement { body }), span),
        )
    }
}
