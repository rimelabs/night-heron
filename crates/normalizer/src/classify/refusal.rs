//! The one place the runtime removes a reading before the span scorer reads
//! it: a path of the n best, a region's candidate, or the arcs of the
//! lattice that read a mark. Every removal names its [`Refusal`], a rule
//! about the reading's own written shape or structure that holds whatever
//! the words around it say. A preference of context has no [`Refusal`]: the
//! grammar's weights order the readings and the span scorer chooses. A
//! search again without glued points (`search_without_glued_points`)
//! replaces a listing whole. A path of it that leaves unsaid what the first
//! listing said ([`Refusal::UnsaidMark`]), or cuts a word the first listing
//! read whole ([`Refusal::WordCut`]), is no path of the sentence (`Said`),
//! and offers a region its reading only where it does neither inside that
//! region.
//!
//! The readings of a path the rules refuse (`Shape`) are the shape
//! rules of this module; the structure crate's rules
//! (`night_heron_structure::constraints`) are [`Refusal::StructuralRule`].

use night_heron_quark as quark;
use night_heron_structure::envelope::CodepointRange;
pub use night_heron_structure::envelope::Refusal;

use super::paths::{ParsedPath, ParsedToken, TokenKind};
use crate::normalize::Linearization;
use crate::quotation::Quotations;
use night_heron_structure::envelope::MarkRole;

mod cut;
mod marks;
mod words;
pub use cut::Cut;
#[cfg(test)]
pub(super) use cut::unsaid_marks;
pub(super) use cut::{CutSearch, Said, search_without_glued_points};
#[cfg(test)]
pub(super) use marks::glued_after_digit;
pub use marks::{BETWEEN_DIGIT_MARKS, UNSPOKEN_READING};
pub(super) use marks::{glued_in_code, glued_point, glued_unspoken, name_stop};
use words::number_ends;
pub(super) use words::{word_cuts, words};

/// A list of readings (a sentence's paths, the paths a region admits)
/// that only this module shortens. Other modules build it, read it, add to
/// it and reorder it, but no method outside this module removes an item:
/// every removal goes through [`refuse`], which names its [`Refusal`]. The
/// type is the check.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Readings<T>(Vec<T>);

impl<T> Default for Readings<T> {
    fn default() -> Self {
        Readings(Vec::new())
    }
}

impl<T> Readings<T> {
    /// Adds `item` at the end.
    pub(crate) fn push(&mut self, item: T) {
        self.0.push(item);
    }
}

impl<T> From<Vec<T>> for Readings<T> {
    fn from(items: Vec<T>) -> Self {
        Readings(items)
    }
}

impl<T> FromIterator<T> for Readings<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        Readings(items.into_iter().collect())
    }
}

impl<T> Extend<T> for Readings<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        self.0.extend(items);
    }
}

impl<T> std::ops::Deref for Readings<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

// A slice reorders or changes its items but never shortens.
impl<T> std::ops::DerefMut for Readings<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.0
    }
}

impl<T> IntoIterator for Readings<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a, T> IntoIterator for &'a Readings<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// Removes from `items` each one `verdict` (given its index and the item)
/// refuses, keeping the order of the rest, and returns each removed item
/// with its refusal.
pub(crate) fn refuse<T>(
    items: &mut Readings<T>,
    mut verdict: impl FnMut(usize, &T) -> Option<Refusal>,
) -> Vec<(T, Refusal)> {
    let mut removed = Vec::new();
    let mut kept = Vec::with_capacity(items.len());
    for (index, item) in std::mem::take(&mut items.0).into_iter().enumerate() {
        match verdict(index, &item) {
            Some(refusal) => removed.push((item, refusal)),
            None => kept.push(item),
        }
    }
    items.0 = kept;
    removed
}

