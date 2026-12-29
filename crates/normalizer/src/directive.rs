//! Input-side directives that BYPASS the classification FST.
//!
//! A directive such as `spell(www.example.com)` is not an orthographic
//! ambiguity: the writer has already said what they want said, and the
//! translation from the raw characters to structure is mechanical. Running it
//! through the classifier would be wrong three times over — it would cost
//! classifier bytes for a language that is not English text, it would put
//! rivals in front of a span that has none, and it would ask the span scorer
//! to adjudicate a choice the writer already made.
//!
//! So the recognizer here runs BEFORE `Grammar::classifier`, on the raw
//! sentence. It is a left-to-right scan with no search, no n-best and no
//! scorer: one directive, one structure, one candidate. It is spelled from
//! the grammar's [`SPELL_NAME_TABLE`]: the structure is a `Sequence` of one
//! `Text` per spoken word, whose `words` the runtime copies
//! ([`crate::verbalizer::speak`]), so no verbalizer reader is involved. A digit run
//! is split into the groups its grammar's [`DIGIT_GROUP_TABLE`] names, the
//! table the grammar's own reading of a bare digit run is built from
//! ([`DigitGroups`]):
//!
//! ```text
//! spell(hello-world 1234)  "H-E-L-L-O dash W-O-R-L-D, one two, three four"
//! ```
//!
//! A directive's characters are masked out of the sentence the classifier
//! reads, one space per character (`mask`), so every code point index is
//! kept and its range is an uncontested span of its own. The classifier
//! never reads the directive's bytes, so nothing inside one licenses, cues
//! or ties with anything outside it.
//!
//! A span the caller marks as written ([`WrittenSpans`]) is a directive too,
//! read as its own text ([`with_written`]).

use std::num::{IntErrorKind, NonZeroUsize};

use night_heron_quark as quark;
use night_heron_structure::catalogue::Catalogues;
use night_heron_structure::digits::{decimal_value, is_decimal_digit};
use night_heron_structure::envelope::CodepointRange;

use crate::normalize::Linearization;

/// The marker that opens a spell directive.
const SPELL_OPEN: &str = "spell(";

/// The table of a grammar's tables file that names what a directive says,
/// each key's class the words: a digit's word (`7` "seven"), a mark's name
/// (`-` "dash", `<` "less-than") and a letter run's said whole, keyed in
/// small letters (`www` "WWW"). Every other letter of any script is
/// spelled as its capital, a digit by its word, a mark by its name or,
/// unnamed, as written: nothing is dropped. Tables without it do not
/// load.
pub const SPELL_NAME_TABLE: &str = "spell_name_table";

/// A directive found in the raw input, with the structure it translates to.
#[derive(Debug, Clone, PartialEq)]
pub struct Directive {
    /// The directive's extent in the raw sentence, in code points.
    pub range: CodepointRange,
    /// The structure, ready for the verbalizer. One candidate, never scored.
    pub node: quark::Node,
}

/// How a segment is joined to the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Boundary {
    /// Nothing before it: the first segment.
    First,
    /// A word gap, said as a space.
    Gap,
    /// A group boundary, said as the language's pause.
    Pause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Letter,
    Digit,
    Symbol,
}

/// What a character is: a decimal digit of any script a digit (`7`, `१`), a
/// letter where Unicode says so, a mark otherwise.
fn kind_of(character: char) -> Kind {
    if is_decimal_digit(character) {
        Kind::Digit
    } else if character.is_alphabetic() {
        Kind::Letter
    } else {
        Kind::Symbol
    }
}

/// A word break: whitespace, a character the classifier reads as a space
/// ([`crate::whitespace::folded_to`]: a zero-width space, the spelled-letter
/// marks the runtime reserves), or the comma that separates spell groups.
fn is_break(character: char) -> bool {
    character == ','
        || character.is_whitespace()
        || crate::whitespace::folded_to(character) == Some(' ')
}

/// The table of a grammar's tables file that says how a digit run read one
/// digit at a time is grouped, each key's class its value: [`GROUP_SIZE`],
/// [`GROUP_FROM`], [`SPELL_GROUPS`] and, optionally, [`SPELL_GROUPING`].
/// A grammar groups its bare digit runs by the same rows. Tables without it
/// do not load.
pub const DIGIT_GROUP_TABLE: &str = "digit_group_table";
/// The [`DIGIT_GROUP_TABLE`] key whose class is the most digits a group
/// holds (`4`).
pub const GROUP_SIZE: &str = "size";
/// The [`DIGIT_GROUP_TABLE`] key whose class is the end the longer groups
/// stand at, `left` or `right`.
pub const GROUP_FROM: &str = "from";
/// The [`DIGIT_GROUP_TABLE`] key whose class is how many groups' digits a
/// directive's run holds and is still said whole (`1`).
pub const SPELL_GROUPS: &str = "spell_groups";
/// The [`DIGIT_GROUP_TABLE`] key whose class `pairs` says a directive's run
/// in pairs, up to three digits whole, whatever the other keys say (en
/// `1234` "one two, three four").
pub const SPELL_GROUPING: &str = "spell";

