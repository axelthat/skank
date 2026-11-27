use super::{Context, Parser};
use crate::ast::{
    FormalParameter, FormalParameters, FunctionBody, FunctionDeclaration, Node, NodeIndex,
};
use crate::token::{Span, TokenKind};

impl Parser<'_> {
    /// Parses `fn name(params) [-> Type] { body }`.
    pub(super) fn parse_function_declaration(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Fn);
        let start = self.current_token.span.start;
        self.advance()?;

        let name = self.parse_binding_identifier("a function name")?;
        let params = self.parse_formal_parameters()?;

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

    /// Parses `(name: Type, ...)`. A trailing comma is allowed.
    fn parse_formal_parameters(&mut self) -> Option<NodeIndex> {
        let start = self
            .expect(
                TokenKind::LeftParen,
                "`(` to start the parameter list",
                Some("A function without parameters still needs `()`, such as `fn main()`"),
            )?
            .span
            .start;

        let items = self.with_scratch(|parser| {
            while !matches!(
                parser.current_token.kind,
                TokenKind::RightParen | TokenKind::Eof
            ) {
                let parameter = parser.parse_formal_parameter()?;
                parser.scratch.push(parameter);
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
        Some(
            self.tree
                .add_node(Node::FormalParameters(FormalParameters { items }), span),
        )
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

        let end = self.current_token.span.end;
        // A lexical error right after the `}` belongs to whatever follows the function, so it
        // is reported without losing the function, which is complete.
        if self.advance().is_none() {
            self.skip_token();
        }

        let span = Span { start, end };
        Some(
            self.tree
                .add_node(Node::FunctionBody(FunctionBody { body }), span),
        )
    }
}
