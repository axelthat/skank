use crate::keyword;
use crate::token::{Span, Token, TokenKind};

/// Turns source text into tokens on demand, one token per call to [`Lexer::next_token`].
pub struct Lexer<'source> {
    source: &'source [u8],
    cursor: u32,
}

/// A malformed piece of source text, located by the span of the offending text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LexicalError {
    pub kind: LexicalErrorKind,
    pub span: Span,
}

/// The kind of a [`LexicalError`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LexicalErrorKind {
    /// A character that starts no token, such as `@` or `é`.
    UnexpectedCharacter,
    /// A float literal with no digit before its decimal point, such as `.5`.
    MissingIntegerDigits,
    /// A float literal with no digit after its decimal point, such as `1.`.
    MissingFractionDigits,
    /// A numeric literal with a zero before its first significant digit, such as `01`.
    LeadingZero,
    /// A numeric literal directly followed by an identifier character, such as `1a`.
    IdentifierAfterNumericLiteral,
    /// An identifier containing the reserved word, such as `mySkank`.
    ReservedWord,
    /// A string literal with no closing quote before the end of its line or of the file.
    UnterminatedString,
    /// A backslash in a string literal that starts neither an escape sequence nor an
    /// interpolation, such as `\q`.
    InvalidEscape,
    /// A `\u` escape not followed by 1 to 8 hexadecimal digits in braces, such as `\u41`.
    MalformedUnicodeEscape,
    /// A `\u{...}` escape whose value is above `10FFFF` or a surrogate, such as `\u{D800}`.
    InvalidUnicodeScalar,
    /// A raw ASCII control character in a string literal, tab included, which Swift rejects.
    ControlCharacterInString,
}

impl LexicalErrorKind {
    /// A short description of the error.
    pub const fn message(self) -> &'static str {
        match self {
            LexicalErrorKind::UnexpectedCharacter => "Unexpected character",
            LexicalErrorKind::MissingIntegerDigits => {
                "Float literal must have a digit before the decimal point"
            }
            LexicalErrorKind::MissingFractionDigits => {
                "Float literal must have a digit after the decimal point"
            }
            LexicalErrorKind::LeadingZero => "Numeric literal cannot have leading zeros",
            LexicalErrorKind::IdentifierAfterNumericLiteral => {
                "Identifier cannot immediately follow a numeric literal"
            }
            LexicalErrorKind::ReservedWord => "Identifier cannot contain the reserved word `skank`",
            LexicalErrorKind::UnterminatedString => "Unterminated string literal",
            LexicalErrorKind::InvalidEscape => "Invalid escape sequence in string literal",
            LexicalErrorKind::MalformedUnicodeEscape => "Malformed Unicode escape sequence",
            LexicalErrorKind::InvalidUnicodeScalar => {
                "Unicode escape sequence is not a valid Unicode scalar value"
            }
            LexicalErrorKind::ControlCharacterInString => {
                "String literal cannot contain a control character"
            }
        }
    }

    /// A suggestion for how to fix the error.
    pub const fn help(self) -> &'static str {
        match self {
            LexicalErrorKind::UnexpectedCharacter => "Remove this character",
            LexicalErrorKind::MissingIntegerDigits => {
                "Add a digit before the decimal point, such as `0.5`"
            }
            LexicalErrorKind::MissingFractionDigits => {
                "Add a digit after the decimal point, such as `1.0`"
            }
            LexicalErrorKind::LeadingZero => "Remove the leading zeros",
            LexicalErrorKind::IdentifierAfterNumericLiteral => {
                "Add a space between the number and the identifier"
            }
            LexicalErrorKind::ReservedWord => {
                "Choose a name that does not contain `skank` in any letter case"
            }
            LexicalErrorKind::UnterminatedString => "Add a closing `\"` before the end of the line",
            LexicalErrorKind::InvalidEscape => {
                "Use `\\n`, `\\r`, `\\t`, `\\\"`, `\\\\`, `\\u{...}` or `\\(...)`"
            }
            LexicalErrorKind::MalformedUnicodeEscape => {
                "Write 1 to 8 hexadecimal digits between braces, such as `\\u{1F600}`"
            }
            LexicalErrorKind::InvalidUnicodeScalar => {
                "Use a value up to `10FFFF` outside the surrogates `D800` to `DFFF`"
            }
            LexicalErrorKind::ControlCharacterInString => {
                "Write it as an escape sequence, such as `\\t` or `\\u{7}`"
            }
        }
    }
}

