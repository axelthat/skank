/// Classification bits packed into a [`TokenKind`] discriminant above its ordinal byte and its
/// precedence, so a class test is a single bitwise AND instead of a match over every variant.
mod mask {
    /// The infix precedence of a token, zero for any token that cannot follow an operand, is
    /// stored in the bits from here up. See [`super::TokenKind::precedence`].
    pub const PRECEDENCE_SHIFT: u32 = 8;
    pub const PRECEDENCE_BITS: u32 = 0b11111;

    pub const IS_ASSIGNMENT_OPERATOR: u32 = 1 << 13;
    pub const IS_KEYWORD: u32 = 1 << 14;
}

/// The bits that give a token the binary operator precedence `level`.
const fn precedence(level: u8) -> u32 {
    (level as u32) << mask::PRECEDENCE_SHIFT
}

/// Binding strengths of operators, from loosest to tightest, ordered as in Rust.
pub mod precedence {
    /// Below every operator, so parsing at this precedence accepts any expression.
    pub const LOWEST: u8 = 0;
    /// `=` and the compound assignment operators, which are right-associative.
    pub const ASSIGNMENT: u8 = 1;
    /// `||`.
    pub const LOGICAL_OR: u8 = 2;
    /// `&&`.
    pub const LOGICAL_AND: u8 = 3;
    /// `==`, `!=`, `<`, `>`, `<=` and `>=`, which share one level as in Rust.
    pub const COMPARISON: u8 = 4;
    /// `|`.
    pub const BITWISE_OR: u8 = 5;
    /// `^`.
    pub const BITWISE_XOR: u8 = 6;
    /// `&`.
    pub const BITWISE_AND: u8 = 7;
    /// `+` and `-`.
    pub const ADDITIVE: u8 = 8;
    /// `*`, `/` and `%`.
    pub const MULTIPLICATIVE: u8 = 9;
    /// Prefix `-`, `!` and `~`, whose operand can only be another prefix expression or a
    /// primary one, followed by any calls.
    pub const UNARY: u8 = 10;
    /// The `(` of a call and the `.` of a member access, which bind more tightly than any
    /// operator.
    pub const CALL: u8 = 11;
}

// Every precedence must fit in the bits reserved for it, below the first flag bit.
const _: () = assert!(precedence::CALL as u32 <= mask::PRECEDENCE_BITS);
const _: () =
    assert!(mask::PRECEDENCE_BITS << mask::PRECEDENCE_SHIFT < mask::IS_ASSIGNMENT_OPERATOR);

/// The kind of a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TokenKind {
    // literals
    /// A number without a fractional part, such as `1`.
    IntegerLiteral = 1,
    /// A number with at least one digit on each side of its decimal point, such as `1.5`.
    FloatLiteral = 2,
    /// Text between double quotes, such as `"a\n"`. Its span covers the quotes, and its escapes
    /// are validated by the lexer but not decoded.
    StringLiteral = 3,
    /// The start of a string literal with interpolations, from the opening quote through the
    /// first `\(`, such as `"a \(` in `"a \(b) c"`.
    StringHead = 4,
    /// The text between two interpolations, from the `)` closing one through the `\(` opening
    /// the next, such as `) b \(` in `"a \(x) b \(y) c"`.
    StringMiddle = 5,
    /// The end of a string literal with interpolations, from the `)` closing the last one
    /// through the closing quote, such as `) c"` in `"a \(b) c"`.
    StringTail = 6,

    // identifiers
    /// A name such as `a`.
    Identifier = 7,

    // keywords
    Let = 8 | mask::IS_KEYWORD,
    Mut = 9 | mask::IS_KEYWORD,
    True = 10 | mask::IS_KEYWORD,
    False = 11 | mask::IS_KEYWORD,
    Fn = 12 | mask::IS_KEYWORD,
    Return = 13 | mask::IS_KEYWORD,
    Struct = 14 | mask::IS_KEYWORD,
    Impl = 15 | mask::IS_KEYWORD,
    /// `self`, the receiver of a method.
    SelfValue = 16 | mask::IS_KEYWORD,
    If = 17 | mask::IS_KEYWORD,
    Else = 18 | mask::IS_KEYWORD,
    While = 19 | mask::IS_KEYWORD,
    Do = 20 | mask::IS_KEYWORD,
    Break = 21 | mask::IS_KEYWORD,
    Continue = 22 | mask::IS_KEYWORD,

    // type keywords
    Float64 = 23 | mask::IS_KEYWORD,
    Bool = 24 | mask::IS_KEYWORD,
    String = 25 | mask::IS_KEYWORD,

    // operators
    /// `+`.
    Plus = 26 | precedence(precedence::ADDITIVE),
    /// `-`, which is also the prefix negation operator.
    Minus = 27 | precedence(precedence::ADDITIVE),
    /// `*`.
    Star = 28 | precedence(precedence::MULTIPLICATIVE),
    /// `/`.
    Slash = 29 | precedence(precedence::MULTIPLICATIVE),
    /// `%`.
    Percent = 30 | precedence(precedence::MULTIPLICATIVE),
    /// `==`.
    Equal = 31 | precedence(precedence::COMPARISON),
    /// `!=`.
    NotEqual = 32 | precedence(precedence::COMPARISON),
    /// `<`.
    LessThan = 33 | precedence(precedence::COMPARISON),
    /// `>`.
    GreaterThan = 34 | precedence(precedence::COMPARISON),
    /// `<=`.
    LessThanEqual = 35 | precedence(precedence::COMPARISON),
    /// `>=`.
    GreaterThanEqual = 36 | precedence(precedence::COMPARISON),
    /// `&&`.
    LogicalAnd = 37 | precedence(precedence::LOGICAL_AND),
    /// `||`.
    LogicalOr = 38 | precedence(precedence::LOGICAL_OR),
    /// `!`, which is only a prefix operator.
    LogicalNot = 39,
    /// `&`, the bitwise AND operator, which also comes before `self` or `mut self`.
    Ampersand = 40 | precedence(precedence::BITWISE_AND),
    /// `|`, the bitwise OR operator.
    Pipe = 41 | precedence(precedence::BITWISE_OR),
    /// `^`, the bitwise XOR operator.
    Caret = 42 | precedence(precedence::BITWISE_XOR),
    /// `~`, the bitwise NOT operator, which is only a prefix operator.
    Tilde = 43,

    // assignment operators
    /// `=`.
    Assign = 44 | mask::IS_ASSIGNMENT_OPERATOR | precedence(precedence::ASSIGNMENT),
    /// `+=`.
    PlusAssign = 45 | mask::IS_ASSIGNMENT_OPERATOR | precedence(precedence::ASSIGNMENT),
    /// `-=`.
    MinusAssign = 46 | mask::IS_ASSIGNMENT_OPERATOR | precedence(precedence::ASSIGNMENT),
    /// `*=`.
    StarAssign = 47 | mask::IS_ASSIGNMENT_OPERATOR | precedence(precedence::ASSIGNMENT),
    /// `/=`.
    SlashAssign = 48 | mask::IS_ASSIGNMENT_OPERATOR | precedence(precedence::ASSIGNMENT),
    /// `%=`.
    PercentAssign = 49 | mask::IS_ASSIGNMENT_OPERATOR | precedence(precedence::ASSIGNMENT),
    /// `&=`.
    AmpersandAssign = 50 | mask::IS_ASSIGNMENT_OPERATOR | precedence(precedence::ASSIGNMENT),
    /// `|=`.
    PipeAssign = 51 | mask::IS_ASSIGNMENT_OPERATOR | precedence(precedence::ASSIGNMENT),
    /// `^=`.
    CaretAssign = 52 | mask::IS_ASSIGNMENT_OPERATOR | precedence(precedence::ASSIGNMENT),

    // punctuation
    Colon = 53,
    Semicolon = 54,
    Comma = 55,
    /// `(`, which is also the infix operator of a call.
    LeftParen = 56 | precedence(precedence::CALL),
    RightParen = 57,
    LeftBrace = 58,
    RightBrace = 59,
    /// `->`, before the return type of a function.
    Arrow = 60,
    /// `.`, the infix operator of a member access, before the name of a field or method.
    Dot = 61 | precedence(precedence::CALL),

    /// The end of the source text.
    Eof = 62,
}