/// `candidates` without each one whose spoken words, as `speak` says them
/// and `linearization` joins them in the sentence (`three , four` and
/// `three, four` alike), a cheaper candidate (by grammar weight, then rank)
/// of the region says too ([`Refusal::SameReading`]), each one dropped a
/// diagnostic and its prior added to the one that says it (two of `0.4`
/// beside one of `0.2` leave `0.8` and `0.2`); a candidate `speak` cannot
/// say stays.
pub(super) fn merge_same_spoken(
    candidates: &mut Vec<night_heron_structure::envelope::Candidate>,
    diagnostics: &mut Vec<night_heron_structure::envelope::SpanDiagnostic>,
    linearization: crate::normalize::Linearization<'_>,
    speak: impl Fn(&night_heron_structure::node::Node) -> Option<String>,
) {
    let spoken: Vec<Option<String>> = candidates
        .iter()
        .map(|candidate| {
            speak(&candidate.node).map(|said| linearization.join(said.split_whitespace()))
        })
        .collect();
    let cost = |index: usize| {
        let source = &candidates[index].source;
        (source.grammar_weight, source.grammar_rank)
    };
    let mut keep = vec![true; candidates.len()];
    let mut prior: Vec<f64> = candidates.iter().map(|candidate| candidate.prior).collect();
    for index in 0..candidates.len() {
        let Some(text) = &spoken[index] else {
            continue;
        };
        if let Some(earlier) =
            (0..index).find(|&other| keep[other] && spoken[other].as_ref() == Some(text))
        {
            let (kept, dropped) = if cost(index) < cost(earlier) {
                (index, earlier)
            } else {
                (earlier, index)
            };
            keep[dropped] = false;
            prior[kept] += prior[dropped];
        }
    }
    for (candidate, prior) in candidates.iter_mut().zip(prior) {
        candidate.prior = prior;
    }
    let mut kept = Readings(std::mem::take(candidates));
    let removed = refuse(&mut kept, |index, _| {
        (!keep[index]).then_some(Refusal::SameReading)
    });
    *candidates = kept.0;
    for (candidate, refusal) in removed {
        diagnostics.push(refusal.diagnostic(
            night_heron_structure::marshal::to_quark(&candidate.node).to_string(),
            "said as a cheaper candidate says it",
        ));
    }
}

/// The node `token` reads, where it reads one.
fn node(token: Option<&ParsedToken>) -> Option<&quark::Node> {
    match token.map(|token| &token.kind) {
        Some(TokenKind::Node(node)) => Some(node),
        _ => None,
    }
}

/// What a path reads that the shape rules judge it by.
pub(super) struct Shape {
    /// The readings the rules refuse, with their positions.
    pub refused: Vec<(Refusal, usize)>,
    /// The words ([`words`]) it cuts, reading one in two pieces whose cut is
    /// heard ([`Shapes::cut_heard`]: `li` and `st.` in `list.length`).
    pub cut: Vec<CodepointRange>,
}

impl Shape {
    /// Whether `other` cuts, of the words `within` admits, a strict part of
    /// those the path cuts.
    fn cuts_more_than(&self, other: &Shape, within: &impl Fn(usize) -> bool) -> bool {
        other.cuts_within(self, within) && !self.cuts_within(other, within)
    }

    /// Whether the path and `other` cut the same of the words `within` admits.
    fn cuts_as(&self, other: &Shape, within: &impl Fn(usize) -> bool) -> bool {
        other.cuts_within(self, within) && self.cuts_within(other, within)
    }

    /// Whether `other` cuts every word the path cuts, of those `within` admits.
    fn cuts_within(&self, other: &Shape, within: &impl Fn(usize) -> bool) -> bool {
        self.cut
            .iter()
            .all(|word| other.cut.contains(word) || !(word.start..word.end).any(within))
    }
}

/// Whether the path of `shapes` at `index` cuts a word another reads whole,
/// cutting none that the path does not.
pub(super) fn cuts_word(shapes: &[Shape], index: usize) -> bool {
    let shape = &shapes[index];
    shapes
        .iter()
        .any(|other| shape.cuts_more_than(other, &|_| true))
}

/// The shape rules that compare a path's readings with the other paths'.
const SHAPE_RULES: [Refusal; 2] = [Refusal::GluedMark, Refusal::WordCut];

/// What the shape rules read of a sentence, found once for it
/// ([`Facts::of`]): every text a search reads, the sentence's, a piece's or
/// a region's, takes its part ([`Shapes::new`]).
pub(super) struct Facts {
    /// The words of the sentence ([`words`]).
    words: Vec<CodepointRange>,
    /// Whether the character at each code point is a point [`glued_point`]
    /// keeps inside a number, a code or a name.
    glued: Vec<bool>,
    /// Whether the character at each code point is a full stop between a
    /// word and a domain the language writes as a word that may end the
    /// sentence ([`name_or_sentence_stop`]): a reading that keeps it apart
    /// writes it as the sentence's stop.
    stops: Vec<bool>,
}

impl Facts {
    /// The facts of `chars`, the sentence as its classifier reads it, whose
    /// word apostrophes `quotations` decided.
    pub(super) fn of(
        chars: &[char],
        quotations: &Quotations,
        linearization: Linearization<'_>,
    ) -> Self {
        let words = words(chars);
        let apostrophe = |at: usize| quotations.role(at) == Some(MarkRole::Apostrophe);
        let glued: Vec<bool> = chars
            .iter()
            .enumerate()
            .map(|(at, c)| {
                glued_point(
                    c.encode_utf8(&mut [0; 4]),
                    CodepointRange::new(at, at + 1),
                    chars,
                    linearization,
                    &apostrophe,
                )
            })
            .collect();
        let stops = chars
            .iter()
            .enumerate()
            .map(|(at, c)| {
                crate::normalize::full_stop(c.encode_utf8(&mut [0; 4]))
                    && name_stop(CodepointRange::new(at, at + 1), chars)
                    && !glued[at]
            })
            .collect();
        Facts {
            words,
            glued,
            stops,
        }
    }
}

