//! The shape rules' reading of a mark: whether it is glued inside a
//! number, a code or a name, and whether a symbol glued after a digit is
//! said as nothing.

use super::super::paths::{ParsedToken, value_text};
use super::node;
use crate::normalize::Linearization;
use crate::number_format::Group;
use night_heron_structure::digits::is_decimal_digit;
use night_heron_structure::envelope::CodepointRange;

/// [`is_decimal_digit`] of a borrowed character.
pub(super) fn digit(c: &char) -> bool {
    is_decimal_digit(*c)
}

/// Whether `range` is glued between two digits (`M7.1`, `1/2`, `१२.५`).
fn glued_between_digits(range: CodepointRange, chars: &[char]) -> bool {
    range.start > 0 && digit(&chars[range.start - 1]) && chars.get(range.end).is_some_and(digit)
}

/// Whether `range` is glued after a digit and before a letter or digit, both of
/// a script written with spaces, or a decimal's leading point, the language's
/// decimal mark ([`crate::number_format::NumberFormat::decimal`]) (`1/2`,
/// `d20/P`, `.281/.347`; not ja `¥4,500/人` or `２/16`, where nothing parts
/// words).
pub(in crate::classify) fn glued_after_digit(
    range: CodepointRange,
    chars: &[char],
    decimal: char,
) -> bool {
    let leading_point =
        chars.get(range.end) == Some(&decimal) && chars.get(range.end + 1).is_some_and(digit);
    let spaced = |c: &char| crate::normalize::spaced_word_char(*c);
    range.start > 0
        && digit(&chars[range.start - 1])
        && spaced(&chars[range.start - 1])
        && (chars.get(range.end).is_some_and(spaced) || leading_point)
}

/// Whether `range` is a full stop (Unicode Sentence_Break ATerm: `.`, `．`)
/// inside a name or a code: glued between a letter or digit and a
/// lower-case letter, before which no sentence of any script ends
/// (UAX #29, SB8: `Hotels.com-CA`, de `Beispiel.de`), but not between two
/// lone letters, an abbreviation's own dot (`p.m.`, de `z.b.`). Before a
/// capital (`end.The`) or a letter of a script without case (`7.東`) it may
/// end a sentence.
pub(in crate::classify) fn name_stop(range: CodepointRange, chars: &[char]) -> bool {
    static CLASSES: std::sync::LazyLock<[regex::Regex; 2]> = std::sync::LazyLock::new(|| {
        [r"^\p{SB=ATerm}$", r"^\p{SB=Lower}$"]
            .map(|class| regex::Regex::new(class).expect("a valid class"))
    });
    let [full_stop, lower] = &*CLASSES;
    let is = |class: &regex::Regex, at: usize| {
        chars
            .get(at)
            .is_some_and(|c| class.is_match(c.encode_utf8(&mut [0; 4])))
    };
    let letter = |at: usize| chars.get(at).is_some_and(|c| c.is_alphabetic());
    let lone_letter = |at: usize| letter(at) && !(at > 0 && letter(at - 1)) && !letter(at + 1);
    range.start > 0
        && is(full_stop, range.start)
        && chars[range.start - 1].is_alphanumeric()
        && is(lower, range.end)
        && !(lone_letter(range.start - 1) && lone_letter(range.end))
}

/// Whether `range`, the language's decimal mark
/// ([`crate::number_format::NumberFormat::decimal`]), is a decimal point:
/// between two digits (`M7.1`, de `M7,1`) or leading a decimal's digits, after
/// a space or at the start (`.30 in`).
fn decimal_point(range: CodepointRange, chars: &[char]) -> bool {
    let leads = range.start == 0 || chars[range.start - 1].is_whitespace();
    glued_between_digits(range, chars) || leads && chars.get(range.end).is_some_and(digit)
}