impl TokenKind {
    /// Whether the token is a reserved keyword, which can never be used as an identifier.
    pub const fn is_keyword(self) -> bool {
        (self as u32) & mask::IS_KEYWORD != 0
    }

    /// Whether the token is `=` or a compound assignment operator such as `+=`.
    pub const fn is_assignment_operator(self) -> bool {
        (self as u32) & mask::IS_ASSIGNMENT_OPERATOR != 0
    }

    /// The precedence of the token as an infix operator, that is a binary or assignment
    /// operator, the `(` of a call or the `.` of a member access, or zero when it is not one.
    pub const fn precedence(self) -> u8 {
        ((self as u32 >> mask::PRECEDENCE_SHIFT) & mask::PRECEDENCE_BITS) as u8
    }

    /// The fixed source text of this token kind, or `None` for kinds whose text varies.
    pub const fn lexeme(self) -> Option<&'static str> {
        match self {
            TokenKind::Let => Some("let"),
            TokenKind::Mut => Some("mut"),
            TokenKind::True => Some("true"),
            TokenKind::False => Some("false"),
            TokenKind::Fn => Some("fn"),
            TokenKind::Return => Some("return"),
            TokenKind::Struct => Some("struct"),
            TokenKind::Impl => Some("impl"),
            TokenKind::SelfValue => Some("self"),
            TokenKind::If => Some("if"),
            TokenKind::Else => Some("else"),
            TokenKind::While => Some("while"),
            TokenKind::Do => Some("do"),
            TokenKind::Break => Some("break"),
            TokenKind::Continue => Some("continue"),

            TokenKind::Float64 => Some("Float64"),
            TokenKind::Bool => Some("Bool"),
            TokenKind::String => Some("String"),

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
            TokenKind::Ampersand => Some("&"),
            TokenKind::Pipe => Some("|"),
            TokenKind::Caret => Some("^"),
            TokenKind::Tilde => Some("~"),

            TokenKind::Assign => Some("="),
            TokenKind::PlusAssign => Some("+="),
            TokenKind::MinusAssign => Some("-="),
            TokenKind::StarAssign => Some("*="),
            TokenKind::SlashAssign => Some("/="),
            TokenKind::PercentAssign => Some("%="),
            TokenKind::AmpersandAssign => Some("&="),
            TokenKind::PipeAssign => Some("|="),
            TokenKind::CaretAssign => Some("^="),
            TokenKind::Colon => Some(":"),
            TokenKind::Semicolon => Some(";"),
            TokenKind::Comma => Some(","),
            TokenKind::LeftParen => Some("("),
            TokenKind::RightParen => Some(")"),
            TokenKind::LeftBrace => Some("{"),
            TokenKind::RightBrace => Some("}"),
            TokenKind::Arrow => Some("->"),
            TokenKind::Dot => Some("."),

            TokenKind::IntegerLiteral
            | TokenKind::FloatLiteral
            | TokenKind::StringLiteral
            | TokenKind::StringHead
            | TokenKind::StringMiddle
            | TokenKind::StringTail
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
