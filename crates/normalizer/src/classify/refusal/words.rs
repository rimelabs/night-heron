//! The shape rules' reading of words: a sentence's words, and where a
//! path cuts one at an apostrophe between its pieces.

use super::super::paths::{ParsedPath, TokenKind};
use super::marks::digit;
use super::node;
use crate::normalize::Linearization;
use night_heron_quark as quark;
use night_heron_structure::envelope::CodepointRange;

/// Whether a structure among a path's outermost `nodes` (each its type and
/// code points) that reads the number before `word` of `chars`, glued to it
/// or after a space, ends at `at` inside the word: its unit or meridiem may
/// be written against the next word (`10amEST`, `100 mls`), so the word is
/// not cut there. A code takes neither (`x2reque` of `x2request`, `10ap` of
/// `10app`).
pub(super) fn number_ends<'n>(
    chars: &[char],
    word: &CodepointRange,
    at: usize,
    mut nodes: impl Iterator<Item = (&'n str, CodepointRange)>,
) -> bool {
    let before = chars[..word.start].iter().rev();
    let spaces = before.take_while(|c| c.is_whitespace()).count().min(1);
    let number = word.start.checked_sub(spaces + 1);
    number.is_some_and(|number| {
        digit(&chars[number])
            && nodes.any(|(type_name, range)| {
                type_name != "Identifier" && range.end == at && range.start <= number
            })
    })
}

/// The code point ranges of the pieces `path` reads, grouped with the pieces
/// they may meet: its tokens, and the members of each of its nodes.
fn sibling_pieces(
    path: &ParsedPath,
    codepoints: &impl Fn(quark::ByteRange) -> CodepointRange,
) -> Vec<Vec<CodepointRange>> {
    fn members(
        node: &quark::Node,
        codepoints: &impl Fn(quark::ByteRange) -> CodepointRange,
        groups: &mut Vec<Vec<CodepointRange>>,
    ) {
        let span =
            |child: &quark::Node| codepoints(child.span.expect("a parsed path's nodes read spans"));
        groups.push(node.children().map(span).collect());
        for child in node.children() {
            members(child, codepoints, groups);
        }
    }
    let mut groups = vec![path.tokens.iter().map(|token| token.range).collect()];
    for token in &path.tokens {
        if let TokenKind::Node(node) = &token.kind {
            members(node, codepoints, &mut groups);
        }
    }
    groups
}

/// Whether the apostrophe at `at` joins a structure `path` reads to one of
/// the language's own clitics: a node before its possessive suffix
/// ([`crate::normalize::POSSESSIVE_SUFFIX`], en `IV's` "the fourth's"), or
/// one after an elided word ([`crate::normalize::ELIDED_PREFIXES`], fr
/// `l'OTAN`, it `dell'ONU`).
fn joins_clitic(
    path: &ParsedPath,
    at: usize,
    possessive: bool,
    linearization: Linearization<'_>,
) -> bool {
    let before = path.tokens.iter().find(|token| token.range.end == at);
    let after = path.tokens.iter().find(|token| token.range.start == at + 1);
    match before.map(|token| &token.kind) {
        Some(TokenKind::Node(_)) => possessive,
        Some(TokenKind::Word(word)) => node(after).is_some() && linearization.elided_prefix(word),
        _ => false,
    }
}

/// The apostrophes inside a word where two pieces of `path` meet
/// ([`sibling_pieces`]; `Haven` `'` `t`): an apostrophe between two letters
/// is a letter of the word in every language that writes one (UAX #29,
/// WB6 and WB7), so a path that cuts a word there reads its pieces as words
/// or codes of their own. One that joins a structure to a clitic cuts no
/// word ([`joins_clitic`]), nor does one a node keeps inside it (`II's`, its
/// `'s` a suffix).
pub(in crate::classify) fn word_cuts(
    path: &ParsedPath,
    codepoints: &impl Fn(quark::ByteRange) -> CodepointRange,
    linearization: Linearization<'_>,
    in_word: impl Fn(usize) -> bool,
    before_possessive: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let mut cuts = Vec::new();
    for group in sibling_pieces(path, codepoints) {
        for left in &group {
            let meet = left.end;
            if meet > 0 && group.iter().any(|right| right.start == meet) {
                cuts.extend([meet - 1, meet]);
            }
        }
    }
    if cuts.is_empty() {
        return cuts;
    }
    // An apostrophe between two letters (`It's`, `Haven't`, `O’Brien`), as
    // the sentence's quotation marks decide it (`in_word`), is a letter of
    // the word, never a mark of its own.
    cuts.retain(|&at| in_word(at) && !joins_clitic(path, at, before_possessive(at), linearization));
    cuts.sort_unstable();
    cuts.dedup();
    cuts
}

/// The words of `chars`: each run of two or more letters
/// ([`crate::normalize::word_letter`]), parted where an identifier's words
/// meet ([`crate::normalize::identifier_boundary`]).
pub(in crate::classify) fn words(chars: &[char]) -> Vec<CodepointRange> {
    let letters: Vec<bool> =
        crate::normalize::word_letter_flags(None, chars.iter().copied()).collect();
    let mut words = Vec::new();
    let mut end = 0;
    for run in letters.chunk_by(|left, right| *left && *right) {
        let mut start = end;
        end += run.len();
        for at in start + 1..=end {
            if at == end || crate::normalize::identifier_boundary(chars, at) {
                if at - start > 1 {
                    words.push(CodepointRange::new(start, at));
                }
                start = at;
            }
        }
    }
    words
}
