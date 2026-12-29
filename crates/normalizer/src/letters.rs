//! Spelled letters: the marks a verbalizer writes for them, and how the
//! runtime renders them.
//!
//! A verbalizer writes [`LETTER`] before each spelled letter and [`JOIN`]
//! between two pieces of one spelled run, so `A-one-C` is said as the bytes
//! `1E 'A' 1F "one" 1F 1E 'C'`, rendered "A-one-C" or "a. one c." by its
//! [`LetterStyle`].

use night_heron_structure::catalogue::Catalogues;
use serde::Deserialize;

use crate::normalize::LINEARIZER_TABLE;

/// The [`LINEARIZER_TABLE`] key whose class is what the language writes
/// between the pieces of a spelled run (en and ja `-`: "A-M"). Required.
pub const LETTER_JOINER: &str = "letter_joiner";

/// The byte a verbalizer writes before each spelled letter.
pub const LETTER: char = '\u{1e}';
/// The byte a verbalizer writes between two pieces of one spelled run.
pub const JOIN: char = '\u{1f}';

/// How a sentence's spelled letters are written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LetterStyle {
    /// Capitals joined by the language's `letter_joiner` ("A-M",
    /// "A-one-C").
    #[default]
    Joined,
    /// Each letter lowercase and followed by a period, every piece of a run
    /// apart ("a. m.", "a. one c."): a spelled "A" is never the article. A
    /// sentence that ends on a letter keeps its own period after the letter's
    /// ("at six p. m..").
    Dotted,
}

impl LetterStyle {
    /// `marked` with its spelled letters written in this style, joined by the
    /// `letter_joiner` of `tables` when the style joins them.
    pub fn render(self, marked: &str, tables: &Catalogues) -> String {
        match self {
            LetterStyle::Joined => render(marked, tables),
            LetterStyle::Dotted => render_dotted(marked),
        }
    }
}

/// `marked` with each spelled letter lowercase and followed by a period,
/// its combining marks kept with it, and a space between the pieces of a
/// run ("a. one c."); text without a mark is returned as it is.
fn render_dotted(marked: &str) -> String {
    let mut rendered = String::with_capacity(marked.len());
    let mut characters = marked.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            LETTER => {
                if let Some(letter) = characters.next() {
                    rendered.extend(letter.to_lowercase());
                    while let Some(mark) = characters.next_if(|next| extends_word(*next)) {
                        rendered.push(mark);
                    }
                    rendered.push('.');
                }
            }
            JOIN => rendered.push(' '),
            _ => rendered.push(character),
        }
    }
    rendered
}

/// `marked` with its spelled letters as capitals joined by the
/// [`LETTER_JOINER`] of `tables` ("A-M", "A-one-C"); text without a mark
/// is returned as it is.
pub fn render(marked: &str, tables: &Catalogues) -> String {
    let joiner = tables
        .class_of(LINEARIZER_TABLE, LETTER_JOINER)
        .unwrap_or_else(|| panic!("tables checked at load: no {LETTER_JOINER}"));
    let mut rendered = String::with_capacity(marked.len());
    for character in marked.chars().filter(|character| *character != LETTER) {
        match character {
            JOIN => rendered.push_str(joiner),
            _ => rendered.push(character),
        }
    }
    rendered
}

/// Whether `character` is a combining mark, of Unicode general category M.
pub(crate) fn is_combining_mark(character: char) -> bool {
    static MARK: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^\p{M}$").expect("a valid class"));
    MARK.is_match(character.encode_utf8(&mut [0; 4]))
}

/// Whether `character` is one a word boundary passes over, going with the
/// character before it: Unicode's Word_Break Extend (the combining marks),
/// Format or ZWJ (UAX #29, rule WB4).
pub(crate) fn extends_word(character: char) -> bool {
    static EXTEND: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[\p{WB=Extend}\p{WB=Format}\p{WB=ZWJ}]$").expect("a valid class")
    });
    EXTEND.is_match(character.encode_utf8(&mut [0; 4]))
}

/// The first character of `characters` that a word boundary does not pass
/// over ([`extends_word`]): the base the marks beside it go with. A word's
/// edges are [`first_base`] and [`last_base`]; the character before a
/// position is the base of the characters before it, read backwards.
pub(crate) fn base_of(characters: impl IntoIterator<Item = char>) -> Option<char> {
    characters
        .into_iter()
        .find(|character| !extends_word(*character))
}

/// The first base character of `text` ([`base_of`]).
pub(crate) fn first_base(text: &str) -> Option<char> {
    base_of(text.chars())
}

/// The last base character of `text` ([`base_of`]): the letter its trailing
/// marks go with (`cafe\u{301}` ends with `e`, the Tamil
/// `\u{ba4}\u{bae}\u{bbf}\u{bb4}\u{bcd}` with `\u{bb4}`, `ab\u{ad}` with
/// `b`).
pub(crate) fn last_base(text: &str) -> Option<char> {
    base_of(text.chars().rev())
}

#[cfg(test)]
mod tests;
