use super::{Context, Parser};
use crate::ast::{FieldDeclaration, ImplDeclaration, Node, NodeIndex, StructDeclaration};
use crate::token::{Span, TokenKind};

impl Parser<'_> {
    /// Parses `struct Name { field: Type, ... }`. A trailing comma is allowed.
    pub(super) fn parse_struct_declaration(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Struct);
        let start = self.current_token.span.start;
        self.advance()?;

        let name = self.parse_binding_identifier("a struct name")?;
        self.expect(
            TokenKind::LeftBrace,
            "`{` to start the struct fields",
            Some("Declare the fields in braces, such as `struct User { name: String }`"),
        )?;

        let fields = self.with_scratch(|parser| {
            while !matches!(
                parser.current_token.kind,
                TokenKind::RightBrace | TokenKind::Eof
            ) {
                let field = parser.parse_field_declaration()?;
                parser.scratch.push(field);
                if parser.current_token.kind != TokenKind::Comma {
                    break;
                }
                parser.advance()?;
            }
            Some(())
        })?;

        if self.current_token.kind != TokenKind::RightBrace {
            self.report_expected("`,` or `}` in the struct fields", None);
            return None;
        }
        let end = self.close_declaration();

        let span = Span { start, end };
        let declaration = StructDeclaration { name, fields };
        Some(
            self.tree
                .add_node(Node::StructDeclaration(declaration), span),
        )
    }

    /// Parses `name: Type`. A field has no default value, so the type is required.
    fn parse_field_declaration(&mut self) -> Option<NodeIndex> {
        let name = self.parse_identifier_name("a field name")?;

        self.expect(
            TokenKind::Colon,
            "`:` after the field name",
            Some("Give the field a type, such as `age: Float64`"),
        )?;
        let type_annotation = self.parse_type()?;

        let span = Span {
            start: self.tree.span(name).start,
            end: self.tree.span(type_annotation).end,
        };
        let field = FieldDeclaration {
            name,
            type_annotation,
        };
        Some(self.tree.add_node(Node::FieldDeclaration(field), span))
    }

    /// Parses `impl Name { fn ... }`, whose body holds only functions. A failed method is
    /// reported and skipped, see [`Parser::recover`], so one mistake does not hide the others.
    pub(super) fn parse_impl_declaration(&mut self) -> Option<NodeIndex> {
        debug_assert_eq!(self.current_token.kind, TokenKind::Impl);
        let start = self.current_token.span.start;
        self.advance()?;

        let target = match self.current_token.kind {
            TokenKind::Identifier => {
                let token = self.current_token;
                self.advance()?;
                self.tree.add_node(Node::TypeReference, token.span)
            }
            _ => {
                self.report_expected(
                    "the name of a struct after `impl`",
                    Some("Name the struct the methods are for, such as `impl User {}`"),
                );
                return None;
            }
        };
        self.expect(TokenKind::LeftBrace, "`{` to start the impl block", None)?;

        let methods = self.with_context(Context::IN_IMPL, |parser| {
            parser.with_scratch(|parser| {
                while !matches!(
                    parser.current_token.kind,
                    TokenKind::RightBrace | TokenKind::Eof
                ) {
                    if parser.current_token.kind != TokenKind::Fn {
                        parser.report_expected(
                            "a method declaration",
                            Some("Only functions can be declared in an impl block"),
                        );
                        parser.recover(Some(TokenKind::RightBrace));
                        continue;
                    }
                    match parser.parse_function_declaration() {
                        Some(method) => parser.scratch.push(method),
                        None => parser.recover(Some(TokenKind::RightBrace)),
                    }
                }
                if parser.current_token.kind == TokenKind::Eof {
                    parser.report_expected("`}` to close the impl block", None);
                    return None;
                }
                Some(())
            })
        })?;
        let end = self.close_declaration();

        let span = Span { start, end };
        let declaration = ImplDeclaration { target, methods };
        Some(self.tree.add_node(Node::ImplDeclaration(declaration), span))
    }
}
