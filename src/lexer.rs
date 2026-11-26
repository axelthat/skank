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
            b'+' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::PlusAssign, 2),
                _ => self.scan_punctuation(TokenKind::Plus, 1),
            }),
            b'-' => Ok(match self.peek(1) {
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
                _ => self.scan_punctuation(TokenKind::Assign, 1),
            }),
            b'!' => Ok(match self.peek(1) {
                b'=' => self.scan_punctuation(TokenKind::NotEqual, 2),
                _ => self.scan_punctuation(TokenKind::LogicalNot, 1),
            }),
            // a lone `&` or `|` starts no token yet
            b'&' => match self.peek(1) {
                b'&' => Ok(self.scan_punctuation(TokenKind::LogicalAnd, 2)),
                _ => Err(self.scan_unexpected_character()),
            },
            b'|' => match self.peek(1) {
                b'|' => Ok(self.scan_punctuation(TokenKind::LogicalOr, 2)),
                _ => Err(self.scan_unexpected_character()),
            },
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
            b'(' => Ok(self.scan_punctuation(TokenKind::LeftParen, 1)),
            b')' => Ok(self.scan_punctuation(TokenKind::RightParen, 1)),
            b'.' => Err(self.scan_dot()),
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
        let kind = keyword::lookup(word);
        // No keyword contains the reserved word, which the keyword table asserts.
        if kind == TokenKind::Identifier && keyword::contains_reserved_word(word) {
            return Err(self.reserved_word_error(start));
        }
        Ok(self.token(kind, start))
    }

    #[cold]
    fn reserved_word_error(&self, start: u32) -> LexicalError {
        self.error(LexicalErrorKind::ReservedWord, start)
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

    // A dot never starts a token, but `.5` deserves a better error than a stray dot.
    fn scan_dot(&mut self) -> LexicalError {
        if !self.peek(1).is_ascii_digit() {
            return self.scan_unexpected_character();
        }

        let start = self.cursor;
        self.cursor += 1;
        self.skip_digits();
        self.error(LexicalErrorKind::MissingIntegerDigits, start)
    }

    #[cold]
    fn scan_unexpected_character(&mut self) -> LexicalError {
        let start = self.cursor;
        let lead = self.source[start as usize];
        debug_assert!(
            !(0x80..0xC0).contains(&lead),
            "cursor inside a UTF-8 sequence"
        );

        // The source is valid UTF-8 because Lexer::new takes a str, so the lead byte gives
        // the width of the character, and the span never splits it.
        self.cursor += match lead {
            0x00..0x80 => 1,
            0xC0..0xE0 => 2,
            0xE0..0xF0 => 3,
            _ => 4,
        };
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
