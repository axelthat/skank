/// Classification bits packed into a [`TokenKind`] discriminant above its ordinal byte, so a
/// class test is a single bitwise AND instead of a match over every variant.
struct Mask;

impl Mask {
    const IS_KEYWORD: u32 = 1 << 8;
    /// The binary operator precedence of a token, zero for any token that is not a binary
    /// operator, is stored in the bits from here up. See [`TokenKind::precedence`].
    const PRECEDENCE_SHIFT: u32 = 9;
    const PRECEDENCE_BITS: u32 = 0b1111;
    const IS_ASSIGNMENT_OPERATOR: u32 = 1 << 13;

    /// The bits that give a token the binary operator precedence `level`.
    const fn precedence(level: u8) -> u32 {
        (level as u32) << Mask::PRECEDENCE_SHIFT
    }
}

/// Binding strengths of operators, from loosest to tightest, ordered as in Rust.
pub struct Precedence;

impl Precedence {
    /// Below every operator, so parsing at this precedence accepts any expression.
    pub const LOWEST: u8 = 0;
    /// `||`.
    pub const LOGICAL_OR: u8 = 1;
    /// `&&`.
    pub const LOGICAL_AND: u8 = 2;
    /// `==`, `!=`, `<`, `>`, `<=` and `>=`, which share one level as in Rust.
    pub const COMPARISON: u8 = 3;
    /// `+` and `-`.
    pub const ADDITIVE: u8 = 4;
    /// `*`, `/` and `%`.
    pub const MULTIPLICATIVE: u8 = 5;
    /// Prefix `-` and `!`, whose operand can only be another prefix expression or a primary
    /// one.
    pub const UNARY: u8 = 6;
}

// Every precedence must fit in the bits reserved for it, below the next mask bit.
const _: () = assert!(Precedence::UNARY as u32 <= Mask::PRECEDENCE_BITS);
const _: () =
    assert!(Mask::PRECEDENCE_BITS << Mask::PRECEDENCE_SHIFT < Mask::IS_ASSIGNMENT_OPERATOR);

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
    True = 6 | Mask::IS_KEYWORD,
    False = 7 | Mask::IS_KEYWORD,

    // type keywords
    Float64 = 8 | Mask::IS_KEYWORD,
    Bool = 9 | Mask::IS_KEYWORD,

    // operators
    /// `+`.
    Plus = 10 | Mask::precedence(Precedence::ADDITIVE),
    /// `-`, which is also the prefix negation operator.
    Minus = 11 | Mask::precedence(Precedence::ADDITIVE),
    /// `*`.
    Star = 12 | Mask::precedence(Precedence::MULTIPLICATIVE),
    /// `/`.
    Slash = 13 | Mask::precedence(Precedence::MULTIPLICATIVE),
    /// `%`.
    Percent = 14 | Mask::precedence(Precedence::MULTIPLICATIVE),
    /// `==`.
    Equal = 15 | Mask::precedence(Precedence::COMPARISON),
    /// `!=`.
    NotEqual = 16 | Mask::precedence(Precedence::COMPARISON),
    /// `<`.
    LessThan = 17 | Mask::precedence(Precedence::COMPARISON),
    /// `>`.
    GreaterThan = 18 | Mask::precedence(Precedence::COMPARISON),
    /// `<=`.
    LessThanEqual = 19 | Mask::precedence(Precedence::COMPARISON),
    /// `>=`.
    GreaterThanEqual = 20 | Mask::precedence(Precedence::COMPARISON),
    /// `&&`.
    LogicalAnd = 21 | Mask::precedence(Precedence::LOGICAL_AND),
    /// `||`.
    LogicalOr = 22 | Mask::precedence(Precedence::LOGICAL_OR),
    /// `!`, which is only a prefix operator.
    LogicalNot = 23,

    // assignment operators
    /// `=`.
    Assign = 24 | Mask::IS_ASSIGNMENT_OPERATOR,
    /// `+=`.
    PlusAssign = 25 | Mask::IS_ASSIGNMENT_OPERATOR,
    /// `-=`.
    MinusAssign = 26 | Mask::IS_ASSIGNMENT_OPERATOR,
    /// `*=`.
    StarAssign = 27 | Mask::IS_ASSIGNMENT_OPERATOR,
    /// `/=`.
    SlashAssign = 28 | Mask::IS_ASSIGNMENT_OPERATOR,
    /// `%=`.
    PercentAssign = 29 | Mask::IS_ASSIGNMENT_OPERATOR,

    // punctuation
    Colon = 30,
    Semicolon = 31,
    LeftParen = 32,
    RightParen = 33,

    /// The end of the source text.
    Eof = 34,
}

impl TokenKind {
    /// Whether the token is a reserved keyword, which can never be used as an identifier.
    pub const fn is_keyword(self) -> bool {
        (self as u32) & Mask::IS_KEYWORD != 0
    }

    /// Whether the token is `=` or a compound assignment operator such as `+=`.
    pub const fn is_assignment_operator(self) -> bool {
        (self as u32) & Mask::IS_ASSIGNMENT_OPERATOR != 0
    }

    /// The precedence of the token as a binary operator, or zero when it is not one.
    pub const fn precedence(self) -> u8 {
        ((self as u32 >> Mask::PRECEDENCE_SHIFT) & Mask::PRECEDENCE_BITS) as u8
    }

    /// The fixed source text of this token kind, or `None` for kinds whose text varies.
    pub const fn lexeme(self) -> Option<&'static str> {
        match self {
            TokenKind::Let => Some("let"),
            TokenKind::Mut => Some("mut"),
            TokenKind::True => Some("true"),
            TokenKind::False => Some("false"),

            TokenKind::Float64 => Some("Float64"),
            TokenKind::Bool => Some("Bool"),

            TokenKind::Plus => Some("+"),
            TokenKind::Minus => Some("-"),
            TokenKind::Star => Some("*"),
            TokenKind::Slash => Some("/"),
            TokenKind::Percent => Some("%"),
            TokenKind::Equal => Some("=="),
            TokenKind::NotEqual => Some("!="),
            TokenKind::LessThan => Some("<"),
            TokenKind::GreaterThan => Some(">"),
            TokenKind::LessThanEqual => Some("<="),
            TokenKind::GreaterThanEqual => Some(">="),
            TokenKind::LogicalAnd => Some("&&"),
            TokenKind::LogicalOr => Some("||"),
            TokenKind::LogicalNot => Some("!"),

            TokenKind::Assign => Some("="),
            TokenKind::PlusAssign => Some("+="),
            TokenKind::MinusAssign => Some("-="),
            TokenKind::StarAssign => Some("*="),
            TokenKind::SlashAssign => Some("/="),
            TokenKind::PercentAssign => Some("%="),
            TokenKind::Colon => Some(":"),
            TokenKind::Semicolon => Some(";"),
            TokenKind::LeftParen => Some("("),
            TokenKind::RightParen => Some(")"),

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
