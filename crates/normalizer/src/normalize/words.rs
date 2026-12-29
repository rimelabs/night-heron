//! The character classes the runtime reads a written sentence's words and
//! marks by: the marks that end a sentence or close a bracket, the letters
//! and digits of a script written with spaces, and the letters of a word.

use crate::letters::base_of;

/// Whether `mark` ends a sentence (Unicode Sentence_Terminal: `.`, `?`,
/// `。`, `؟`, `।`).
pub(crate) fn ends_sentence(mark: &str) -> bool {
    static TERMINAL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^\p{Sentence_Terminal}$").expect("a valid class")
    });
    TERMINAL.is_match(mark)
}

/// Whether `mark` is a full stop (Unicode Sentence_Break ATerm: `.`, `．`),
/// which abbreviates a word as often as it ends a sentence.
pub(crate) fn full_stop(mark: &str) -> bool {
    static FULL_STOP: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^\p{SB=ATerm}$").expect("a valid class"));
    FULL_STOP.is_match(mark)
}

/// Whether `mark` closes a bracket (Unicode Pe: `)`, `]`, `」`): a group
/// it ends, which [`MARK_TABLE`]'s roles do not say (they say which word a
/// mark hugs, and `.` and `,` hug the word before them too).
pub(crate) fn closing_bracket(mark: &str) -> bool {
    static CLOSING: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^\p{Pe}$").expect("a valid class"));
    CLOSING.is_match(mark)
}

/// Whether `c` is a mark of no script of its own (Unicode Script_Extensions
/// Common) and no full-width form, the punctuation a script written with
/// spaces writes (`,`, `)`; not `、`, `」`, `，`).
pub(super) fn spaced_mark(c: char) -> bool {
    static SPACED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[\p{scx=Zyyy}&&[^\x{FF00}-\x{FFEF}]]$").expect("a valid class")
    });
    SPACED.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Whether `c` is a letter or digit of a script written with spaces:
/// Unicode's Word_Break ALetter, Hebrew_Letter or Numeric, which leave out
/// ideographs, kana and the scripts broken by dictionary, and not a
/// full-width form (`Café`, `Ελλάδα`, `42`; not `東`, `Ａ`).
pub(crate) fn spaced_word_char(c: char) -> bool {
    static SPACED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^[[\p{WB=ALetter}\p{WB=Hebrew_Letter}\p{WB=Numeric}]&&[^\x{FF00}-\x{FFEF}]]$",
        )
        .expect("a valid class")
    });
    SPACED.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Whether `c`, written after the characters `before` (nearest first), is a
/// letter of a word of a script written with spaces ([`spaced_word_char`]):
/// a letter itself, or a character that goes with the one it follows
/// ([`crate::letters::extends_word`], UAX #29 WB4) after such a letter, its
/// base ([`base_of`]).
pub(crate) fn word_letter(before: impl IntoIterator<Item = char>, c: char) -> bool {
    if crate::letters::extends_word(c) {
        base_of(before).is_some_and(spaced_letter)
    } else {
        spaced_letter(c)
    }
}

/// Whether `c` is a letter of a script written with spaces.
fn spaced_letter(c: char) -> bool {
    c.is_alphabetic() && spaced_word_char(c)
}

/// Whether each of `chars` is a word letter ([`word_letter`]) when they
/// are written after the base character `base` ([`base_of`]; `None` at
/// the start of the text), in one pass over `chars`.
pub(crate) fn word_letter_flags(
    mut base: Option<char>,
    chars: impl IntoIterator<Item = char>,
) -> impl Iterator<Item = bool> {
    chars.into_iter().map(move |c| {
        if !crate::letters::extends_word(c) {
            base = Some(c);
        }
        base.is_some_and(spaced_letter)
    })
}

/// Each character of `text`, by byte offset, with whether it is a word
/// letter ([`word_letter`]) when `text` is written after `before`
/// ([`word_letter_flags`]).
fn word_letters<'t>(before: &str, text: &'t str) -> impl Iterator<Item = (usize, char, bool)> + 't {
    text.char_indices()
        .zip(word_letter_flags(
            base_of(before.chars().rev()),
            text.chars(),
        ))
        .map(|((at, c), letter)| (at, c, letter))
}

/// The word letters ([`word_letter`]) `text` begins with, written after
/// `before`.
pub(crate) fn leading_word_letters<'t>(before: &str, text: &'t str) -> &'t str {
    let end = word_letters(before, text)
        .find(|&(_, _, letter)| !letter)
        .map_or(text.len(), |(at, _, _)| at);
    &text[..end]
}

/// The word letters ([`word_letter`]) `text` ends with.
pub(crate) fn trailing_word_letters(text: &str) -> &str {
    let start = word_letters("", text)
        .filter(|&(_, _, letter)| !letter)
        .last()
        .map_or(0, |(at, c, _)| at + c.len_utf8());
    &text[start..]
}

/// Whether two words of an identifier meet at `at`, between two letters
/// (UTS #55, section 5.1.2.1): a capital after a small letter that begins a
/// word of more letters (CamelBoundary, `list|Append`, `i|OS`; a last
/// capital stays in its word, `CoV`, `IoT`), a capital before a small
/// letter (HATBoundary, `JP|Tokyo`), or a Latin letter and one of another
/// script (`Δ|T`, `μ|L`).
pub(crate) fn identifier_boundary(chars: &[char], at: usize) -> bool {
    static LATIN: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^\p{scx=Latin}$").expect("a valid class"));
    let latin = |c: &char| LATIN.is_match(c.encode_utf8(&mut [0; 4]));
    let here = &chars[at];
    if crate::letters::extends_word(*here) {
        return false;
    }
    let before = base_of(chars[..at].iter().rev().copied());
    let after = base_of(chars[at + 1..].iter().copied());
    here.is_uppercase()
        && (before.is_some_and(char::is_lowercase) && after.is_some_and(char::is_alphabetic)
            || after.is_some_and(char::is_lowercase))
        || before.is_some_and(|c| latin(&c) != latin(here))
}

#[cfg(test)]
mod tests;
