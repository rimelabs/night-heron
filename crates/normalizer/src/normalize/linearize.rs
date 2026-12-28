//! The spoken sentence from the sentence layer ([`linearize`]): each
//! span's outcome and the words and marks between them, joined as the
//! grammar's [`Linearization`] says, as pieces ([`SpokenPiece`]).

use super::joining_rules::{Attachment, Joined, Linearization, Role, Roles, written_glue};
use super::words::{
    ends_sentence, identifier_boundary, leading_word_letters, spaced_word_char,
    trailing_word_letters,
};
use crate::letters::{base_of, last_base};
use night_heron_structure::envelope::*;

/// Whether `token` is a directive that bypassed the classifier: a span
/// whose chosen candidate is a directive's.
fn bypassed_directive(analysis: &SentenceAnalysis, token: &SentenceToken) -> bool {
    let SentenceToken::Span { span_index, .. } = token else {
        return false;
    };
    analysis.spans[*span_index]
        .chosen()
        .is_some_and(|chosen| chosen.source.tier == CandidateTier::Directive)
}

/// Whether `written` writes as one word the letters `before` ends with and
/// those `after` begins with (`m` and `ü` of `münchen`; not `H` and `ml` of
/// `html`, whose `ht` is spelled, nor `P` and `Tokyo` of `JPTokyo`), and
/// nowhere writes them apart (`a` and `b` of `ab a b`).
pub(super) fn one_word(written: &str, before: &str, after: &str) -> bool {
    let (left, right) = (
        trailing_word_letters(before),
        leading_word_letters(before, after),
    );
    let word: Vec<char> = left.chars().chain(right.chars()).collect();
    let words: Vec<&str> = written.split_whitespace().collect();
    let apart = words
        .windows(2)
        .any(|pair| pair[0].ends_with(left) && pair[1].starts_with(right));
    !left.is_empty()
        && !right.is_empty()
        && !identifier_boundary(&word, left.chars().count())
        && written.contains(&String::from_iter(&word))
        && !apart
}

/// Whether a piece of `span`'s reading kept as written, a word of its own,
/// begins with the letters `after` does or ends with those `before` does: a
/// cut between two pieces (`m`, `ü`, `nchen.de`), not between two words one
/// structure says (`foodnetwork.com` "food network dot com").
pub(super) fn cuts_word(span: &AnalyzedSpan, before: &str, after: &str) -> bool {
    use night_heron_structure::node::{Core, Text};
    let Some(Core::Sequence(sequence)) = span.chosen().map(|chosen| &chosen.node.core) else {
        return false;
    };
    let first = |text: &str| leading_word_letters("", text).to_string();
    let last = |text: &str| trailing_word_letters(text).to_string();
    let (left, right) = (last(before), first(after));
    sequence.items.iter().any(|item| {
        let Core::Text(Text {
            words: Some(words), ..
        }) = &item.core
        else {
            return false;
        };
        let (start, end) = (first(words), last(words));
        !start.is_empty() && start == right || !end.is_empty() && left.ends_with(&end)
    })
}

/// One piece of the spoken sentence: a token's spoken text with the code
/// points of the written sentence it speaks, or a separator between two
/// tokens, from none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpokenPiece {
    /// The spoken text.
    pub text: String,
    /// The code points of the written sentence it speaks; `None` for a
    /// separator.
    pub range: Option<CodepointRange>,
}

/// Words from the sentence layer: spans speak their outcome (or, under
/// `ShipWrittenForm`, their written form from offsets); marks speak their
/// sound per the tables above and attach as prose; directives pass
/// verbatim; words are separated as `linearization` says.
pub fn linearize(analysis: &SentenceAnalysis, linearization: Linearization<'_>) -> String {
    linearize_pieces(analysis, linearization)
        .iter()
        .map(|piece| piece.text.as_str())
        .collect()
}

