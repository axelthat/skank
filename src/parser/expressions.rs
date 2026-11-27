use super::{AMPERSAND_HELP, Parser};
use crate::ast::{
    BinaryExpression, BinaryOperator, CallExpression, FieldInitializer, MemberExpression, Node,
    NodeIndex, ParenthesizedExpression, StructExpression, UnaryExpression, UnaryOperator,
};
use crate::token::{Span, TokenKind, precedence};

impl Parser<'_> {
    pub(super) fn parse_expression(&mut self) -> Option<NodeIndex> {
        self.parse_expression_with(precedence::LOWEST)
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
            TokenKind::Minus | TokenKind::LogicalNot
        ) {
            return self.parse_unary_expression();
        }
        self.parse_primary()
    }

    /// Parses a literal, a name, `self`, `Self`, a struct literal, or a parenthesized
    /// expression.
    fn parse_primary(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        let node = match token.kind {
            TokenKind::IntegerLiteral => Node::IntegerLiteral,
            TokenKind::FloatLiteral => Node::FloatLiteral,
            TokenKind::True | TokenKind::False => Node::BooleanLiteral,
            TokenKind::StringLiteral => Node::StringLiteral,
            TokenKind::Identifier | TokenKind::SelfType => {
                return self.parse_name_or_struct_expression();
            }
            TokenKind::SelfValue => Node::SelfExpression,
            TokenKind::LeftParen => return self.parse_parenthesized_expression(),
            TokenKind::StringHead => return self.parse_string_interpolation(),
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

    /// Parses a name or `Self`, which starts a struct literal when `{` follows it, as in
    /// `User { name: "Nick" }`. Otherwise a name is an `IdentifierReference`, and `Self` is
    /// kept as a `SelfType`, which the analyzer accepts only before a static method call.
    ///
    /// No statement yet starts with an expression followed by a block, such as Rust's
    /// `if a { ... }`, so a `{` after a name always starts a struct literal. When one is added,
    /// its condition must forbid struct literals, as Rust does.
    fn parse_name_or_struct_expression(&mut self) -> Option<NodeIndex> {
        let token = self.current_token;
        let is_self_type = token.kind == TokenKind::SelfType;
        self.advance()?;

        if self.current_token.kind != TokenKind::LeftBrace {
            let node = if is_self_type {
                Node::SelfType
            } else {
                Node::IdentifierReference
            };
            return Some(self.tree.add_node(node, token.span));
        }

        let node = if is_self_type {
            Node::SelfType
        } else {
            Node::TypeReference
        };
        let name = self.tree.add_node(node, token.span);
        self.parse_struct_expression(name)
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
        let value = self.parse_expression()?;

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
                let argument = parser.parse_expression()?;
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

        let expression = self.parse_expression()?;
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
}
