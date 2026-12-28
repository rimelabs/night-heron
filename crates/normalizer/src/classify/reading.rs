//! A sentence as its classifier reads it ([`Reading`]): folded, its
//! directives masked, each email's end cut and its paired quotation marks
//! taken out, one code point per code point.

use super::refusal;
use crate::grammar::Grammar;
use night_heron_structure::catalogue::Catalogues;
use night_heron_structure::envelope::*;

/// The sentence's directives, left to right, with the spans its caller
/// marks as written (`written`, in its code points).
pub(super) fn directives(
    grammar: &Grammar,
    sentence: &str,
    written: &[CodepointRange],
) -> Vec<crate::directive::Directive> {
    let directives = crate::directive::find(
        sentence,
        grammar.catalogues(),
        grammar.verbalizer().tables().digit_groups(),
    );
    crate::directive::with_written(sentence, directives, written)
}

/// A sentence as its classifier reads it, found once and read by every
/// search of it, of a piece of it and of a region read on its own: one
/// code point per code point, so every code point index still indexes the
/// sentence.
pub(super) struct Reading {
    /// The sentence folded ([`crate::whitespace::fold`]),
    /// every directive's characters masked to spaces ([`crate::directive`]),
    /// each email's end cut ([`email_ends`]) and each quotation mark that
    /// opens or closes a quotation taken out
    /// ([`crate::quotation::Quotations::take_paired`]).
    chars: Vec<char>,
    /// Its directives, left to right.
    pub(super) directives: Vec<crate::directive::Directive>,
    /// The marks it reads as spaces, by code point, put back as the
    /// sentence's own: the email ends' full stops and the paired quotation
    /// marks.
    stops: Vec<(usize, char)>,
    /// Its words outside its directives ([`written_word_ranges`]), the words
    /// [`read_around_unreadable`] halves and [`sentence_compositions`]
    /// counts.
    pub(super) words: Vec<CodepointRange>,
    /// Its quotation marks and apostrophes, decided once.
    pub(super) quotations: crate::quotation::Quotations,
    /// What the shape rules read of it ([`refusal::Facts`]).
    pub(super) facts: refusal::Facts,
}

impl Reading {
    /// `sentence` as `grammar`'s classifier reads it, with the spans its
    /// caller marks as written (`written`, in its code points), its marks
    /// those of `linearization`'s language. Which quotation marks
    /// pair is decided on the folded sentence, directives and all, so a
    /// masked directive turns no mark into a quotation mark
    /// (`spell(NASA)'s`).
    pub(super) fn of(
        grammar: &Grammar,
        linearization: crate::normalize::Linearization<'_>,
        sentence: &str,
        written: &[CodepointRange],
    ) -> Reading {
        // A directive's body is read as written (`spell(ab12‐é)` spells its
        // U+2010), so directives are found in the sentence itself; the fold is
        // what the classifier reads around them.
        let directives = directives(grammar, sentence, written);
        let folded = crate::whitespace::fold(sentence);
        let quotations =
            crate::quotation::Quotations::of(&folded.chars().collect::<Vec<_>>(), linearization);
        let mut chars: Vec<char> = crate::directive::mask(&folded, &directives)
            .chars()
            .collect();
        let words = written_word_ranges(&chars);
        let mut stops: Vec<(usize, char)> = email_ends(&mut chars, grammar.catalogues())
            .into_iter()
            .map(|at| (at, '.'))
            .collect();
        stops.extend(quotations.take_paired(&mut chars));
        stops.sort_unstable();
        let facts = refusal::Facts::of(&chars, &quotations, linearization);
        Reading {
            chars,
            directives,
            stops,
            words,
            quotations,
            facts,
        }
    }

    /// The classifier's input for `range` of the sentence, with each of
    /// `blank` read as spaces: its directives, its text and its stops, by
    /// code point of `range`.
    pub(super) fn input(
        &self,
        range: CodepointRange,
        blank: &[CodepointRange],
    ) -> (Vec<crate::directive::Directive>, String, Vec<(usize, char)>) {
        let blanked = |at: usize| {
            blank
                .iter()
                .any(|blank| blank.start <= at && at < blank.end)
        };
        let text = (range.start..range.end)
            .map(|at| if blanked(at) { ' ' } else { self.chars[at] })
            .collect();
        // A piece or region holds a directive whole or not at all: pieces are
        // parted at directives and regions close over them.
        debug_assert!(self.directives.iter().all(|found| {
            found.range.end <= range.start
                || range.end <= found.range.start
                || range.start <= found.range.start && found.range.end <= range.end
        }));
        let directives = self
            .directives
            .iter()
            .filter(|found| range.start <= found.range.start && found.range.end <= range.end)
            .map(|found| crate::directive::Directive {
                range: CodepointRange::new(
                    found.range.start - range.start,
                    found.range.end - range.start,
                ),
                node: found.node.clone(),
            })
            .collect();
        let stops = self
            .stops
            .iter()
            .filter(|(at, _)| range.start <= *at && *at < range.end && !blanked(*at))
            .map(|&(at, mark)| (at - range.start, mark))
            .collect();
        (directives, text, stops)
    }
}

/// The table of a grammar's tables file whose keys are the top-level
/// domains IANA delegates, lowercase (`com`, `ca`, `рф`), which
/// `email_ends` reads: the last labels of the Public Suffix List's ICANN
/// section, the same table the grammar reads a host's last label from. Each
/// is of class `delegated`, or of [`WORD_DOMAIN`] where the language writes it
/// as a common word too. Required: tables without it are refused where they
/// load.
pub const TOP_LEVEL_DOMAIN_TABLE: &str = "top_level_domain_table";