/// What is wrong with a [`DIGIT_GROUP_TABLE`] ([`DigitGroups::parse`]).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DigitGroupsError {
    /// The tables have no such table.
    #[error("the tables have no {DIGIT_GROUP_TABLE}")]
    NoTable,
    /// A key the grouping needs is missing (`size`).
    #[error("{DIGIT_GROUP_TABLE} has no {0}")]
    MissingKey(&'static str),
    /// A [`SPELL_GROUPING`] other than `pairs` (`triples`).
    #[error("{SPELL_GROUPING} {0:?} is not pairs")]
    NotPairs(String),
    /// A key whose class is no number (`size` `four`).
    #[error("{key} {value:?} is not a number")]
    NotANumber {
        /// The key.
        key: &'static str,
        /// Its class.
        value: String,
    },
    /// A [`GROUP_SIZE`] under three (`2`).
    #[error("{GROUP_SIZE} {0} is under three")]
    SizeUnderThree(usize),
    /// A [`SPELL_GROUPS`] of zero.
    #[error("{SPELL_GROUPS} is zero groups")]
    ZeroGroups,
    /// A [`GROUP_SIZE`] times [`SPELL_GROUPS`] past what a count holds.
    #[error("{GROUP_SIZE} {size} times {SPELL_GROUPS} {groups} overflows")]
    Overflow {
        /// The group size.
        size: usize,
        /// The groups.
        groups: NonZeroUsize,
    },
    /// A [`GROUP_FROM`] other than `left` or `right` (`middle`).
    #[error("{GROUP_FROM} {0:?} is not left or right")]
    NoSuchEnd(String),
}

/// The end of a digit run its longer groups stand at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupFrom {
    /// `1234567890` in groups of up to four is `1234 567 890`.
    Left,
    /// `1234567890` in groups of up to four is `123 456 7890`.
    Right,
}

/// How a directive's digit run is said in groups, built only by
/// [`DigitGroups::parse`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigitGroups(Grouping);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grouping {
    /// A run of up to three digits whole; a longer one in pairs, the last
    /// group three when the count is odd.
    Pairs,
    /// The fewest groups of up to `size` digits, three or more so that no
    /// group is a single digit, the longer ones at `from`; a run of up to
    /// `whole_up_to` digits whole.
    Fewest {
        size: usize,
        from: GroupFrom,
        whole_up_to: usize,
    },
}

impl DigitGroups {
    /// The groups a [`SPELL_GROUPING`] of `pairs` selects (`1234567890`
    /// "one two, three four, five six, seven eight, nine zero").
    const PAIRS: DigitGroups = DigitGroups(Grouping::Pairs);