/// Whether `range`, the language's glued group mark `mark`
/// ([`Group::Glued`]) after a digit, groups a number's digits: the groups
/// after it are whole, as the format groups them (hi `1,00,000`), and the
/// number goes on past them, with a letter (`10,000km`), its decimal mark
/// and a digit (`10,000.5km`), another mark and a letter (`1,000,000's`, ja
/// `¥4,500/人`), or, where the grammar parts numbers in rows
/// ([`Linearization::parts_rows`]), with spaces and the row's next number
/// (`4,210 5,118`; not `2,443 2/3`, whose fraction is the number's own). A
/// mark before groups that end the number may part a list
/// (`101,102,103`), which the weights tell from it.
fn group_separator(
    range: CodepointRange,
    chars: &[char],
    mark: char,
    linearization: Linearization<'_>,
) -> bool {
    let format = linearization.number_format;
    let is_digit = |at: usize| chars.get(at).is_some_and(digit);
    let letter = |at: usize| chars.get(at).is_some_and(|c| c.is_alphabetic());
    let mut group = range.end;
    // Each group before the last holds the secondary size and the mark after
    // it; the last holds the primary size.
    while (group..group + format.secondary).all(is_digit)
        && chars.get(group + format.secondary) == Some(&mark)
    {
        group += format.secondary + 1;
    }
    let end = group + format.primary;
    if !(range.start > 0 && is_digit(range.start - 1) && (group..end).all(is_digit)) {
        return false;
    }
    let row = || {
        let gap = chars[end..]
            .iter()
            .take_while(|c| c.is_whitespace())
            .count();
        let next = chars[end + gap..].iter().take_while(|c| digit(c)).count();
        let after = chars.get(end + gap + next);
        linearization.parts_rows()
            && next > 0
            && !after.is_some_and(|c| linearization.between_digit_char(*c))
    };
    match chars.get(end) {
        Some(c) if *c == format.decimal => is_digit(end + 1),
        Some(c) if c.is_whitespace() => row(),
        Some(c) if c.is_alphanumeric() => c.is_alphabetic(),
        Some(_) => letter(end + 1),
        None => false,
    }
}

/// Whether the stop at `range` may end a name (`corriere.it`) or a sentence
/// (`I went home.it was late`) ([`Linearization::stop_may_end_sentence`]);
/// the weights and the scorer tell which.
fn name_or_sentence_stop(
    range: CodepointRange,
    chars: &[char],
    linearization: Linearization<'_>,
    apostrophe: &dyn Fn(usize) -> bool,
) -> bool {
    linearization.stop_may_end_sentence(&chars[..range.start], &chars[range.end..], &|at| {
        apostrophe(range.end + at)
    })
}

/// Whether `mark` at `range` is a point inside a number, a code or a name,
/// never the sentence's punctuation: the language's decimal mark
/// ([`decimal_point`]) or group mark ([`group_separator`]) inside a number,
/// or a full stop inside a name ([`name_stop`]), unless it may end a
/// sentence as well ([`name_or_sentence_stop`]), which reads the word
/// apostrophes `apostrophe` says the sentence holds, by code point.
pub(in crate::classify) fn glued_point(
    mark: &str,
    range: CodepointRange,
    chars: &[char],
    linearization: Linearization<'_>,
    apostrophe: &dyn Fn(usize) -> bool,
) -> bool {
    let format = linearization.number_format;
    let is = |own: char| mark.chars().eq([own]);
    name_stop(range, chars) && !name_or_sentence_stop(range, chars, linearization, apostrophe)
        || is(format.decimal) && decimal_point(range, chars)
        || match format.group {
            Group::Glued(group) => is(group) && group_separator(range, chars, group, linearization),
            Group::Spaced => false,
        }
}

/// The [`crate::normalize::LINEARIZER_TABLE`] key whose class names the
/// marks, space-separated, that a reading of the numbers holds where one is
/// glued between two digits (en `/`: `1/2 cup` a fraction).
pub const BETWEEN_DIGIT_MARKS: &str = "between_digit_marks";

/// The [`crate::normalize::LINEARIZER_TABLE`] key whose class is the reading
/// the grammar gives a symbol said as nothing where it stands (`/` between
/// two words); a grammar whose linearizer
/// table has no such row refuses none.
pub const UNSPOKEN_READING: &str = "unspoken_reading";

