use super::{AMPERSAND_HELP, Context, Parser};
use crate::ast::{
    FormalParameter, FormalParameters, FunctionBody, FunctionDeclaration, Node, NodeIndex,
    SelfParameter,
};
use crate::token::{Span, TokenKind};

impl Parser<'_> {
    /// Parses `fn name(params) [-> Type] { body }`. In an `impl` block, it is a method, whose
    /// name is a member of its struct, and which may take `self`.
    pub(super) fn parse_function_declaration(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Fn);
        let start = self.current_token.span.start;
        self.advance()?;

        let is_method = self.context.contains(Context::IN_IMPL);
        let name = if is_method {
            self.parse_identifier_name("a method name")?
        } else {
            self.parse_binding_identifier("a function name")?
        };
        let params = self.parse_formal_parameters(is_method)?;

        let mut return_type = NodeIndex::NULL;
        match self.current_token.kind {
            TokenKind::Arrow => {
                self.advance()?;
                return_type = self.parse_type()?;
            }
            TokenKind::LeftBrace => {}
            _ => {
                self.report_expected(
                    "`->` or `{` after the parameter list",
                    Some("Declare a return type, such as `-> Float64`, or start the body with `{`"),
                );
                return None;
            }
        }

        let body = self.with_context(Context::IN_FUNCTION, Self::parse_function_body)?;

        let declaration = FunctionDeclaration {
            name,
            params,
            return_type,
            body,
        };
        let span = Span {
            start,
            end: self.tree.span(body).end,
        };
        Some(
            self.tree
                .add_node(Node::FunctionDeclaration(declaration), span),
        )
    }

    /// Parses `([self,] name: Type, ...)`. A trailing comma is allowed. Only a method may take
    /// `self`, and only first, but it is parsed wherever it appears, so that it is reported
    /// as misplaced rather than as a missing parameter name.
    fn parse_formal_parameters(&mut self, is_method: bool) -> Option<NodeIndex> {
        let start = self
            .expect(
                TokenKind::LeftParen,
                "`(` to start the parameter list",
                Some("A function without parameters still needs `()`, such as `fn main()`"),
            )?
            .span
            .start;

        let mut receiver = NodeIndex::NULL;
        let items = self.with_scratch(|parser| {
            let mut first = true;
            while !matches!(
                parser.current_token.kind,
                TokenKind::RightParen | TokenKind::Eof
            ) {
                if matches!(
                    parser.current_token.kind,
                    TokenKind::Ampersand | TokenKind::Mut | TokenKind::SelfValue
                ) {
                    let parameter = parser.parse_self_parameter()?;
                    if !is_method {
                        parser.report(
                            parser.tree.span(parameter),
                            "Only a method can take `self`".to_owned(),
                            Some(
                                "Declare the function in an impl block, or remove the `self` \
                                 parameter",
                            ),
                        );
                    } else if !first {
                        parser.report(
                            parser.tree.span(parameter),
                            "`self` can only be the first parameter".to_owned(),
                            Some("Move `self` to the start of the parameter list"),
                        );
                    } else {
                        receiver = parameter;
                    }
                } else {
                    let parameter = parser.parse_formal_parameter()?;
                    parser.scratch.push(parameter);
                }
                first = false;
                if parser.current_token.kind != TokenKind::Comma {
                    break;
                }
                parser.advance()?;
            }
            Some(())
        })?;

        if self.current_token.kind != TokenKind::RightParen {
            self.report_expected("`,` or `)` in the parameter list", None);
            return None;
        }
        let end = self.current_token.span.end;
        self.advance()?;

        let span = Span { start, end };
        let params = FormalParameters { receiver, items };
        Some(self.tree.add_node(Node::FormalParameters(params), span))
    }

    /// Parses `self`, `mut self`, `&self` or `&mut self`.
    fn parse_self_parameter(&mut self) -> Option<NodeIndex> {
        let start = self.current_token.span.start;

        let reference = self.current_token.kind == TokenKind::Ampersand;
        if reference {
            self.advance()?;
        }
        let mutable = self.current_token.kind == TokenKind::Mut;
        if mutable {
            self.advance()?;
        }
        let (expected, help) = match (reference, mutable) {
            (true, false) => ("`self` after `&`", AMPERSAND_HELP),
            (true, true) => ("`self` after `&mut`", AMPERSAND_HELP),
            (false, _) => (
                "`self` after `mut`",
                "Parameters are immutable, and only `self` can be `mut`, as in `mut self`",
            ),
        };
        let token = self.expect(TokenKind::SelfValue, expected, Some(help))?;

        let span = Span {
            start,
            end: token.span.end,
        };
        let parameter = SelfParameter { reference, mutable };
        Some(self.tree.add_node(Node::SelfParameter(parameter), span))
    }

    /// Parses `name: Type`. Unlike a variable, a parameter has no initializer to infer its type
    /// from, so the type is required.
    fn parse_formal_parameter(&mut self) -> Option<NodeIndex> {
        let binding = self.parse_binding_identifier("a parameter name")?;

        self.expect(
            TokenKind::Colon,
            "`:` after the parameter name",
            Some("Give the parameter a type, such as `a: Float64`"),
        )?;
        let type_annotation = self.parse_type()?;

        let span = Span {
            start: self.tree.span(binding).start,
            end: self.tree.span(type_annotation).end,
        };
        let parameter = FormalParameter {
            binding,
            type_annotation,
        };
        Some(self.tree.add_node(Node::FormalParameter(parameter), span))
    }

    /// Parses `{ statements }`. A failed statement is reported and skipped, see
    /// [`Parser::recover`], so one mistake does not hide the rest of the body.
    fn parse_function_body(&mut self) -> Option<NodeIndex> {
        let start = self
            .expect(TokenKind::LeftBrace, "`{` to start the function body", None)?
            .span
            .start;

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
                parser.report_expected("`}` to close the function body", None);
                return None;
            }
            Some(())
        })?;

        let end = self.close_declaration();

        let span = Span { start, end };
        Some(
            self.tree
                .add_node(Node::FunctionBody(FunctionBody { body }), span),
        )
    }
}