    /// The groups of the [`DIGIT_GROUP_TABLE`], or what is wrong with it.
    pub fn parse(catalogues: &Catalogues) -> Result<Self, DigitGroupsError> {
        if !catalogues.has_table(DIGIT_GROUP_TABLE) {
            return Err(DigitGroupsError::NoTable);
        }
        let class = |key: &'static str| {
            catalogues
                .class_of(DIGIT_GROUP_TABLE, key)
                .ok_or(DigitGroupsError::MissingKey(key))
        };
        let not_a_number = |key: &'static str, value: &str| DigitGroupsError::NotANumber {
            key,
            value: value.to_string(),
        };
        // `pairs` replaces the grouping the other keys name (the grammar's own
        // grouping of a bare digit run), so a directive does not read them.
        match catalogues.class_of(DIGIT_GROUP_TABLE, SPELL_GROUPING) {
            Some("pairs") => return Ok(Self::PAIRS),
            Some(other) => {
                return Err(DigitGroupsError::NotPairs(other.to_string()));
            }
            None => {}
        }
        let size = class(GROUP_SIZE)?;
        let size = size
            .parse::<usize>()
            .map_err(|_| not_a_number(GROUP_SIZE, size))?;
        if size < 3 {
            return Err(DigitGroupsError::SizeUnderThree(size));
        }
        let groups = class(SPELL_GROUPS)?;
        let groups = match groups.parse::<NonZeroUsize>() {
            Ok(groups) => groups,
            Err(error) if *error.kind() == IntErrorKind::Zero => {
                return Err(DigitGroupsError::ZeroGroups);
            }
            Err(_) => return Err(not_a_number(SPELL_GROUPS, groups)),
        };
        let whole_up_to = size
            .checked_mul(groups.get())
            .ok_or(DigitGroupsError::Overflow { size, groups })?;
        let from = match class(GROUP_FROM)? {
            "left" => GroupFrom::Left,
            "right" => GroupFrom::Right,
            other => return Err(DigitGroupsError::NoSuchEnd(other.to_string())),
        };
        Ok(DigitGroups(Grouping::Fewest {
            size,
            from,
            whole_up_to,
        }))
    }

    /// The groups of a digit run, their lengths as equal as they can be:
    /// as many pairs as the run holds, or the fewest groups of up to the
    /// table's size (`1234567890` in groups of up to four from the right is
    /// `123 456 7890`).
    fn split(self, run: &str) -> Vec<String> {
        let digits: Vec<char> = run.chars().collect();
        let (count, from) = match self.0 {
            Grouping::Pairs if digits.len() > 3 => (digits.len() / 2, GroupFrom::Right),
            Grouping::Fewest {
                size,
                from,
                whole_up_to,
            } if digits.len() > whole_up_to => (digits.len().div_ceil(size), from),
            _ => return vec![run.to_string()],
        };
        let (shorter, longer) = (digits.len() / count, digits.len() % count);
        let mut sizes = vec![shorter; count - longer];
        sizes.extend(std::iter::repeat_n(shorter + 1, longer));
        if from == GroupFrom::Left {
            sizes.reverse();
        }
        let mut start = 0;
        sizes
            .into_iter()
            .map(|size| {
                start += size;
                digits[start - size..start].iter().collect()
            })
            .collect()
    }
}

/// The `(boundary, segment)` list for a directive body: one entry per spoken
/// run, a digit run whole. Every character but a break has a kind, and a
/// combining mark stays with the letter before it.
fn segments(body: &str) -> Vec<(Boundary, String)> {
    let mut out: Vec<(Boundary, String)> = Vec::new();
    // The run being accumulated, and whether a word break has been seen since
    // the last segment was closed.
    let mut run: Option<(Kind, Boundary, String)> = None;
    let mut broken = false;

    let flush = |run: &mut Option<(Kind, Boundary, String)>, out: &mut Vec<(Boundary, String)>| {
        if let Some((_, boundary, text)) = run.take() {
            out.push((boundary, text));
        }
    };

    for character in body.chars() {
        if is_break(character) {
            broken = true;
            continue;
        }
        // A combining mark (Unicode general category M) stays with the letter
        // before it, as Unicode's grapheme clusters keep it (`cafe\u{301}`
        // spells its `é` as one letter): a letter spelled is a grapheme
        // cluster, not a word's edge ([`crate::letters::base_of`]).
        if let Some((_, _, text)) = run.as_mut().filter(|(kind, ..)| {
            *kind == Kind::Letter && !broken && crate::letters::is_combining_mark(character)
        }) {
            text.push(character);
            continue;
        }
        let kind = kind_of(character);
        // A same-kind character with no break between extends the current run;
        // symbols never run together, each is spoken on its own.
        if let Some((open_kind, _, text)) = run.as_mut()
            && *open_kind == kind
            && kind != Kind::Symbol
            && !broken
        {
            text.push(character);
            continue;
        }
        let previous = run.as_ref().map(|(kind, _, _)| *kind);
        flush(&mut run, &mut out);
        let boundary = match previous {
            None if out.is_empty() => Boundary::First,
            // A break between two runs is a group boundary, as is the
            // letter/digit alternation inside one block; a symbol beside anything
            // is a plain word gap.
            _ if broken => Boundary::Pause,
            Some(Kind::Symbol) => Boundary::Gap,
            _ if kind == Kind::Symbol => Boundary::Gap,
            None => Boundary::First,
            Some(_) => Boundary::Pause,
        };
        broken = false;
        run = Some((kind, boundary, character.to_string()));
    }
    flush(&mut run, &mut out);
    out
}

