//! The front-end fold, applied before the classifier sees a sentence: the
//! character classes the classifier's alphabet does not carry, and the
//! marks the runtime reserves, each mapped to the ASCII character that means
//! the same thing.
//!
//! **Non-ASCII whitespace → SPACE.** The classifier's whitespace alphabet is
//! the single byte `0x20`: the lead bytes of U+00A0, U+202F, U+2009 and the
//! rest (`0xC2`, `0xE1`, `0xE2`, `0xE3`) are word-character lead bytes too,
//! so admitting them in the grammar would fork the whole word alphabet at
//! every whitespace position.
//!
//! **U+2010 HYPHEN and U+2011 NON-BREAKING HYPHEN → ASCII `-`.** Every
//! grammar reads a word's parts joined by the ASCII hyphen alone, and the
//! ASCII spelling of the same word reads as it does. The dashes are not
//! folded: U+2012, U+2013 and U+2014 are marks of their own.
//!
//! **U+200B ZERO WIDTH SPACE → SPACE.** It is the one character of Unicode's
//! line-breaking class ZW (UAX #14): a word break with no width, in every
//! script that uses it (`area of` U+200B `101.19 sq.m.`, a Thai or Japanese
//! word boundary), never a character a word holds. Unicode does not call it
//! whitespace, so the rule above leaves it alone.
//!
//! **U+001E and U+001F → SPACE.** They are the marks the runtime writes
//! for spelled letters (`LETTER`, `JOIN`),
//! so a sentence never carries its own: each is read as the information
//! separator it is, a word break.
//!
//! One code point in, one code point out (`directive::mask`'s discipline),
//! so every span index in the analysis still indexes the original sentence.
//! Byte offsets are not preserved and nothing downstream may assume they
//! are.
//!
//! Other ASCII is untouched: a tab or a newline reaches the classifier as
//! written.
//!
//! The spaces are Unicode's White_Space property outside ASCII, the set the
//! grammar's export lint keeps the classifier from emitting.

/// U+200B ZERO WIDTH SPACE, the one character of line-breaking class ZW.
const ZERO_WIDTH_SPACE: char = '\u{200B}';

/// The ASCII character `character` folds to, or `None` when it reaches the
/// classifier as written.
pub fn folded_to(character: char) -> Option<char> {
    match character {
        '\u{2010}' | '\u{2011}' => Some('-'),
        _ if !character.is_ascii() && character.is_whitespace() => Some(' '),
        ZERO_WIDTH_SPACE => Some(' '),
        crate::letters::LETTER | crate::letters::JOIN => Some(' '),
        _ => None,
    }
}

/// True for a character the classifier reads as another ([`folded_to`]).
pub(crate) fn is_folded(character: char) -> bool {
    folded_to(character).is_some()
}

/// `sentence` with every folded character replaced by its ASCII spelling.
///
/// Returns the input unchanged — and allocates nothing beyond the copy — when
/// there is nothing to fold, which is every sentence in ordinary text.
pub fn fold(sentence: &str) -> String {
    if !sentence.chars().any(is_folded) {
        return sentence.to_string();
    }
    sentence
        .chars()
        .map(|character| folded_to(character).unwrap_or(character))
        .collect()
}

#[cfg(test)]
mod tests;