/// The text and tables every shape rule reads: a text of the sentence from
/// code point `offset`, its part of the sentence's [`Facts`].
pub(super) struct Shapes<'a, C: Fn(quark::ByteRange) -> CodepointRange> {
    /// The text as the classifier reads it, by code point.
    pub chars: &'a [char],
    /// A byte range's code point range.
    pub codepoints: &'a C,
    /// How the grammar puts its spoken sentence together.
    pub linearization: Linearization<'a>,
    /// The words of the text, by its code points.
    pub words: Vec<CodepointRange>,
    /// [`Facts::glued`] of the text.
    pub glued: &'a [bool],
    /// [`Facts::stops`] of the text.
    pub stops: &'a [bool],
    /// The sentence's quotation marks and apostrophes.
    quotations: &'a Quotations,
    /// Where the text starts in the sentence.
    offset: usize,
}

impl<'a, C: Fn(quark::ByteRange) -> CodepointRange> Shapes<'a, C> {
    /// The shape rules over `chars`, the text of the sentence from code
    /// point `offset`, its part of the sentence's `facts`.
    pub(super) fn new(
        chars: &'a [char],
        codepoints: &'a C,
        linearization: Linearization<'a>,
        facts: &'a Facts,
        quotations: &'a Quotations,
        offset: usize,
    ) -> Self {
        let end = offset + chars.len();
        let words = facts
            .words
            .iter()
            .filter(|word| offset <= word.start && word.end <= end)
            .map(|word| CodepointRange::new(word.start - offset, word.end - offset))
            .collect();
        Shapes {
            chars,
            codepoints,
            linearization,
            words,
            glued: &facts.glued[offset..end],
            stops: &facts.stops[offset..end],
            quotations,
            offset,
        }
    }

    /// What the classifier decided the mark at code point `at` of the text
    /// is ([`MarkRole`]): a stop that may end the sentence before a word
    /// domain ([`Facts`]), or what the sentence's quotation marks make of it.
    pub(super) fn mark_role(&self, at: usize) -> Option<MarkRole> {
        if self.stops.get(at) == Some(&true) {
            return Some(MarkRole::SentenceStop);
        }
        self.quotations.role(self.offset + at)
    }

    /// Whether the character at code point `at` of the text is a word's
    /// apostrophe, as the sentence's quotation marks decide it.
    fn apostrophe(&self, at: usize) -> bool {
        self.quotations.role(self.offset + at) == Some(MarkRole::Apostrophe)
    }

    /// Whether `path` reads a symbol glued between digits or into a code as
    /// a word of its own ([`glued_unspoken`], [`glued_in_code`]), which
    /// [`Refusal::GluedMark`] refuses.
    pub(super) fn reads_glued_symbol(&self, path: &ParsedPath) -> bool {
        (0..path.tokens.len()).any(|at| self.glued_symbol(&path.tokens, at))
    }

    /// Whether the mark `mark` at `range` is a [`glued_point`], read from
    /// [`Shapes::glued`] for a mark of one character.
    fn glued_mark(&self, mark: &str, range: CodepointRange) -> bool {
        match self.glued.get(range.start) {
            Some(&glued) if range.end == range.start + 1 => glued,
            _ => glued_point(mark, range, self.chars, self.linearization, &|at| {
                self.apostrophe(at)
            }),
        }
    }

    fn glued_symbol(&self, tokens: &[ParsedToken], at: usize) -> bool {
        glued_unspoken(tokens, at, self.chars, self.linearization)
            || glued_in_code(tokens, at, self.chars, self.linearization)
    }

    /// Where `path` reads what `rule` refuses.
    fn read(&self, rule: Refusal, path: &ParsedPath) -> Vec<usize> {
        match rule {
            Refusal::GluedMark => path
                .tokens
                .iter()
                .enumerate()
                .filter(|(at, token)| {
                    matches!(&token.kind, TokenKind::Mark(mark)
              if self.glued_mark(mark, token.range))
                        || self.glued_symbol(&path.tokens, *at)
                })
                .map(|(_, token)| token.range.start)
                .collect(),
            Refusal::WordCut => word_cuts(
                path,
                self.codepoints,
                self.linearization,
                |at| self.quotations.in_word(self.offset + at),
                |at| self.quotations.before_possessive(self.offset + at),
            ),
            // No shape rule ([`SHAPE_RULES`]): decided where the runtime refuses
            // them.
            Refusal::Directive
            | Refusal::StructuralRule
            | Refusal::Schema
            | Refusal::BeyondNBest
            | Refusal::SameReading
            | Refusal::CrossesRegion
            | Refusal::UnsaidMark => Vec::new(),
        }
    }