/// The quark for one `spell()` body, which holds no paren ([`find`]), or
/// `None` when the body spells nothing (an empty directive, or one of word
/// breaks alone): such a directive has no structure and falls through to
/// ordinary classification.
pub(crate) fn spell_structure(
    body: &str,
    catalogues: &Catalogues,
    groups: DigitGroups,
) -> Option<quark::Node> {
    let items = segments(body);
    if items.is_empty() {
        return None;
    }
    // One `(boundary, group)` per spoken group, a digit run cut into its
    // groups, each after the first behind the pause.
    let groups: Vec<(Boundary, String)> = items
        .into_iter()
        .flat_map(|(boundary, segment)| {
            let split = if segment.chars().next().is_some_and(is_decimal_digit) {
                groups.split(&segment)
            } else {
                vec![segment]
            };
            split.into_iter().enumerate().map(move |(index, group)| {
                (
                    if index == 0 {
                        boundary
                    } else {
                        Boundary::Pause
                    },
                    group,
                )
            })
        })
        .collect();
    Some(spelled(groups, catalogues))
}

/// A directive's groups said from the [`SPELL_NAME_TABLE`], as a
/// `Sequence` of one `Text` per spoken word, its `words` (a value holds no
/// space), which the runtime copies: a letter run the table's words for it, or
/// its letters as spelled letters ([`crate::letters`]: rendered joined by the
/// grammar's letter joiner), each the table's name for it (a letter's lowercase
/// form is its key) or else its capital; a digit group or a mark each
/// character's name, a digit of another script that of the ASCII digit of its
/// value, or, unnamed, the character as written; a
/// [`Boundary::Pause`] is the language's pause, the sound of its
/// `pause_mark` (`spell(ab12-c)` "A-B, one two dash C").
fn spelled(groups: Vec<(Boundary, String)>, catalogues: &Catalogues) -> quark::Node {
    // A character's own name, else, for a digit of another script, the name
    // of the ASCII digit of its value (`７` "seven").
    let name = |character: char| {
        let named = |c: char| catalogues.class_of(SPELL_NAME_TABLE, c.encode_utf8(&mut [0; 4]));
        named(character)
            .or_else(|| {
                decimal_value(character)
                    .and_then(|value| char::from_digit(value, 10))
                    .and_then(named)
            })
            .map_or_else(|| character.to_string(), str::to_string)
    };
    let pause = Linearization::of(catalogues).pause().unwrap_or("");
    let mut words = String::new();
    for (boundary, group) in groups {
        match boundary {
            Boundary::First => {}
            Boundary::Gap => words.push(' '),
            Boundary::Pause => {
                words.push_str(pause);
                words.push(' ');
            }
        }
        let letters = group.starts_with(char::is_alphabetic);
        // A run the table names whole says its words (en `www` "WWW").
        if let Some(run) = catalogues
            .class_of(SPELL_NAME_TABLE, &group.to_lowercase())
            .filter(|_| letters)
        {
            words.push_str(run);
            continue;
        }
        let mut said: Vec<String> = Vec::new();
        for c in group.chars() {
            match said.last_mut() {
                // A combining mark is said with the letter before it, one grapheme
                // cluster.
                Some(before) if letters && crate::letters::is_combining_mark(c) => before.push(c),
                _ if letters => {
                    let named =
                        catalogues.class_of(SPELL_NAME_TABLE, &c.to_lowercase().to_string());
                    // A letter with no one-letter capital stays as written (`ß`).
                    let mut capital = c.to_uppercase();
                    said.push(match (named, capital.next(), capital.next()) {
                        (Some(name), ..) => name.to_string(),
                        (None, Some(upper), None) => upper.to_string(),
                        _ => c.to_string(),
                    });
                }
                _ => said.push(name(c)),
            }
        }
        if letters {
            let marked = said
                .iter()
                .map(|letter| format!("{}{letter}", crate::letters::LETTER))
                .collect::<Vec<_>>()
                .join(&crate::letters::JOIN.to_string());
            words.push_str(&marked);
        } else {
            words.push_str(&said.join(" "));
        }
    }
    words
        .split_whitespace()
        .fold(quark::Node::new("Sequence"), |sequence, word| {
            sequence.child("item", quark::Node::new("Text").field("words", word))
        })
}

