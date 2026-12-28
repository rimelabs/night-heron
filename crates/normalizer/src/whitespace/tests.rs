use super::*;

/// The dashes stay marks of their own.
#[test]
fn the_dashes_are_not_folded() {
    for character in ['\u{2012}', '\u{2013}', '\u{2014}', '\u{2212}'] {
        assert!(!is_folded(character), "{character:?}");
    }
}

#[test]
fn ascii_whitespace_is_not_folded() {
    for character in [' ', '\t', '\n', '\r', '\u{000b}', '\u{000c}'] {
        assert!(!is_folded(character), "{character:?}");
    }
    assert_eq!(fold("a\tb\nc"), "a\tb\nc");
}

#[test]
fn folding_preserves_the_code_point_count() {
    let sentence = "today at 1:50\u{202f}pm and 1:51\u{2009}pm\u{00a0}sharp";
    let folded = fold(sentence);
    assert_eq!(folded.chars().count(), sentence.chars().count());
    assert_eq!(folded, "today at 1:50 pm and 1:51 pm sharp");
    for (index, (original, new)) in sentence.chars().zip(folded.chars()).enumerate() {
        assert!(original == new || is_folded(original), "code point {index}");
    }
}

#[test]
fn the_unicode_hyphens_fold_to_ascii() {
    let sentence = "It is state\u{2010}of\u{2010}the\u{2010}art and hands\u{2011}on.";
    let folded = fold(sentence);
    assert_eq!(folded.chars().count(), sentence.chars().count());
    assert_eq!(folded, "It is state-of-the-art and hands-on.");
}

#[test]
fn a_sentence_with_nothing_to_fold_is_returned_as_written() {
    let sentence = "Room 12 and 12 again.";
    assert_eq!(fold(sentence), sentence);
}

/// A space of another script and a zero-width space, a word break that
/// Unicode does not call whitespace, fold to a space; a zero-width joiner and
/// a word joiner, which break no word, stay.
#[test]
fn whitespace_and_the_zero_width_space_fold_to_a_space() {
    assert_eq!(folded_to('\u{3000}'), Some(' '));
    assert_eq!(folded_to('\u{200b}'), Some(' '));
    assert_eq!(folded_to('\u{200d}'), None);
    assert_eq!(folded_to('\u{2060}'), None);
}

/// A zero-width space parts the words of a script written with spaces and of
/// one written without them alike, one code point for one.
#[test]
fn a_zero_width_space_is_a_word_break_in_every_script() {
    assert_eq!(fold("area of\u{200B}101.19"), "area of 101.19");
    assert_eq!(fold("東京\u{200B}2024年"), "東京 2024年");
}

/// The spelled-letter marks a verbalizer writes are word breaks in a
/// sentence; the other control characters stay.
#[test]
fn the_letter_marks_fold_to_a_space() {
    assert_eq!(fold("a\u{1e}b\u{1f}c"), "a b c");
    assert!(!is_folded('\u{1d}'));
}