    /// Each path's [`Shape`], every rule judged against all the paths at once,
    /// its structures said as `said` says them.
    pub(super) fn of(
        &self,
        paths: &[ParsedPath],
        said: impl Fn(&quark::Node) -> Option<String>,
    ) -> Vec<Shape> {
        let words = &self.words;
        let refused = |path: &ParsedPath| {
            let of_rule = |rule| {
                let at = self.read(rule, path).into_iter();
                at.map(move |at| (rule, at))
            };
            SHAPE_RULES.into_iter().flat_map(of_rule).collect()
        };
        let cut = |path: &ParsedPath| {
            let parts = |word: &&CodepointRange| {
                path.tokens.iter().any(|token| {
                    let at = token.range.start;
                    let nodes = path.tokens.iter().filter_map(|token| {
                        node(Some(token)).map(|node| (node.type_name.as_str(), token.range))
                    });
                    word.start < at && at < word.end && !number_ends(self.chars, word, at, nodes)
                })
            };
            words
                .iter()
                .filter(parts)
                .filter(|word| self.cut_heard(path, word, &said))
                .copied()
                .collect()
        };
        paths
            .iter()
            .map(|path| Shape {
                refused: refused(path),
                cut: cut(path),
            })
            .collect()
    }

    /// Whether the pieces `path` reads `word` in say it otherwise than the
    /// word as written: one says its letters another way (`T-S` of `tsui`),
    /// or two structures meet inside it. Pieces that say their letters as
    /// written, one of two kept a word, are joined again as the sentence is
    /// said (`mü` and the host `nchen.de` "münchen dot D-E"): no cut is heard.
    fn cut_heard(
        &self,
        path: &ParsedPath,
        word: &CodepointRange,
        said: impl Fn(&quark::Node) -> Option<String>,
    ) -> bool {
        let pieces: Vec<&ParsedToken> = path
            .tokens
            .iter()
            .filter(|token| token.range.overlaps(word))
            .collect();
        let written = |token: &ParsedToken| matches!(token.kind, TokenKind::Word(_));
        let as_written = |token: &ParsedToken| {
            let TokenKind::Node(node) = &token.kind else {
                return written(token);
            };
            let start = token.range.start.max(word.start);
            let end = token.range.end.min(word.end);
            let part: String = self.chars[start..end].iter().collect();
            said(node).is_some_and(|said| {
                let begins = || {
                    said.strip_prefix(&part).is_some_and(|rest| {
                        crate::normalize::leading_word_letters(&part, rest).is_empty()
                    })
                };
                let ends = || {
                    said.strip_suffix(&part).is_some_and(|rest| {
                        crate::normalize::trailing_word_letters(rest).is_empty()
                    })
                };
                (start > token.range.start || begins()) && (end < token.range.end || ends())
            })
        };
        !pieces.iter().all(|token| as_written(token))
            || pieces
                .windows(2)
                .any(|pair| !pair.iter().any(|token| written(token)))
    }
}

/// Removes from `paths` each path another path improves on at the positions
/// `within` admits (`shapes`, each path's [`Shape`]): one that cuts a strict
/// part of the words it cuts ([`Refusal::WordCut`]), or, cutting the same
/// words, reads a strict part of the readings the shape rules refuse of it.
/// A path no other improves on so is kept, so at least one path is always
/// kept, and every path is judged against all of them at once. A region
/// admits only its own positions, so a path keeps its reading of `MR.` where
/// it cuts `GRASSI'S` (`MR. GRASSI'S`) and another path reads that word
/// whole. Returns each removed path's index with the first refusal it is
/// removed for.
pub(super) fn refuse_improved_on<T>(
    paths: &mut Readings<T>,
    shapes: &[&Shape],
    within: impl Fn(usize) -> bool,
) -> Vec<(T, Refusal)> {
    let read: Vec<Vec<(Refusal, usize)>> = shapes
        .iter()
        .map(|shape| {
            let readings = shape.refused.iter();
            readings.filter(|(_, at)| within(*at)).copied().collect()
        })
        .collect();
    let subset = |small: &[(Refusal, usize)], large: &[(Refusal, usize)]| {
        small.iter().all(|reading| large.contains(reading))
    };
    refuse(paths, |index, _| {
        let shape = shapes[index];
        if shapes
            .iter()
            .any(|other| shape.cuts_more_than(other, &within))
        {
            return Some(Refusal::WordCut);
        }
        let (better, _) = read.iter().zip(shapes).find(|(refused, other)| {
            subset(refused, &read[index])
                && !subset(&read[index], refused)
                && other.cuts_as(shape, &within)
        })?;
        read[index]
            .iter()
            .find(|reading| !better.contains(reading))
            .map(|(refusal, _)| *refusal)
    })
}

#[cfg(test)]
mod tests;