/// Every directive in the sentence, left to right, non-overlapping. The scan
/// is a plain substring search: the recognizer is deterministic and total, so
/// an input that is not a directive costs one failed `find` and nothing else.
pub(crate) fn find(sentence: &str, catalogues: &Catalogues, groups: DigitGroups) -> Vec<Directive> {
    let mut out = Vec::new();
    if !sentence.contains(SPELL_OPEN) {
        return out;
    }
    // Code point index of every byte offset that starts one, for the ranges.
    let codepoint_of: Vec<(usize, usize)> = sentence
        .char_indices()
        .enumerate()
        .map(|(index, (byte, _))| (byte, index))
        .collect();
    let codepoint = |byte: usize| -> usize {
        codepoint_of
            .binary_search_by_key(&byte, |(offset, _)| *offset)
            .map(|position| codepoint_of[position].1)
            .unwrap_or_else(|position| position)
    };
    let mut cursor = 0;
    while let Some(relative) = sentence[cursor..].find(SPELL_OPEN) {
        let open = cursor + relative;
        let body_start = open + SPELL_OPEN.len();
        // The body runs to the first paren after the marker. A `(` there is
        // nested, no directive's; a marker that may still open one ends at
        // that `(` or later, so the scan resumes at the first character such a
        // marker could start on and reads each character a bounded number of
        // times.
        let Some(relative_paren) = sentence[body_start..].find(['(', ')']) else {
            break;
        };
        let paren = body_start + relative_paren;
        if sentence[paren..].starts_with('(') {
            cursor = paren + 1 - SPELL_OPEN.len();
            while !sentence.is_char_boundary(cursor) {
                cursor += 1;
            }
            continue;
        }
        if let Some(node) = spell_structure(&sentence[body_start..paren], catalogues, groups) {
            out.push(Directive {
                range: CodepointRange::new(codepoint(open), codepoint(paren + 1)),
                node,
            });
        }
        // A body that spells nothing is not a directive; a later one in the
        // same sentence is still found.
        cursor = paren + 1;
    }
    out
}

/// Spans of a sentence its caller marks as written (a later stage reads
/// them: a phoneme override, a pause tag), in code points: sorted, apart
/// and each holding at least one code point of the sentence. Each is a
/// directive the classifier never reads, copied as written ([`with_written`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WrittenSpans(Vec<CodepointRange>);

impl WrittenSpans {
    /// `ranges` of `sentence`, sorted; `Err` where one is empty, ends past
    /// the sentence or overlaps another.
    pub fn new(sentence: &str, mut ranges: Vec<CodepointRange>) -> Result<Self, crate::Error> {
        ranges.sort_by_key(|range| (range.start, range.end));
        let length = sentence.chars().count();
        let mut end = 0;
        for range in &ranges {
            if range.is_empty() || range.end > length || range.start < end {
                return Err(crate::Error::WrittenSpan { range: *range });
            }
            end = range.end;
        }
        Ok(WrittenSpans(ranges))
    }

    /// The spans, left to right.
    pub fn ranges(&self) -> &[CodepointRange] {
        &self.0
    }
}

/// `directives`, left to right and non-overlapping as `find` gives them,
/// with each of `written`, spans of `sentence` in its code points, that
/// lies outside every directive, as a `Text` of its written words, which
/// the runtime copies as written; one inside a directive is the
/// directive's.
pub fn with_written(
    sentence: &str,
    directives: Vec<Directive>,
    written: &[CodepointRange],
) -> Vec<Directive> {
    if written.is_empty() {
        return directives;
    }
    let overlaps = |a: CodepointRange, b: CodepointRange| a.start < b.end && b.start < a.end;
    let found: Vec<Directive> = written
        .iter()
        .filter(|range| {
            !directives
                .iter()
                .any(|directive| overlaps(directive.range, **range))
        })
        .map(|range| Directive {
            range: *range,
            node: quark::Node::new("Text").field("words", range.slice(sentence).as_bytes()),
        })
        .collect();
    let mut out = directives;
    out.extend(found);
    out.sort_by_key(|directive| directive.range.start);
    out
}

/// The sentence with every directive's characters replaced by spaces, ONE per
/// character, so that code point indices — which every span in the analysis
/// is expressed in — are identical in both strings. Byte offsets are not, and
/// nothing downstream may assume they are: the classifier is given this
/// string and derives its own byte-to-code-point map from it.
pub(crate) fn mask(sentence: &str, directives: &[Directive]) -> String {
    if directives.is_empty() {
        return sentence.to_string();
    }
    // `find` returns the directives left to right and non-overlapping, so
    // one cursor walks them beside the characters.
    let mut out = String::with_capacity(sentence.len());
    let mut ranges = directives.iter().map(|found| found.range).peekable();
    for (index, character) in sentence.chars().enumerate() {
        while ranges.next_if(|range| range.end <= index).is_some() {}
        let inside = ranges.peek().is_some_and(|range| range.start <= index);
        out.push(if inside { ' ' } else { character });
    }
    out
}

#[cfg(test)]
mod tests;
