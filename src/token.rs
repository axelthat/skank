/// Classification bits packed into a [`TokenKind`] discriminant above its ordinal byte, so a
/// class test is a single bitwise AND instead of a match over every variant.
struct Mask;

impl Mask {
    const IS_KEYWORD: u32 = 1 << 8;
}

/// The kind of a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TokenKind {
    // literals
    /// A number without a fractional part, such as `1`.
    IntegerLiteral = 1,
    /// A number with at least one digit on each side of its decimal point, such as `1.5`.
    FloatLiteral = 2,

    // identifiers
    /// A name such as `a`.
    Identifier = 3,

    // keywords
    Let = 4 | Mask::IS_KEYWORD,
    Mut = 5 | Mask::IS_KEYWORD,

    // type keywords
    Float64 = 6 | Mask::IS_KEYWORD,

    // punctuation
    Assign = 7,
    Colon = 8,
    Semicolon = 9,

    /// The end of the source text.
    Eof = 10,
}

impl TokenKind {
    /// Whether the token is a reserved keyword, which can never be used as an identifier.
    pub const fn is_keyword(self) -> bool {
        (self as u32) & Mask::IS_KEYWORD != 0
    }

    /// The fixed source text of this token kind, or `None` for kinds whose text varies.
    pub const fn lexeme(self) -> Option<&'static str> {
        match self {
            TokenKind::Let => Some("let"),
            TokenKind::Mut => Some("mut"),

            TokenKind::Float64 => Some("Float64"),

            TokenKind::Assign => Some("="),
            TokenKind::Colon => Some(":"),
            TokenKind::Semicolon => Some(";"),

            TokenKind::IntegerLiteral
            | TokenKind::FloatLiteral
            | TokenKind::Identifier
            | TokenKind::Eof => None,
        }
    }
}

/// A half-open byte range `start..end` into the source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

/// A token, which refers back to the source text through its span instead of owning its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub span: Span,
    pub kind: TokenKind,
}

impl Token {
    /// The source text this token covers.
    pub fn text(self, source: &str) -> &str {
        &source[self.span.start as usize..self.span.end as usize]
    }
}

// Tokens are copied by value on every advance, so they must stay dense.
const _: () = assert!(size_of::<Token>() == 12);
