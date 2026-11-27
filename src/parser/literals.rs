use super::Parser;
use crate::ast::{Node, NodeIndex, StringInterpolation};
use crate::token::{Span, Token, TokenKind};

impl Parser<'_> {
    /// Parses the name a declaration introduces. `expected` describes it in the error reported
    /// when the name is missing, such as "a variable name".
    pub(super) fn parse_binding_identifier(&mut self, expected: &str) -> Option<NodeIndex> {
        self.parse_name(Node::BindingIdentifier, expected)
    }

    /// Parses a name that is looked up as a member of a struct, such as a field name.
    /// `expected` describes it as for [`Parser::parse_binding_identifier`].
    pub(super) fn parse_identifier_name(&mut self, expected: &str) -> Option<NodeIndex> {
        self.parse_name(Node::IdentifierName, expected)
    }

    /// Parses an identifier as `node`, a `BindingIdentifier` or an `IdentifierName`.
    fn parse_name(&mut self, node: Node, expected: &str) -> Option<NodeIndex> {
        let token = self.current_token;
        if token.kind != TokenKind::Identifier {
            if token.kind.is_keyword() {
                let message = format!(
                    "`{}` is a reserved keyword and cannot be used as a name",
                    token.text(self.tree.source())
                );
                self.report(token.span, message, Some("Choose a different name"));
            } else {
                self.report_expected(expected, None);
            }
            return None;
        }

        self.advance()?;
        Some(self.tree.add_node(node, token.span))
    }

    /// Parses a string literal with interpolations, from its [`TokenKind::StringHead`], as yuku
    /// parses a template literal. The lexer cannot tell the `)` closing an interpolation from
    /// any other, so it is rescanned as the start of the next segment once the interpolated
    /// expression ends.
    pub(super) fn parse_string_interpolation(&mut self) -> Option<NodeIndex> {
        let head = self.current_token;
        debug_assert_eq!(head.kind, TokenKind::StringHead);
        let mut end = head.span.end;

        let parts = self.with_scratch(|parser| {
            let segment = parser.add_string_segment(head);
            parser.scratch.push(segment);
            parser.advance()?;

            loop {
                let expression = parser.parse_delimited_expression()?;
                parser.scratch.push(expression);

                let right_paren = parser.current_token;
                if right_paren.kind != TokenKind::RightParen {
                    parser.report_expected(
                        "`)` to close the interpolation",
                        Some("An interpolation holds a single expression, such as `\\(a + b)`"),
                    );
                    return None;
                }
                let continuation = match parser
                    .lexer
                    .rescan_string_continuation(right_paren.span.start)
                {
                    Ok(token) => token,
                    Err(error) => {
                        parser.report_lexical_error(error);
                        return None;
                    }
                };
                let segment = parser.add_string_segment(continuation);
                parser.scratch.push(segment);
                end = continuation.span.end;

                // The continuation replaces the `)` it was rescanned from.
                parser.current_token = continuation;
                parser.advance()?;
                if continuation.kind == TokenKind::StringTail {
                    return Some(());
                }
            }
        })?;

        let span = Span {
            start: head.span.start,
            end,
        };
        let interpolation = StringInterpolation { parts };
        Some(
            self.tree
                .add_node(Node::StringInterpolation(interpolation), span),
        )
    }

    /// Adds the text of a string head, middle or tail as a segment, without its delimiters: the
    /// opening quote or `)` before it, and the `\(` or closing quote after it.
    fn add_string_segment(&mut self, token: Token) -> NodeIndex {
        let closing_length = match token.kind {
            TokenKind::StringHead | TokenKind::StringMiddle => 2,
            TokenKind::StringTail => 1,
            _ => unreachable!("not a string part: {token:?}"),
        };
        let span = Span {
            start: token.span.start + 1,
            end: token.span.end - closing_length,
        };
        self.tree.add_node(Node::StringSegment, span)
    }
}