impl<'source> Lexer<'source> {
    pub fn new(source: &'source str) -> Lexer<'source> {
        // Spans store u32 offsets.
        assert!(source.len() <= u32::MAX as usize);

        Lexer {
            source: source.as_bytes(),
            cursor: 0,
        }
    }

    /// Where the next token will be scanned from, to return to with [`Lexer::rewind`] after
    /// looking ahead.
    pub fn cursor(&self) -> u32 {
        self.cursor
    }

    /// Moves back to `cursor`, taken from [`Lexer::cursor`], so the tokens scanned since then
    /// are scanned again. The cursor is the lexer's only state, so this undoes the scans.
    pub fn rewind(&mut self, cursor: u32) {
        debug_assert!(cursor <= self.cursor);
        self.cursor = cursor;
    }

    /// Scans the next token. Once the source is exhausted, every call returns an
    /// [`TokenKind::Eof`] token.
    pub fn next_token(&mut self) -> Result<Token, LexicalError> {
        self.skip_trivia();

        let start = self.cursor;
        let Some(&byte) = self.source.get(start as usize) else {
            return Ok(self.token(TokenKind::Eof, start));
        };

        if IDENTIFIER_START[byte as usize] {
            return self.scan_identifier_or_keyword();
        }
        match byte {
            b'0'..=b'9' => self.scan_number(),
            b'"' => self.scan_string(),
            b'+' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::PlusAssign, 2),
                _ => self.scan_punctuation(TokenKind::Plus, 1),
            }),
            b'-' => Ok(match self.peek(1) {
                b'>' => self.scan_punctuation(TokenKind::Arrow, 2),
                b'=' => self.scan_punctuation(TokenKind::MinusAssign, 2),
                _ => self.scan_punctuation(TokenKind::Minus, 1),
            }),
            b'*' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::StarAssign, 2),
                _ => self.scan_punctuation(TokenKind::Star, 1),
            }),
            // skip_trivia has already consumed `//`, so this is a slash or `/=`
            b'/' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::SlashAssign, 2),
                _ => self.scan_punctuation(TokenKind::Slash, 1),
            }),
            b'%' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::PercentAssign, 2),
                _ => self.scan_punctuation(TokenKind::Percent, 1),
            }),
            b'=' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::Equal, 2),
                b'>' => self.scan_punctuation(TokenKind::FatArrow, 2),
                _ => self.scan_punctuation(TokenKind::Assign, 1),
            }),
            b'!' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::NotEqual, 2),
                _ => self.scan_punctuation(TokenKind::LogicalNot, 1),
            }),
            b'&' => Ok(match self.peek(1) {
                b'&' => self.scan_punctuation(TokenKind::LogicalAnd, 2),
                b'=' => self.scan_punctuation(TokenKind::AmpersandAssign, 2),
                _ => self.scan_punctuation(TokenKind::Ampersand, 1),
            }),
            b'|' => Ok(match self.peek(1) {
                b'|' => self.scan_punctuation(TokenKind::LogicalOr, 2),
                b'=' => self.scan_punctuation(TokenKind::PipeAssign, 2),
                _ => self.scan_punctuation(TokenKind::Pipe, 1),
            }),
            b'^' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::CaretAssign, 2),
                _ => self.scan_punctuation(TokenKind::Caret, 1),
            }),
            b'~' => Ok(self.scan_punctuation(TokenKind::Tilde, 1)),
            b'<' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::LessThanEqual, 2),
                _ => self.scan_punctuation(TokenKind::LessThan, 1),
            }),
            b'>' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::GreaterThanEqual, 2),
                _ => self.scan_punctuation(TokenKind::GreaterThan, 1),
            }),
            b':' => Ok(self.scan_punctuation(TokenKind::Colon, 1)),
            b';' => Ok(self.scan_punctuation(TokenKind::Semicolon, 1)),
            b',' => Ok(self.scan_punctuation(TokenKind::Comma, 1)),
            b'(' => Ok(self.scan_punctuation(TokenKind::LeftParen, 1)),
            b')' => Ok(self.scan_punctuation(TokenKind::RightParen, 1)),
            b'{' => Ok(self.scan_punctuation(TokenKind::LeftBrace, 1)),
            b'}' => Ok(self.scan_punctuation(TokenKind::RightBrace, 1)),
            b'.' => self.scan_dot(),
            _ => Err(self.scan_unexpected_character()),
        }
    }

    fn scan_identifier_or_keyword(&mut self) -> Result<Token, LexicalError> {
        let start = self.cursor;
        self.cursor += 1;
        while IDENTIFIER_CONTINUE[self.peek(0) as usize] {
            self.cursor += 1;
        }

        let word = &self.source[start as usize..self.cursor as usize];
        if word == b"_" {
            return Ok(self.token(TokenKind::Underscore, start));
        }
        let kind = keyword::lookup(word);
        // No keyword contains the reserved word, which the keyword table asserts.
        if kind == TokenKind::Identifier && keyword::contains_reserved_word(word) {
            std::hint::cold_path();
            return Err(self.error(LexicalErrorKind::ReservedWord, start));
        }
        Ok(self.token(kind, start))
    }

    fn scan_number(&mut self) -> Result<Token, LexicalError> {
        let start = self.cursor;
        let starts_with_zero = self.source[start as usize] == b'0';
        self.skip_digits();
        if starts_with_zero && self.cursor - start > 1 {
            return Err(self.error(LexicalErrorKind::LeadingZero, start));
        }

        let mut kind = TokenKind::IntegerLiteral;
        if self.peek(0) == b'.' {
            self.cursor += 1;
            if !self.peek(0).is_ascii_digit() {
                return Err(self.error(LexicalErrorKind::MissingFractionDigits, start));
            }
            self.skip_digits();
            kind = TokenKind::FloatLiteral;
        }

        // Digits are identifier characters too, but skip_digits has consumed all of them.
        if IDENTIFIER_CONTINUE[self.peek(0) as usize] {
            let identifier_start = self.cursor;
            self.cursor += 1;
            return Err(self.error(
                LexicalErrorKind::IdentifierAfterNumericLiteral,
                identifier_start,
            ));
        }

        Ok(self.token(kind, start))
    }

    /// Scans a string literal from its opening quote: a [`TokenKind::StringLiteral`] up to the
    /// closing quote, or a [`TokenKind::StringHead`] up to the first `\(`.
    fn scan_string(&mut self) -> Result<Token, LexicalError> {
        let start = self.cursor;
        self.cursor += 1;
        self.scan_string_part(start, TokenKind::StringLiteral, TokenKind::StringHead)
    }

    /// Scans the part of a string literal that follows an interpolation, from the `)` that
    /// closes it: a [`TokenKind::StringTail`] up to the closing quote, or a
    /// [`TokenKind::StringMiddle`] up to the next `\(`.
    ///
    /// The lexer cannot tell this `)` from one that closes a parenthesized expression, so the
    /// parser calls this when the interpolated expression ends, as yuku does for template
    /// literals. The `)` was already scanned as a [`TokenKind::RightParen`], so the cursor is
    /// moved back to it.
    pub fn rescan_string_continuation(
        &mut self,
        right_paren_start: u32,
    ) -> Result<Token, LexicalError> {
        debug_assert_eq!(self.source[right_paren_start as usize], b')');
        self.cursor = right_paren_start + 1;
        self.scan_string_part(
            right_paren_start,
            TokenKind::StringTail,
            TokenKind::StringMiddle,
        )
    }

    /// Scans string text from the cursor, for a token that starts at `start`. The token is of
    /// kind `closed` when the text ends at the closing quote, and of kind `interpolated` when it
    /// ends at a `\(`. Escapes are validated but not decoded, so the token is only a span.
    ///
    /// After a malformed escape or character the scan goes on to the closing quote, so the rest
    /// of the literal is not lexed as code, and the first such error is returned with its own
    /// span. A `\(` no longer ends the text then, because the literal is abandoned anyway. A
    /// missing closing quote outranks the error, because it is the actual cause then.
    fn scan_string_part(
        &mut self,
        start: u32,
        closed: TokenKind,
        interpolated: TokenKind,
    ) -> Result<Token, LexicalError> {
        let mut first_error: Option<LexicalError> = None;

        loop {
            while STRING_PLAIN[self.peek(0) as usize] {
                self.cursor += 1;
            }
            // peek returns zero at the end of the source, so a NUL byte may be the end too
            let Some(&byte) = self.source.get(self.cursor as usize) else {
                break;
            };
            match byte {
                b'"' => {
                    self.cursor += 1;
                    return match first_error {
                        Some(error) => Err(error),
                        None => Ok(self.token(closed, start)),
                    };
                }
                b'\\' if self.peek(1) == b'(' && first_error.is_none() => {
                    self.cursor += 2;
                    return Ok(self.token(interpolated, start));
                }
                b'\n' | b'\r' => break,
                b'\\' => {
                    if let Err(error) = self.scan_escape() {
                        first_error.get_or_insert(error);
                    }
                }
                // STRING_PLAIN leaves only control characters for this arm
                _ => {
                    let error_start = self.cursor;
                    self.cursor += 1;
                    let error = self.error(LexicalErrorKind::ControlCharacterInString, error_start);
                    first_error.get_or_insert(error);
                }
            }
        }

        std::hint::cold_path();
        Err(self.error(LexicalErrorKind::UnterminatedString, start))
    }

    /// Scans the escape sequence at the cursor, which is on its backslash, and moves past it
    /// even when it is malformed.
    fn scan_escape(&mut self) -> Result<(), LexicalError> {
        let start = self.cursor;
        self.cursor += 1;
        match self.source.get(self.cursor as usize) {
            // `(` only reaches here after an earlier error, see scan_string_part
            Some(b'n' | b'r' | b't' | b'"' | b'\\' | b'(') => {
                self.cursor += 1;
                Ok(())
            }
            Some(b'u') => {
                self.cursor += 1;
                self.scan_unicode_escape(start)
            }
            // A line break or the end of the source leaves the literal unterminated, which
            // scan_string reports instead.
            None | Some(b'\n' | b'\r') => Ok(()),
            Some(&lead) => {
                self.cursor += utf8_width(lead);
                Err(self.error(LexicalErrorKind::InvalidEscape, start))
            }
        }
    }

    /// Scans the `{...}` of a `\u{...}` escape, which must hold 1 to 8 hexadecimal digits that
    /// spell a Unicode scalar value, as in Swift. `start` is the escape's backslash, and the
    /// cursor is past its `u`.
    fn scan_unicode_escape(&mut self, start: u32) -> Result<(), LexicalError> {
        if self.peek(0) != b'{' {
            return Err(self.error(LexicalErrorKind::MalformedUnicodeEscape, start));
        }
        self.cursor += 1;

        let digits_start = self.cursor;
        let mut value: u32 = 0;
        while let Some(digit) = (self.peek(0) as char).to_digit(16) {
            // Past eight digits the escape is malformed anyway, so losing high bits is harmless.
            value = (value << 4) | digit;
            self.cursor += 1;
        }
        let digit_count = self.cursor - digits_start;

        if self.peek(0) != b'}' {
            return Err(self.error(LexicalErrorKind::MalformedUnicodeEscape, start));
        }
        self.cursor += 1;
        if digit_count == 0 || digit_count > 8 {
            return Err(self.error(LexicalErrorKind::MalformedUnicodeEscape, start));
        }
        if char::from_u32(value).is_none() {
            return Err(self.error(LexicalErrorKind::InvalidUnicodeScalar, start));
        }
        Ok(())
    }

    /// A token of `kind` covering the `length` bytes at the cursor, which must spell its
    /// fixed text.
    fn scan_punctuation(&mut self, kind: TokenKind, length: u32) -> Token {
        let start = self.cursor;
        debug_assert_eq!(
            kind.lexeme().map(str::as_bytes),
            self.source.get(start as usize..(start + length) as usize)
        );

        self.cursor += length;
        self.token(kind, start)
    }

    /// Scans a [`TokenKind::Dot`]. A dot followed by a digit, such as `.5`, is a float literal
    /// without an integer part rather than a member access, because no name starts with a
    /// digit, so it gets a more helpful error.
    fn scan_dot(&mut self) -> Result<Token, LexicalError> {
        if !self.peek(1).is_ascii_digit() {
            return Ok(self.scan_punctuation(TokenKind::Dot, 1));
        }

        let start = self.cursor;
        self.cursor += 1;
        self.skip_digits();
        Err(self.error(LexicalErrorKind::MissingIntegerDigits, start))
    }

    #[cold]
    fn scan_unexpected_character(&mut self) -> LexicalError {
        let start = self.cursor;
        let lead = self.source[start as usize];
        debug_assert!(
            !(0x80..0xC0).contains(&lead),
            "cursor inside a UTF-8 sequence"
        );

        self.cursor += utf8_width(lead);
        self.error(LexicalErrorKind::UnexpectedCharacter, start)
    }

    fn skip_trivia(&mut self) {
        loop {
            match self.peek(0) {
                b' ' | b'\t' | b'\n' | b'\r' => self.cursor += 1,
                b'/' if self.peek(1) == b'/' => self.skip_line_comment(),
                _ => return,
            }
        }
    }

    // The line terminator is left for skip_trivia to consume.
    fn skip_line_comment(&mut self) {
        self.cursor += 2;
        while let Some(&byte) = self.source.get(self.cursor as usize) {
            if byte == b'\n' || byte == b'\r' {
                return;
            }
            self.cursor += 1;
        }
    }

    fn skip_digits(&mut self) {
        while self.peek(0).is_ascii_digit() {
            self.cursor += 1;
        }
    }

    /// The byte `offset` bytes past the cursor, or zero past the end of the source.
    fn peek(&self, offset: u32) -> u8 {
        match self.source.get((self.cursor + offset) as usize) {
            Some(&byte) => byte,
            None => 0,
        }
    }

    /// A token spanning from `start` to the cursor.
    fn token(&self, kind: TokenKind, start: u32) -> Token {
        Token {
            span: Span {
                start,
                end: self.cursor,
            },
            kind,
        }
    }

    /// An error spanning from `start` to the cursor.
    fn error(&self, kind: LexicalErrorKind, start: u32) -> LexicalError {
        debug_assert!(start < self.cursor);
        LexicalError {
            kind,
            span: Span {
                start,
                end: self.cursor,
            },
        }
    }
}