/// The class of the [`TOP_LEVEL_DOMAIN_TABLE`] for a domain that is a common
/// word of the language too (en `it`, `so`).
pub const WORD_DOMAIN: &str = "word";

/// The last labels a host may end in that no one delegates, kept for
/// private or special use: the single labels of IANA's Special-Use Domain
/// Names registry (RFC 6761, RFC 6762, RFC 7686, RFC 9476;
/// https://www.iana.org/assignments/special-use-domain-names), and
/// `internal` (ICANN Board resolution 2024.07.29.06).
const SPECIAL_USE_DOMAINS: [&str; 8] = [
    "alt",
    "example",
    "internal",
    "invalid",
    "local",
    "localhost",
    "onion",
    "test",
];

/// Where an email's host runs on past its last top-level domain, a
/// delegated one ([`TOP_LEVEL_DOMAIN_TABLE`]) or one for private or special
/// use ([`SPECIAL_USE_DOMAINS`]: `admin@db.dev.local` ends in `local`), the
/// next word glued to it by a dot, that dot made a space
/// (`a@mail.utoronto.ca.and` read as `a@mail.utoronto.ca and`): an email's
/// host ends in such a domain, and the classifier reads its last label as
/// any letter run. A host is
/// the letters and digits of any script written with spaces
/// ([`crate::normalize::spaced_word_char`]), `-` and `.`
/// (`info@münchen.de.Danach`, `josé@correo.mx.y`), so a word of a script
/// written without them ends it (ja `a@x.co.jpへ`), and a label
/// is looked up in its Unicode lowercase, as IDNA maps a host's capitals
/// (`.DE`, `.РФ`). Returns the positions of the cut dots the sentence says as
/// a full stop: each before a letter, unless the dot ends no sentence there
/// ([`refusal::name_stop`]: `a@example.com.Then`, de `x@firma.de.Termin`; not
/// `a@example.com.then`, whose cut dot is a silent space).
pub(super) fn email_ends(chars: &mut [char], catalogues: &Catalogues) -> Vec<usize> {
    let top_level = |label: &str| {
        let label = label.to_lowercase();
        SPECIAL_USE_DOMAINS.contains(&label.as_str())
            || catalogues
                .class_of(TOP_LEVEL_DOMAIN_TABLE, &label)
                .is_some()
    };
    let mut stops = Vec::new();
    let letter_or_digit = crate::normalize::spaced_word_char;
    // A host holds letters with their marks (hi `उदाहरण.भारत`'s vowel signs).
    let in_host = |c: &char| {
        letter_or_digit(*c) || crate::letters::extends_word(*c) || matches!(c, '-' | '.')
    };
    let mut at = 1;
    while at < chars.len() {
        let before = chars[..at].iter().rev().copied();
        if chars[at] != crate::normalize::ADDRESS_SYNTAX.email
            || !crate::letters::base_of(before).is_some_and(letter_or_digit)
        {
            at += 1;
            continue;
        }
        let start = at + 1;
        let length = chars[start..].iter().take_while(|c| in_host(c)).count();
        let host: String = chars[start..start + length].iter().collect();
        let labels: Vec<&str> = host.trim_end_matches('.').split('.').collect();
        if !labels.last().is_some_and(|label| top_level(label)) {
            // The last such label after the first, the host kept two labels.
            if let Some(kept) = (1..labels.len()).rev().find(|&i| top_level(labels[i])) {
                let dot = labels[..=kept]
                    .iter()
                    .map(|label| label.chars().count() + 1)
                    .sum::<usize>()
                    - 1;
                let cut = CodepointRange::new(start + dot, start + dot + 1);
                if chars.get(cut.end).is_some_and(|c| c.is_alphabetic())
                    && !refusal::name_stop(cut, chars)
                {
                    stops.push(cut.start);
                }
                chars[cut.start] = ' ';
            }
        }
        at = start + length;
    }
    stops
}

/// The words of `chars` for finding what no path reads: the runs between
/// whitespace, each cut further before and after every letter or digit of a
/// script written without spaces ([`crate::normalize::spaced_word_char`]),
/// where nothing else parts its words (`Price ~20years`: `Price`, `~20years`;
/// ja `価格～20年`: `価`, `格`, `～20`, `年`). A combining mark, or another
/// character a word boundary passes over ([`crate::letters::extends_word`]),
/// stays with the letter it follows (ja `か\u{3099}き`: `か\u{3099}`, `き`).
pub(super) fn written_word_ranges(chars: &[char]) -> Vec<CodepointRange> {
    let unspaced = |c: char| c.is_alphanumeric() && !crate::normalize::spaced_word_char(c);
    let mut words = Vec::new();
    let mut start: Option<usize> = None;
    // The base of the characters before `at` ([`crate::letters::base_of`]).
    let mut base: Option<char> = None;
    for (at, &c) in chars.iter().enumerate() {
        let mark = crate::letters::extends_word(c);
        let breaks_before =
            c.is_whitespace() || !mark && (unspaced(c) || base.is_some_and(unspaced));
        if !mark {
            base = Some(c);
        }
        if breaks_before && let Some(begun) = start.take() {
            words.push(CodepointRange::new(begun, at));
        }
        if !c.is_whitespace() && start.is_none() {
            start = Some(at);
        }
    }
    if let Some(begun) = start {
        words.push(CodepointRange::new(begun, chars.len()));
    }
    words
}

#[cfg(test)]
mod tests;