/// Whether the token at `at` is a symbol said as nothing (by the reading of
/// [`UNSPOKEN_READING`]) glued after a digit
/// and before a letter or digit of a spaced script (`1/2 cup` "one two
/// cups", `d20/Pathfinder`, `12/carton`), or one of the
/// [`BETWEEN_DIGIT_MARKS`] read as a symbol of its own, by
/// any reading, glued between two digits (`1/2 cup` "one slash two cups"):
/// no language joins a number to what follows it so where a reading of the
/// numbers holds the symbol. Beside a time or a date it stays
/// (`10:30/9:30c`, a time in two zones; `9/80s`; `May 6/19`).
pub(in crate::classify) fn glued_unspoken(
    tokens: &[ParsedToken],
    at: usize,
    chars: &[char],
    linearization: Linearization<'_>,
) -> bool {
    let Some(symbol) = node(tokens.get(at)) else {
        return false;
    };
    if symbol.type_name != "Text" {
        return false;
    }
    let unspoken = symbol
        .fields("reading")
        .filter_map(value_text)
        .any(|reading| Some(reading) == linearization.unspoken_reading);
    let between = symbol
        .fields("symbol")
        .filter_map(value_text)
        .any(|mark| linearization.between_digit_mark(mark));
    let temporal = |token: Option<&ParsedToken>| {
        node(token).is_some_and(|node| node.type_name == "TemporalName")
    };
    let range = tokens[at].range;
    (unspoken && glued_after_digit(range, chars, linearization.number_format.decimal)
        || between && glued_between_digits(range, chars))
        && !(at > 0 && temporal(tokens.get(at - 1)) || temporal(tokens.get(at + 1)))
}

/// Whether the token at `at` is a compound mark ([`COMPOUND_HYPHEN`]) read
/// as a word of its own, by any reading, glued after a letter of a script
/// written with spaces and before a digit (`FW-1.2.3`, `DRV-3.0.2`,
/// `LB-22.918`; not ja `気温は-3.5`): a mark that joins a code's
/// letters to its number, never a sign, an operator or a range of its own.
/// A structure that starts at one reads it as its number's sign
/// ([`code_hyphen`]: `GPT-3.5` "GPT minus three point five").
///
/// [`COMPOUND_HYPHEN`]: crate::normalize::COMPOUND_HYPHEN
pub(in crate::classify) fn glued_in_code(
    tokens: &[ParsedToken],
    at: usize,
    chars: &[char],
    linearization: Linearization<'_>,
) -> bool {
    let compound = node(tokens.get(at)).is_some_and(|node| {
        node.type_name == "Text"
            && node
                .fields("symbol")
                .filter_map(value_text)
                .any(|mark| linearization.compound_mark(mark))
    });
    compound && between_letter_and_digit(tokens[at].range, chars)
        || node(tokens.get(at)).is_some_and(|node| node.type_name != "Text")
            && code_hyphen(tokens[at].range.start, chars, linearization)
}

/// Where a compound mark ([`COMPOUND_HYPHEN`]) joins a code's letters, of a
/// script written with spaces, to its number (`GPT-3.5`, `FW-1.2.3`; not ja
/// `気温は-3.5度`, whose minus follows a word of a script written without
/// them): no sign of the number.
///
/// [`COMPOUND_HYPHEN`]: crate::normalize::COMPOUND_HYPHEN
pub(super) fn code_hyphen(at: usize, chars: &[char], linearization: Linearization<'_>) -> bool {
    at > 0
        && linearization.compound_mark(chars[at].encode_utf8(&mut [0; 4]))
        && crate::normalize::word_letter(chars[..at - 1].iter().rev().copied(), chars[at - 1])
        && chars.get(at + 1).is_some_and(digit)
}

/// Whether `range` is glued after a letter of a script written with spaces
/// ([`crate::normalize::word_letter`]) and before a digit (`FW-1`; not ja
/// `気温は-3.5`).
pub(super) fn between_letter_and_digit(range: CodepointRange, chars: &[char]) -> bool {
    range.start > 0
        && crate::normalize::word_letter(
            chars[..range.start - 1].iter().rev().copied(),
            chars[range.start - 1],
        )
        && chars.get(range.end).is_some_and(digit)
}