/// Whether the token at `at` is a mark that joins a compound
/// ([`Linearization::joins`]), a mark or a region of its own that says no
/// word, glued between a span and a word (`19th-century`).
pub(super) fn joins_compound(
    analysis: &SentenceAnalysis,
    at: usize,
    linearization: Linearization<'_>,
) -> bool {
    let tokens = &analysis.tokens;
    let (Some(before @ SentenceToken::Span { .. }), Some(after)) = (
        at.checked_sub(1).and_then(|index| tokens.get(index)),
        tokens.get(at + 1),
    ) else {
        return false;
    };
    let SentenceToken::Word { text: word, .. } = after else {
        return false;
    };
    let range = tokens[at].range();
    let mark = match &tokens[at] {
        SentenceToken::Punctuation { mark, .. } => mark.as_str(),
        SentenceToken::Span { span_index, .. } if says_no_word(&analysis.spans[*span_index]) => {
            range.slice(&analysis.input)
        }
        _ => return false,
    };
    // A word's apostrophe the classifier decided (`IV's`) joins as a
    // compound mark does.
    let apostrophe = matches!(
        &tokens[at],
        SentenceToken::Punctuation {
            role: Some(MarkRole::Apostrophe),
            ..
        }
    );
    before.range().end == range.start
        && after.range().start == range.end
        && (linearization.joins(Joined::Read, mark, word) || apostrophe)
}

/// Whether a region says no word: nothing, or marks alone (`-` the pause
/// ","), never a reading of its mark (`-` "to").
fn says_no_word(span: &AnalyzedSpan) -> bool {
    match &span.outcome {
        Outcome::Spoken { words } => words
            .iter()
            .all(|word| !word.text.chars().any(char::is_alphanumeric)),
        _ => true,
    }
}

/// Whether a token is a region spoken as a bare number of a row
/// ([`Linearization::row_number`]), or as a Sequence whose last item
/// (`last`) or first item is one (`4,210` before `5,118 22 46`).
fn number_span(
    analysis: &SentenceAnalysis,
    token: &SentenceToken,
    last: bool,
    linearization: Linearization<'_>,
) -> bool {
    use night_heron_structure::node::Core;
    match token {
        SentenceToken::Span { span_index, .. } => {
            let span = &analysis.spans[*span_index];
            span.spoken_choice()
                .is_some_and(|chosen| match &chosen.node.core {
                    Core::Sequence(sequence) => {
                        let end = if last {
                            sequence.items.last()
                        } else {
                            sequence.items.first()
                        };
                        end.is_some_and(|item| linearization.row_number(item))
                    }
                    _ => linearization.row_number(&chosen.node),
                })
        }
        _ => false,
    }
}

/// A region whose chosen reading is one word as written and a mark the
/// sentence writes after it (`p` `.`, `art` `.`): the word, then that mark,
/// where the text after the region goes on with a space and a word or an
/// opening mark, or ends (`Lampropeltis p. pyromelana`, `modern art. Then`,
/// `b. (4 pts.)`, `No.”`); before anything else (`p. 830`) and after several
/// letters or words (`non-U.S. citizens`) the mark stays silent, as its
/// reading says. `None` when the reading says anything else, a mark sounds,
/// the mark is not written there, or it is a full stop that ends no sentence
/// of the language ([`Linearization::shares_stop`]).
fn written_region(
    span: &AnalyzedSpan,
    after: &[char],
    spoken: &[SpokenWord],
    linearization: Linearization<'_>,
) -> Option<String> {
    use night_heron_structure::node::Core;
    let chosen = &span.chosen()?.node;
    let Core::Sequence(sequence) = &chosen.core else {
        return None;
    };
    if !chosen.attachments.is_empty() {
        return None;
    }
    let mut words: Vec<&str> = Vec::new();
    let mut last = None;
    for item in &sequence.items {
        let Core::Text(item_text) = &item.core else {
            return None;
        };
        let plain = item.attachments.is_empty()
            && item_text.written.is_none()
            && item_text.expansion.is_none()
            && item_text.spelled.is_empty()
            && item_text.reading.is_none();
        last = match (&item_text.words, &item_text.symbol) {
            (Some(written), None) if plain => {
                words.extend(written.split_whitespace());
                None
            }
            // A mark said as written stays; a silent one says nothing; one
            // said otherwise (`/` "slash") is no word as written.
            (None, Some(mark)) if plain => match linearization.mark_sound(mark) {
                None => Some(mark.as_str()),
                Some(Some(sound)) if sound == mark => Some(mark.as_str()),
                Some(None) => None,
                Some(Some(_)) => return None,
            },
            _ => return None,
        };
    }
    let mark = last.filter(|mark| linearization.shares_stop(mark))?;
    if words.len() != 1
        || !spoken
            .iter()
            .map(|word| word.text.as_str())
            .eq(words.iter().copied())
    {
        return None;
    }
    // The text ends (`No.”`), or goes on after a space with a word or a mark
    // that opens what follows (`b. (4 pts.)`).
    let ends = ends_text(after.iter().copied());
    let goes_on = after.first().is_some_and(|c| c.is_whitespace())
        && after.iter().find(|c| !c.is_whitespace()).is_some_and(|&c| {
            c.is_alphabetic()
                || matches!(
                    linearization.role_of(c.encode_utf8(&mut [0; 4])),
                    Some(Role::Next | Role::Between)
                )
        });
    (ends || goes_on).then(|| format!("{}{mark}", linearization.join(words)))
}

