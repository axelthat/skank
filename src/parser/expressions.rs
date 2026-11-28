use super::{AMPERSAND_HELP, Context, Parser};
use crate::ast::{
    BinaryExpression, BinaryOperator, CallExpression, FieldInitializer, IfExpression,
    MemberExpression, Node, NodeIndex, ParenthesizedExpression, StructExpression, UnaryExpression,
    UnaryOperator,
};
use crate::token::{Span, TokenKind, precedence};

impl Parser<'_> {
    pub(super) fn parse_expression(&mut self) -> Option<NodeIndex> {
        self.parse_expression_with(precedence::LOWEST)
    }

    /// Parses an expression between delimiters, such as the parentheses of a call, that end it
    /// unambiguously, so it may hold a struct literal even inside the test of an `if` or
    /// `while`.
    pub(super) fn parse_delimited_expression(&mut self) -> Option<NodeIndex> {
        let context = self.context.without(Context::NO_STRUCT_LITERAL);
        self.with_context(context, Self::parse_expression)
    }

    /// Parses an expression whose infix operators all bind at least as tightly as
    /// `min_precedence`. A looser operator ends the expression and is left for the caller.
    pub(super) fn parse_expression_with(&mut self, min_precedence: u8) -> Option<NodeIndex> {
        let mut left = self.parse_prefix()?;
        // The precedence of the operator that produced `left`, or zero when `left` is the prefix.
        let mut left_precedence = 0;

        loop {
            let precedence = self.current_token.kind.precedence();
            // a precedence of zero marks a token that is not an infix operator
            if precedence == 0 || precedence < min_precedence {
                return Some(left);
            }
            // Comparisons do not associate, as in Rust: `a < b < c` is rejected rather than
            // read as `(a < b) < c`. A parenthesized comparison is a prefix, so it can still be
            // compared.
            if precedence == precedence::COMPARISON && left_precedence == precedence::COMPARISON {
                self.report(
                    self.current_token.span,
                    "Comparison operators cannot be chained".to_owned(),
                    Some("Split the comparison in two, such as `a < b && b < c`"),
                );
                return None;
            }
            left = self.parse_infix(left, precedence)?;
            left_precedence = precedence;
        }
    }

    /// Parses the operation that the current token, an infix operator of `precedence`, applies
    /// to `left`: a call, a member access, an assignment, or a binary operation.
    ///
    /// Unlike yuku, there is no unexpected token to report here. Every token with a precedence
    /// is one of these operators, and a token without one never gets here: it ends the
    /// expression, and the caller reports what it expected instead, such as `;`.
    fn parse_infix(&mut self, left: NodeIndex, precedence: u8) -> Option<NodeIndex> {
        match self.current_token.kind {
            TokenKind::LeftParen => self.parse_call_expression(left),
            TokenKind::Dot => self.parse_member_expression(left),
            kind if kind.is_assignment_operator() => {
                self.parse_assignment_expression(left, precedence)
            }
            _ => self.parse_binary_expression(left, precedence),
        }
    }

    fn parse_binary_expression(&mut self, left: NodeIndex, precedence: u8) -> Option<NodeIndex> {
        let operator = BinaryOperator::from_token(self.current_token.kind);
        self.advance()?;

        // Every binary operator is left-associative, so an operator of the same precedence
        // in the right operand must end it: `1 - 2 - 3` is `(1 - 2) - 3`.
        let right = self.parse_expression_with(precedence + 1)?;

        let span = Span {
            start: self.tree.span(left).start,
            end: self.tree.span(right).end,
        };
        let expression = BinaryExpression {
            left,
            right,
            operator,
        };
        Some(self.tree.add_node(Node::BinaryExpression(expression), span))
    }

    /// Parses an expression that does not start with an operand: a prefix operation, or a
    /// primary expression.
    fn parse_prefix(&mut self) -> Option<NodeIndex> {
        if matches!(
            self.current_token.kind,
            TokenKind::Minus | TokenKind::LogicalNot | TokenKind::Tilde
        ) {
            return self.parse_unary_expression();
        }
        self.parse_primary()
    }

    /// Parses a literal, a name, `self`, a struct literal, a parenthesized expression, or an
    /// `if`.
    fn parse_primary(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        let node = match token.kind {
            TokenKind::IntegerLiteral => Node::IntegerLiteral,
            TokenKind::FloatLiteral => Node::FloatLiteral,
            TokenKind::True | TokenKind::False => Node::BooleanLiteral,
            TokenKind::StringLiteral => Node::StringLiteral,
            TokenKind::Identifier => return self.parse_name_or_struct_expression(),
            TokenKind::SelfValue => Node::SelfExpression,
            TokenKind::LeftParen => return self.parse_parenthesized_expression(),
            TokenKind::StringHead => return self.parse_string_interpolation(),
            // The analyzer accepts an `if` as a value only where every target can produce one,
            // such as the initializer of a variable, so it is parsed wherever an operand may be.
            TokenKind::If => return self.parse_if_expression(),
            TokenKind::Ampersand => {
                self.report(
                    token.span,
                    "skank has no references".to_owned(),
                    Some(AMPERSAND_HELP),
                );
                return None;
            }
            _ => {
                self.report_expected("an expression", None);
                return None;
            }
        };

        self.advance()?;
        Some(self.tree.add_node(node, token.span))
    }

    /// Parses a name, which starts a struct literal when `{` follows it, as in
    /// `User { name: "Nick" }`, and is an `IdentifierReference` otherwise.
    ///
    /// In the test of an `if` or `while`, a `{` after a name starts the block instead, as in
    /// Rust, so `if a { ... }` tests `a`. A struct literal there must be parenthesized. One
    /// that is not is still recognized by its `{ field:`, reported, and parsed, so that the
    /// statement parses on.
    fn parse_name_or_struct_expression(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        self.advance()?;

        if self.current_token.kind != TokenKind::LeftBrace {
            return Some(self.tree.add_node(Node::IdentifierReference, token.span));
        }
        let restricted = self.context.contains(Context::NO_STRUCT_LITERAL);
        if restricted && !self.is_at_struct_fields() {
            return Some(self.tree.add_node(Node::IdentifierReference, token.span));
        }

        let name = self.tree.add_node(Node::TypeReference, token.span);
        let expression = self.parse_struct_expression(name)?;
        if restricted {
            let (message, help) = if self.context.contains(Context::IN_WHILE_TEST) {
                (
                    "A struct literal in a `while` condition must be in parentheses",
                    "Wrap the struct literal in parentheses, such as \
                     `while a == (Point { x: 1 }) { ... }`",
                )
            } else {
                (
                    "A struct literal in an `if` condition must be in parentheses",
                    "Wrap the struct literal in parentheses, such as \
                     `if a == (Point { x: 1 }) { ... }`",
                )
            };
            self.report(self.tree.span(expression), message.to_owned(), Some(help));
        }
        Some(expression)
    }

    /// Whether the `{` that is the current token starts the fields of a struct literal, that
    /// is, a field name and `:` follow it, and no `while` or `do` after them. A block only
    /// starts that way with a labeled loop, and no field value starts with `while` or `do`,
    /// so this tells an unparenthesized struct literal in an `if` condition from the block
    /// after it. The lexer is rewound after scanning ahead, as yuku does, so no token is
    /// consumed. A lexical error ahead answers no, and is reported when the token is reached.
    fn is_at_struct_fields(&mut self) -> bool {
        debug_assert_eq!(self.current_token.kind, TokenKind::LeftBrace);
        let checkpoint = self.lexer.cursor();
        let name = self.lexer.next_token().map(|token| token.kind);
        let colon = self.lexer.next_token().map(|token| token.kind);
        let value = self.lexer.next_token().map(|token| token.kind);
        self.lexer.rewind(checkpoint);
        name == Ok(TokenKind::Identifier)
            && colon == Ok(TokenKind::Colon)
            && !matches!(value, Ok(TokenKind::While | TokenKind::Do))
    }

    /// Parses `{ field: value, ... }` after the `name` of a struct literal. A trailing comma
    /// is allowed. After an error, the rest of the literal is skipped, see
    /// [`Parser::skip_to_closing_brace`].
    fn parse_struct_expression(&mut self, name: NodeIndex) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::LeftBrace);
        if self.advance().is_none() {
            self.skip_to_closing_brace();
            return None;
        }
        let expression = self.parse_struct_fields(name);
        if expression.is_none() {
            self.skip_to_closing_brace();
        }
        expression
    }

    /// Parses the fields of a struct literal after its `{`, through its `}`.
    fn parse_struct_fields(&mut self, name: NodeIndex) -> Option<NodeIndex> {
        let fields = self.with_scratch(|parser| {
            while !matches!(
                parser.current_token.kind,
                TokenKind::RightBrace | TokenKind::Eof
            ) {
                let field = parser.parse_field_initializer()?;
                parser.scratch.push(field);
                if parser.current_token.kind != TokenKind::Comma {
                    break;
                }
                parser.advance()?;
            }
            Some(())
        })?;

        if self.current_token.kind != TokenKind::RightBrace {
            self.report_expected("`,` or `}` in the struct literal", None);
            return None;
        }
        let end = self.current_token.span.end;
        self.advance()?;

        let span = Span {
            start: self.tree.span(name).start,
            end,
        };
        let expression = StructExpression { name, fields };
        Some(self.tree.add_node(Node::StructExpression(expression), span))
    }

    /// Parses `field: value`. Every field is written with its value, as there is no
    /// shorthand for a variable of the same name.
    fn parse_field_initializer(&mut self) -> Option<NodeIndex> {
        let name = self.parse_identifier_name("a field name")?;
        self.expect(
            TokenKind::Colon,
            "`:` after the field name",
            Some("Give the field a value, such as `age: 40`"),
        )?;
        let value = self.parse_delimited_expression()?;

        let span = Span {
            start: self.tree.span(name).start,
            end: self.tree.span(value).end,
        };
        let field = FieldInitializer { name, value };
        Some(self.tree.add_node(Node::FieldInitializer(field), span))
    }

    /// Parses `.name` after `object`.
    fn parse_member_expression(&mut self, object: NodeIndex) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Dot);
        self.advance()?;

        let property = self.parse_identifier_name("a field or method name after `.`")?;

        let span = Span {
            start: self.tree.span(object).start,
            end: self.tree.span(property).end,
        };
        let expression = MemberExpression { object, property };
        Some(self.tree.add_node(Node::MemberExpression(expression), span))
    }

    /// Parses `(arguments)` after `callee`. A trailing comma is allowed.
    fn parse_call_expression(&mut self, callee: NodeIndex) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::LeftParen);
        self.advance()?;

        let arguments = self.with_scratch(|parser| {
            while !matches!(
                parser.current_token.kind,
                TokenKind::RightParen | TokenKind::Eof
            ) {
                let argument = parser.parse_delimited_expression()?;
                parser.scratch.push(argument);
                if parser.current_token.kind != TokenKind::Comma {
                    break;
                }
                parser.advance()?;
            }
            Some(())
        })?;

        if self.current_token.kind != TokenKind::RightParen {
            self.report_expected("`,` or `)` in the argument list", None);
            return None;
        }
        let end = self.current_token.span.end;
        self.advance()?;

        let span = Span {
            start: self.tree.span(callee).start,
            end,
        };
        let expression = CallExpression { callee, arguments };
        Some(self.tree.add_node(Node::CallExpression(expression), span))
    }

    fn parse_unary_expression(&mut self) -> Option<NodeIndex> {
        let operator_token = self.current_token;
        let operator = UnaryOperator::from_token(operator_token.kind);
        self.advance()?;

        // No binary operator binds as tightly as a prefix one, so the argument stops at the
        // first binary operator: `-2 * 3` is `(-2) * 3`. A call binds more tightly, so `-f(1)`
        // negates the result of `f(1)`.
        let argument = self.parse_expression_with(precedence::UNARY)?;

        let span = Span {
            start: operator_token.span.start,
            end: self.tree.span(argument).end,
        };
        let expression = UnaryExpression { argument, operator };
        Some(self.tree.add_node(Node::UnaryExpression(expression), span))
    }

    fn parse_parenthesized_expression(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::LeftParen);
        let start = self.current_token.span.start;
        self.advance()?;

        let expression = self.parse_delimited_expression()?;
        let right_paren = self.expect(
            TokenKind::RightParen,
            "`)` to close the parenthesized expression",
            None,
        )?;

        let span = Span {
            start,
            end: right_paren.span.end,
        };
        let expression = ParenthesizedExpression { expression };
        Some(
            self.tree
                .add_node(Node::ParenthesizedExpression(expression), span),
        )
    }

    /// Parses `if test { ... } [else if test { ... }]* [else { ... }]`. An `else if` is an
    /// `if` nested as the alternate of the one before it.
    pub(super) fn parse_if_expression(&mut self) -> Option<NodeIndex> {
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
                TokenKind::If => self.parse_if_expression()?,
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
        let expression = IfExpression {
            test,
            consequent,
            alternate,
        };
        Some(self.tree.add_node(Node::IfExpression(expression), span))
    }
}
