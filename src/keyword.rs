use crate::token::TokenKind;

/// The keyword kind spelled by `word`, or [`TokenKind::Identifier`] when `word` spells no
/// keyword. `_` is reserved too, but is too short for the table, see
/// [`TokenKind::Underscore`].
pub fn lookup(word: &[u8]) -> TokenKind {
    if word.len() < LENGTH_MIN as usize {
        return TokenKind::Identifier;
    }
    if word.len() > LENGTH_MAX as usize {
        return TokenKind::Identifier;
    }

    let slot = hash(word[0], word[1], word[word.len() - 1], word.len() as u32);
    let entry = &TABLE[slot as usize];
    if entry.len as usize != word.len() {
        return TokenKind::Identifier;
    }
    if entry.name[..word.len()] != *word {
        return TokenKind::Identifier;
    }

    debug_assert!(entry.kind.is_keyword());
    entry.kind
}

/// A word that no identifier may contain, in any letter case. Codegen builds names from it, such
/// as `skankclass` for a TypeScript reserved word, knowing they cannot collide with a skank name.
pub const RESERVED_WORD: &str = "skank";

/// Whether `word` contains [`RESERVED_WORD`] in any letter case and at any position.
pub fn contains_reserved_word(word: &[u8]) -> bool {
    let reserved = RESERVED_WORD.as_bytes();
    word.windows(reserved.len())
        .any(|window| window.eq_ignore_ascii_case(reserved))
}

const KEYWORDS: [TokenKind; 19] = [
    TokenKind::Let,
    TokenKind::Mut,
    TokenKind::True,
    TokenKind::False,
    TokenKind::Fn,
    TokenKind::Return,
    TokenKind::Struct,
    TokenKind::Impl,
    TokenKind::SelfValue,
    TokenKind::If,
    TokenKind::Else,
    TokenKind::While,
    TokenKind::Do,
    TokenKind::Break,
    TokenKind::Continue,
    TokenKind::Match,
    TokenKind::Float64,
    TokenKind::Bool,
    TokenKind::String,
];

const LENGTH_MIN: u32 = 2;
const LENGTH_MAX: u32 = 8;
const TABLE_LEN: u32 = 32;

#[derive(Clone, Copy)]
struct Entry {
    name: [u8; LENGTH_MAX as usize],
    len: u8,
    kind: TokenKind,
}

// A perfect hash over (first, second, last, length). The multipliers were found by offline
// search so that every keyword lands in a distinct slot of the table.
const fn hash(first: u8, second: u8, last: u8, length: u32) -> u32 {
    let sum = first as u32 + 2 * second as u32 + last as u32 + 4 * length;
    sum & (TABLE_LEN - 1)
}

const TABLE: [Entry; TABLE_LEN as usize] = {
    let empty = Entry {
        name: [0; LENGTH_MAX as usize],
        len: 0,
        kind: TokenKind::Identifier,
    };
    let mut table = [empty; TABLE_LEN as usize];

    let mut index = 0;
    while index < KEYWORDS.len() {
        let kind = KEYWORDS[index];
        assert!(kind.is_keyword());

        let name = kind.lexeme().unwrap().as_bytes();
        assert!(name.len() >= LENGTH_MIN as usize);
        assert!(name.len() <= LENGTH_MAX as usize);

        let slot = hash(name[0], name[1], name[name.len() - 1], name.len() as u32);
        assert!(
            table[slot as usize].len == 0,
            "keyword perfect hash collision"
        );

        let mut entry = Entry {
            name: [0; LENGTH_MAX as usize],
            len: name.len() as u8,
            kind,
        };
        let mut byte_index = 0;
        while byte_index < name.len() {
            entry.name[byte_index] = name[byte_index];
            byte_index += 1;
        }
        table[slot as usize] = entry;

        index += 1;
    }

    table
};

// The hash reads the second byte and masks by the table length.
const _: () = assert!(LENGTH_MIN >= 2);
const _: () = assert!(TABLE_LEN.is_power_of_two());