/// [`linearize`]'s sentence as pieces, in order: concatenated, they are
/// the spoken sentence, and each spoken token keeps the range it came
/// from.
pub(super) fn linearize_pieces(
    analysis: &SentenceAnalysis,
    linearization: Linearization<'_>,
) -> Vec<SpokenPiece> {
    let mut out: Vec<SpokenPiece> = Vec::new();
    let mut attachment = Attachment::default();
    let input: Vec<char> = analysis.input.chars().collect();
    // The token whose piece is the last of `out`: a join appends to that piece
    // only when it is the token right before the joining one.
    let mut last_token: Option<usize> = None;
    for (at, token) in analysis.tokens.iter().enumerate() {
        let adjacent = last_token.is_some_and(|last| last + 1 == at);
        // A mark that joins a compound (`compound_hyphen`), glued between a
        // read span and the word after it, joins them, never the pause
        // (`19th-century` "nineteenth-century", `14ft-long`), whether the
        // sentence keeps it a mark or a region of its own; before a span it
        // stays the pause of a label (`linux-micro-02a`), and a region that
        // chose to say it as a word keeps that word (`10am-noon` "ten A-M to
        // noon").
        if joins_compound(analysis, at, linearization)
            && let Some(previous) = out.last_mut().filter(|_| adjacent)
        {
            previous.text.push_str(token.range().slice(&analysis.input));
            let end = token.range().end;
            previous.range = previous
                .range
                .map(|spoken| CodepointRange::new(spoken.start, end));
            attachment.next = true;
            last_token = Some(at);
            continue;
        }
        // A bare number of a row (`numbers_in_rows`) right after another, a
        // space alone between them, follows the pause.
        if linearization.parts_rows() && number_span(analysis, token, false, linearization) {
            let after_number = at.checked_sub(1).is_some_and(|before| {
                let before = &analysis.tokens[before];
                number_span(analysis, before, true, linearization)
                    && input
                        .get(before.range().end..token.range().start)
                        .is_some_and(|gap| !gap.is_empty() && gap.iter().all(|c| c.is_whitespace()))
            });
            if let (true, Some(pause), Some(previous)) = (
                after_number,
                linearization.pause(),
                out.last_mut().filter(|_| adjacent),
            ) {
                previous.text.push_str(pause);
            }
        }
        // A token's piece, with the roles that decide how it attaches
        // ([`Roles`]): a mark's own, else its sound's (`-` ","), a region's of
        // the words it is spoken as ([`MARK_TABLE`]), a closing mark's for a
        // clitic after a directive; none for anything else.
        // The side of the quotation a quotation mark written as the text writes
        // it stands on ([`MarkRole::OpensQuotation`],
        // [`MarkRole::ClosesQuotation`]).
        let mut quotation: Option<MarkRole> = None;
        let (piece, roles) = match token {
            // A clitic glued to a directive before it (`'s` of `{l1Iv}'s`, the
            // override taken as written), which the classifier did not read with
            // it, hugs it.
            SentenceToken::Word { text, range, .. } => {
                let clitic = text
                    .chars()
                    .next()
                    .is_some_and(|first| linearization.apostrophe_char(first))
                    && at.checked_sub(1).is_some_and(|before| {
                        let before = &analysis.tokens[before];
                        before.range().end == range.start && bypassed_directive(analysis, before)
                    });
                (text.clone(), Roles::of(clitic.then_some(Role::Previous)))
            }
            SentenceToken::Punctuation {
                mark,
                range,
                role: quote,
                ..
            } => {
                // A word's apostrophe stays written, joining the word before it to
                // the one after (`IV's` "the fourth's"); a backquote typed for one
                // stays silent (`It`s`).
                if *quote == Some(MarkRole::Apostrophe)
                    && let Some(previous) = out.last_mut().filter(|_| adjacent)
                {
                    previous.text.push_str(mark);
                    previous.range = previous
                        .range
                        .map(|spoken| CodepointRange::new(spoken.start, range.end));
                    attachment.next = true;
                    last_token = Some(at);
                    continue;
                }
                // A quotation mark the sentence pairs is written as the text writes
                // it, whatever its sound, curly or straight (`'The Long Con'`,
                // `‘fine’`).
                if matches!(
                    quote,
                    Some(MarkRole::OpensQuotation | MarkRole::ClosesQuotation)
                ) {
                    quotation = *quote;
                    (mark.clone(), Roles::of(Some(Role::Between)))
                } else {
                    match linearization.mark_sound(mark) {
                        Some(Some(sound)) => (
                            sound.to_string(),
                            Roles::of(
                                linearization
                                    .role_of(mark)
                                    .or_else(|| linearization.role_of(sound)),
                            ),
                        ),
                        Some(None) => continue,
                        None => (mark.clone(), Roles::of(linearization.role_of(mark))),
                    }
                }
            }
            SentenceToken::Directive { text, .. } => (text.clone(), Roles::default()),
            SentenceToken::Span {
                span_index, range, ..
            } => {
                let span = &analysis.spans[*span_index];
                match &span.outcome {
                    // A region attaches as the words it is spoken as: one that opens
                    // with a sound attaching to the word before it (a postal code's
                    // pause, ", three eight one oh five") hugs that word, and a region
                    // that is one mark (a written `[`) attaches as that mark.
                    Outcome::Spoken { words } => (
                        written_region(span, &input[range.end..], words, linearization)
                            .unwrap_or_else(|| {
                                let written = range.slice(&analysis.input);
                                linearization.join_pieces(
                                    words.iter().map(|w| w.text.as_str()),
                                    written,
                                    |before, after| {
                                        one_word(written, before, after)
                                            && cuts_word(span, before, after)
                                    },
                                )
                            }),
                        Roles::of_words(
                            &words
                                .iter()
                                .map(|word| word.text.as_str())
                                .collect::<Vec<_>>(),
                            |word| linearization.role_of(word),
                        ),
                    ),
                    Outcome::Unverbalizable { .. } | Outcome::Pending => {
                        (range.slice(&analysis.input).to_string(), Roles::default())
                    }
                }
            }
        };
        if piece.is_empty() {
            continue;
        }
        let piece = match sentence_stop(analysis, token, &input, linearization) {
            Some(stop) if !piece.ends_with(&stop) => piece + &stop,
            _ => piece,
        };
        // A quotation mark is written as it is in the text, glued to the sides
        // it is glued to there; one that opens or closes a quotation hugs only
        // the side it quotes (`"y"/3` "\"y\" slash three").
        let glue = roles.quotes().then(|| {
            let (before, after) = written_glue(&input, token.range().start);
            match quotation {
                Some(MarkRole::OpensQuotation) => (false, after),
                Some(MarkRole::ClosesQuotation) => (before, false),
                _ => (before, after),
            }
        });
        let attach = attachment.attaches(roles, glue);
        // A mark that attaches to the previous word has no previous word at the
        // start of a sentence, so it is dropped: a leading dialogue dash is a
        // mark (a pause), never a minus sign, and is silent in the spoken form.
        if out.is_empty() && attach && matches!(token, SentenceToken::Punctuation { .. }) {
            continue;
        }
        if let Some(previous) = out.last().filter(|_| !attach) {
            let start = previous.range.map_or(token.range().start, |r| r.start);
            let written = CodepointRange::new(start, token.range().end);
            // Apart in writing: whitespace between them, or, after a word, a mark
            // the spoken text leaves silent, between the pieces or ending the
            // written text of the one before (`A/B`, `Vol.XII`; not `(;^ω^)`,
            // whose `^` follows a mark).
            let written_apart = previous.range.is_none_or(|spoken| {
                let between = &input[spoken.end..token.range().start.max(spoken.end)];
                let written_last = base_of(input[spoken.start..spoken.end].iter().rev().copied());
                let silent_mark = between
                    .iter()
                    .copied()
                    .chain(written_last)
                    .any(|c| !spaced_word_char(c));
                between.iter().any(|c| c.is_whitespace())
                    || silent_mark && last_base(&previous.text).is_some_and(spaced_word_char)
            });
            let separator = linearization.separator(&previous.text, &piece, written_apart, || {
                one_word(written.slice(&analysis.input), &previous.text, &piece)
            });
            if !separator.is_empty() {
                out.push(SpokenPiece {
                    text: separator.to_string(),
                    range: None,
                });
            }
        }
        out.push(SpokenPiece {
            text: piece,
            range: Some(token.range()),
        });
        last_token = Some(at);
    }
    out
}