/// The width in bytes of the UTF-8 character whose first byte is `lead`. The source is valid
/// UTF-8 because [`Lexer::new`] takes a str, so a span ending after this many bytes never splits
/// a character.
const fn utf8_width(lead: u8) -> u32 {
    debug_assert!(
        !(lead >= 0x80 && lead < 0xC0),
        "not the first byte of a character"
    );
    match lead {
        0x00..0x80 => 1,
        0xC0..0xE0 => 2,
        0xE0..0xF0 => 3,
        _ => 4,
    }
}

/// The bytes a string literal holds as written: anything but the closing quote, a backslash,
/// and ASCII control characters, line breaks included. Bytes of multi-byte characters are plain.
const STRING_PLAIN: [bool; 256] = {
    let mut table = [false; 256];
    let mut byte = 0;
    while byte < 256 {
        let character = byte as u8;
        table[byte] = !(character.is_ascii_control() || character == b'"' || character == b'\\');
        byte += 1;
    }
    table
};

const IDENTIFIER_START: [bool; 256] = {
    let mut table = [false; 256];
    let mut byte = 0;
    while byte < 256 {
        let character = byte as u8;
        table[byte] = character.is_ascii_alphabetic() || character == b'_';
        byte += 1;
    }
    table
};

const IDENTIFIER_CONTINUE: [bool; 256] = {
    let mut table = [false; 256];
    let mut byte = 0;
    while byte < 256 {
        let character = byte as u8;
        table[byte] = character.is_ascii_alphanumeric() || character == b'_';
        byte += 1;
    }
    table
};

// peek returns zero past the end of the source, so zero must start and continue nothing.
const _: () = assert!(!IDENTIFIER_START[0]);
const _: () = assert!(!IDENTIFIER_CONTINUE[0]);
const _: () = assert!(!STRING_PLAIN[0]);