/// Whether the text after a region holds only spaces, quotation marks and
/// closing punctuation (`No.”`, `Inc.)`, `Inc.'`, de `usw.“`, `Inc.]`): the
/// text ends there, so each of them closes, whichever way it faces, which
/// is why the marks are read by their Unicode class and not by the side
/// [`MARK_TABLE`] says they hug (de `“` opens).
fn ends_text(mut after: impl Iterator<Item = char>) -> bool {
    static CLOSING: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[\s\p{Pe}\p{Pf}]$").expect("a valid class")
    });
    after.all(|c| {
        crate::quotation::is_quotation_mark(c) || CLOSING.is_match(c.encode_utf8(&mut [0; 4]))
    })
}

/// A spoken span that ends the text, closing brackets and quotation marks
/// aside, with a mark that ends a sentence (Unicode Sentence_Terminal),
/// which its reading consumed (`Acme Inc.`, `(Silicon Storage Technology,
/// Inc.)`, de `usw.`), ends the spoken sentence with that mark, written as a
/// mark token says it. Inside the text (`Mr. Smith`) the mark stays the
/// span's, as does a full stop that ends no sentence of the language
/// ([`Linearization::shares_stop`]).
fn sentence_stop(
    analysis: &SentenceAnalysis,
    token: &SentenceToken,
    input: &[char],
    linearization: Linearization<'_>,
) -> Option<String> {
    let SentenceToken::Span {
        span_index, range, ..
    } = token
    else {
        return None;
    };
    if !matches!(analysis.spans[*span_index].outcome, Outcome::Spoken { .. }) {
        return None;
    }
    let ends = ends_text(input[range.end..].iter().copied());
    let mark = range
        .slice(&analysis.input)
        .chars()
        .last()
        .map(String::from)
        .filter(|mark| ends && ends_sentence(mark) && linearization.shares_stop(mark))?;
    match linearization.mark_sound(&mark) {
        Some(sound) => sound.map(String::from),
        None => Some(mark),
    }
}

#[cfg(test)]
mod tests;
