//! The searches of one sentence ([`Run`]): its compositions with the
//! classifiers under the sentence's budget, the n-best listings of each,
//! and each listing's paths parsed and judged by the rules ([`judge`]).

use super::candidates::{Checked, drop_refused};
use super::paths::{ClassifiedPath, ParsedPath, TokenKind, classified_path, parse_path, path_rows};
use super::reading::Reading;
use super::refusal::{Readings, Refusal, refuse};
use super::{SpokenForms, Timings, empty_analysis, refusal};
use crate::backend::{BackendError, Label, Lattice, Path, Transducer};
use crate::error::Error;
use crate::grammar::Grammar;
use crate::scorer::ScorerFailure;
use ::night_heron_quark as quark;
use night_heron_structure::envelope::*;
use night_heron_structure::marshal::{Strictness, from_quark};
use std::borrow::Borrow;

/// The composition of `bytes` with `classifier`.
pub(super) fn compose<'a>(
    classifier: &'a dyn Transducer,
    bytes: &[u8],
    timings: &mut Timings,
) -> Result<Box<dyn Lattice + 'a>, Error> {
    let labels: Vec<i32> = bytes.iter().map(|byte| i32::from(*byte)).collect();
    let started = std::time::Instant::now();
    let composed = classifier.lattice(&labels)?;
    timings.compose_us += started.elapsed().as_micros() as u64;
    Ok(composed)
}

/// Where every path of `listed` reads as a mark a point glued inside a
/// number, a code or a name, `composed` without those marks, its paths and
/// what the first listed path said
/// ([`refusal::search_without_glued_points`]); `None` where the listing
/// stands.
pub(super) fn without_glued_points<'l>(
    grammar: &Grammar,
    composed: &'l dyn Lattice,
    listed: &[&Path],
    text: &str,
    shapes: &refusal::Shapes<'_, impl Fn(quark::ByteRange) -> CodepointRange>,
    n_best: &crate::backend::NBestConfig,
    timings: &mut Timings,
) -> Result<Option<refusal::CutSearch<'l>>, Error> {
    let mark = grammar
        .classifier_symbols
        .label_of(quark::SymbolKind::Mark)
        .and_then(|label| Label::try_from(label).ok());
    let Some(mark) = mark else {
        return Ok(None);
    };
    let sign = grammar
        .classifier_symbols
        .label_of(quark::SymbolKind::Field("sign"))
        .and_then(|label| Label::try_from(label).ok());
    refusal::search_without_glued_points(
        composed,
        listed,
        text,
        shapes.chars,
        &shapes.words,
        shapes.glued,
        shapes.linearization,
        mark,
        sign,
        &grammar.classifier_symbols,
        |lattice, timings| search(lattice, n_best, timings),
        timings,
    )
}

/// The paths a search lists, and the state cap when the n-best
/// determinization exceeded it and only the one-best is listed ([`search`]).
pub(crate) type Listing = (Vec<Path>, Option<usize>);

/// The grammar one-best (rank 0) then the n-best alternatives not already
/// listed, from `lattice`; empty when no path reads it, with the state cap
/// the search hit ([`Listing`]).
pub(super) fn search(
    lattice: &dyn Lattice,
    n_best: &crate::backend::NBestConfig,
    timings: &mut Timings,
) -> Result<Listing, Error> {
    // The n best first: the lattice keeps their search, whose prepared
    // lattice gives the best path.
    let started = std::time::Instant::now();
    let alternatives = lattice.n_best(n_best);
    let best = lattice.best_path()?;
    timings.n_best_us += started.elapsed().as_micros() as u64;
    let Some(best) = best else {
        return Ok((Vec::new(), None));
    };
    let mut raw_paths: Vec<Path> = vec![best];
    match alternatives {
        Ok(alternatives) => {
            for path in alternatives {
                let same = |other: &Path| {
                    other.arcs.len() == path.arcs.len()
                        && other
                            .arcs
                            .iter()
                            .zip(&path.arcs)
                            .all(|(a, b)| a.ilabel == b.ilabel && a.olabel == b.olabel)
                };
                if !raw_paths.iter().any(same) {
                    raw_paths.push(path);
                }
            }
            Ok((raw_paths, None))
        }
        Err(BackendError::StateCapExceeded { cap }) => Ok((raw_paths, Some(cap))),
        Err(other) => Err(other.into()),
    }
}

/// What every search of one sentence shares.
pub(super) struct Run<'a> {
    pub(super) grammar: &'a Grammar,
    pub(super) scorer: &'a dyn crate::scorer::Scorer,
    pub(super) timings: &'a mut Timings,
    /// The structural rules' verdict on each structure a search of the
    /// sentence checked: a region read again checks only the structures no
    /// search checked.
    pub(super) verdicts: Vec<Checked>,
    /// Each structure a search of the sentence said, with its spoken form: a
    /// region read again, and the spoken sentence, say only the structures no
    /// search said.
    pub(super) spoken: SpokenForms,
    /// How the grammar puts its spoken sentence together.
    pub(super) linearization: crate::normalize::Linearization<'a>,
    /// The sentence as its classifier reads it.
    pub(super) reading: &'a Reading,
    /// The scorer's failures on the regions a search of the sentence judged.
    pub(super) failures: Vec<ScorerFailure>,
    /// What the sentence may still compose ([`sentence_compositions`]).
    pub(super) budget: Budget,
    /// Whether a search found no path because none was left.
    pub(super) spent: bool,
}

/// The most bytes a sentence composes with the classifiers besides its
/// first search and the search of what it reads around
/// ([`sentence_compositions`]), whatever the sentence's length.
const MOST_COMPOSED_BYTES: usize = 1 << 15;

/// The compositions with the classifiers that one search of a text runs:
/// one, and one more where `grammar` has a rows classifier
/// ([`Grammar::with_rows`]), which a search composes each text with too.
fn search_compositions(grammar: &Grammar) -> usize {
    1 + usize::from(grammar.rows.is_some())
}

/// What a sentence may still compose with the classifiers.
#[derive(Clone, Copy, Debug)]
pub(super) struct Budget {
    /// The compositions it may run.
    compositions: usize,
    /// The bytes they may compose, all together.
    bytes: usize,
    /// The compositions and bytes of a search of the whole sentence, which a
    /// composition that spares one leaves ([`Run::compose_sparing`]).
    search: (usize, usize),
}

impl Budget {
    /// Whether a composition of `bytes` fits, taking it from the budget.
    fn take(&mut self, bytes: usize) -> bool {
        if self.compositions == 0 || bytes > self.bytes {
            return false;
        }
        self.compositions -= 1;
        self.bytes -= bytes;
        true
    }

    /// Whether a composition of `bytes` fits with a search of the whole
    /// sentence after it.
    fn spares(&self, bytes: usize) -> bool {
        let (compositions, search_bytes) = self.search;
        self.compositions > compositions && self.bytes >= bytes.saturating_add(search_bytes)
    }
}

/// What `sentence`, whose words outside its directives are `written`, may
/// compose with the classifiers: two searches of it ([`search_compositions`] of
/// its bytes), its first and that of what it reads around, and two compositions
/// with the classifier for each of its words ([`written_word_ranges`], the
/// words [`read_around_unreadable`] halves: `a~1spell(x)b~2` has two), part of
/// which every later composition reads: a piece halved where the sentence has
/// no path ([`unreadable_pieces`]), a region read again on its own text
/// ([`Part::Region`]) and the runs between directives read one by one where
/// every path reads across one ([`read_between_directives`], about one search
/// of the sentence together), of at most [`MOST_COMPOSED_BYTES`] bytes
/// together. Past it, a search finds no path: what the sentence did not search
/// is kept as written, its diagnostics say so, and it is marked
/// [`Classified::compositions_spent`].
pub(super) fn sentence_compositions(
    grammar: &Grammar,
    sentence: &str,
    reading: &Reading,
) -> Budget {
    let search = search_compositions(grammar);
    let search_bytes = search.saturating_mul(sentence.len());
    Budget {
        compositions: (2 * search).saturating_add(2 * reading.words.len()),
        bytes: (2 * search_bytes).saturating_add(MOST_COMPOSED_BYTES),
        search: (search, search_bytes),
    }
}

impl<'a> Run<'a> {
    /// What the structure a path reads as `node` says; `None` where it does
    /// not marshal or is not said.
    pub(super) fn say(&self, node: &quark::Node) -> Option<String> {
        let node = from_quark(node, Strictness::Lenient).ok()?;
        let verbalizer = &self.grammar.verbalizer;
        self.spoken
            .speak(&node, verbalizer, self.linearization)
            .ok()
    }

    /// The composition of `bytes` with the classifier; `None` where the
    /// sentence has run its [`sentence_compositions`].
    pub(super) fn compose(&mut self, bytes: &[u8]) -> Result<Option<Box<dyn Lattice + 'a>>, Error> {
        if !self.budget.take(bytes.len()) {
            self.spent = true;
            return Ok(None);
        }
        compose(&*self.grammar.classifier, bytes, self.timings).map(Some)
    }

    /// The composition of `bytes` with the grammar's rows classifier; `None`
    /// without one, or where the sentence has run its compositions.
    pub(super) fn compose_rows(
        &mut self,
        bytes: &[u8],
    ) -> Result<Option<Box<dyn Lattice + 'a>>, Error> {
        let Some(rows) = &self.grammar.rows else {
            return Ok(None);
        };
        if !self.budget.take(bytes.len()) {
            self.spent = true;
            return Ok(None);
        }
        compose(&*rows.classifier, bytes, self.timings).map(Some)
    }

    /// [`Run::compose`], leaving what a later search of the whole sentence
    /// composes ([`Budget::spares`]).
    pub(super) fn compose_sparing(
        &mut self,
        bytes: &[u8],
    ) -> Result<Option<Box<dyn Lattice + 'a>>, Error> {
        if !self.budget.spares(bytes.len()) {
            self.spent = true;
            return Ok(None);
        }
        self.compose(bytes)
    }
}

/// Each kept path (`kept`) of a path `removed` refused, with its refusal.
pub(super) fn record_refusals(
    kept: &mut [ClassifiedPath],
    removed: &[(impl Borrow<ParsedPath>, Refusal)],
) {
    for (path, refusal) in removed {
        let rank = path.borrow().rank;
        for classified in kept.iter_mut().filter(|kept| kept.rank == rank) {
            classified.refused.get_or_insert(*refusal);
        }
    }
}

/// Each of `checked` a search of the sentence has no verdict on yet, added
/// to `verdicts`.
pub(super) fn record_verdicts(verdicts: &mut Vec<Checked>, checked: Vec<Checked>) {
    for verdict in checked {
        if !verdicts.iter().any(|(node, _)| *node == verdict.0) {
            verdicts.push(verdict);
        }
    }
}

/// A piece of a sentence's text read on its own ([`classify_speaking`]):
/// the sentence it was cut from and the code point it starts at there,
/// where the scorer reads it, and what the piece is.
#[derive(Clone, Copy)]
pub(super) struct Alone<'a> {
    pub(super) sentence: &'a str,
    pub(super) offset: usize,
    pub(super) part: Part,
}

/// What a piece of a sentence read on its own is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    /// A region read again on its own text: its listing keeps its refused
    /// paths ([`judge_alone`]).
    Region,
    /// A run of words between directives that bypassed the classifier, read
    /// as a sentence is ([`read_between_directives`]).
    Run,
}

/// What one listing of a sentence's paths reads: its paths parsed, each one
/// the rules refuse removed, and what the regions are drawn from.
pub(super) struct Judged {
    /// The listing's paths as the search gave them, by rank.
    raw_paths: Vec<Path>,
    /// The sentence's paths.
    pub(super) paths: Readings<ParsedPath>,
    /// The paths that lose what the first listing said
    /// (`refusal::Said::order`).
    pub(super) moved_paths: Readings<ParsedPath>,
    /// Where each path ranked after the sentence's loses it, by code point,
    /// each with its refusal.
    pub(super) lost_at: Vec<Vec<(Refusal, usize)>>,
    /// How many of the listing's paths are the sentence's, before the rules.
    pub(super) sentence_paths: usize,
    /// How many paths the listing kept before the structural rules, the
    /// limit of a wider listing ([`judge_widened`]).
    listed: usize,
    /// How many of the sentence's paths read a structure the rules refuse,
    /// in a listing no limit holds.
    dropped: usize,
    /// The verdicts on the paths' structures.
    pub(super) checked: Vec<Checked>,
    /// The analysis status the listing gives.
    pub(super) status: AnalysisStatus,
    pub(super) diagnostics: Vec<String>,
}

/// Why a sentence has no reading, with the diagnostics of its search.
pub(super) enum Unreadable {
    /// The input is not text the runtime reads (a NUL byte).
    Unsupported(Vec<String>),
    /// No path of the classifier reads it.
    NoPath(Vec<String>),
    /// Every path listed reads a structure across a directive that bypassed
    /// the classifier (`May[5]`, its brackets masked to `May 5`).
    CrossesDirectives(Vec<String>),
    /// The one-best does not parse, or its regions cannot close.
    Pathological(Vec<String>),
}

impl Unreadable {
    /// The status the sentence's analysis carries.
    pub(super) fn status(&self) -> AnalysisStatus {
        match self {
            Unreadable::Unsupported(_) => AnalysisStatus::Unsupported,
            Unreadable::NoPath(_) | Unreadable::CrossesDirectives(_) => AnalysisStatus::NoPath,
            Unreadable::Pathological(_) => AnalysisStatus::Pathological,
        }
    }

    /// The analysis of `sentence` that reads nothing, with this status and
    /// these diagnostics.
    pub(super) fn into_analysis(self, grammar: &Grammar, sentence: &str) -> SentenceAnalysis {
        let mut analysis = empty_analysis(grammar, sentence);
        analysis.status = self.status();
        analysis.diagnostics = match self {
            Unreadable::Unsupported(diagnostics)
            | Unreadable::NoPath(diagnostics)
            | Unreadable::CrossesDirectives(diagnostics)
            | Unreadable::Pathological(diagnostics) => diagnostics,
        };
        analysis
    }
}

/// The text one sentence's listings read.
pub(super) struct Input<'i> {
    pub(super) bytes: &'i [u8],
    pub(super) masked: &'i str,
    pub(super) byte_to_codepoint: &'i [Option<usize>],
    /// The ranges of the directives that bypass the classifier, their
    /// characters masked to spaces.
    pub(super) bypassed: &'i [CodepointRange],
    /// The text composed with the rows classifier ([`crate::grammar::Rows`]),
    /// which every listing's paths take their markers from; `None` without
    /// one.
    pub(super) rows: Option<&'i dyn Lattice>,
}

/// How [`judge`] holds a listing to the structural rules.
#[derive(Clone, Copy)]
enum Held {
    /// A path reading a structure the rules refuse is dropped where another
    /// reads none ([`drop_refused`]); past `Some(limit)` kept paths, a path
    /// is beyond the n best.
    Sentence(Option<usize>),
    /// A region read on its own keeps its refused paths: they still close it
    /// into one region (`116-114`, joined by a falling range every path of
    /// the sentence read), and the checker removes their candidates.
    Alone,
}

/// The listing `listing` of a sentence's paths, parsed and judged as `held`
/// says; `Err` where it has no path to read: none listed, none that keeps
/// what `said` holds, or a one-best that does not parse. Each parsed path is
/// pushed to `kept` with any refusal that removes it.
fn judge(
    run: &mut Run<'_>,
    input: &Input<'_>,
    listing: Listing,
    said: Option<&refusal::Said>,
    held: Held,
    kept: &mut Vec<ClassifiedPath>,
) -> Result<Result<Judged, Unreadable>, Error> {
    let kept_before = kept.len();
    let (mut raw_paths, state_cap) = listing;
    let mut diagnostics = Vec::new();
    // A path that loses what the first listing said comes after the
    // sentence's paths: it offers a region its reading only where it loses
    // nothing.
    let (sentence_paths, listing_index, lost) = match said {
        Some(said) => said.order(&mut raw_paths, &run.grammar.classifier_symbols),
        None => (raw_paths.len(), (0..raw_paths.len()).collect(), Vec::new()),
    };
    if sentence_paths == 0 {
        return Ok(Err(Unreadable::NoPath(diagnostics)));
    }
    let mut status = AnalysisStatus::Ok;
    if let Some(cap) = state_cap {
        status = AnalysisStatus::RefusedStateLimit;
        diagnostics.push(format!(
            "n-best determinization exceeded {cap} states; one-best only"
        ));
    }
    let Some(mut paths) = parse_paths(run, input, &raw_paths, &mut diagnostics, kept)? else {
        return Ok(Err(Unreadable::Pathological(diagnostics)));
    };
    let kept = &mut kept[kept_before..];
    record_refusals(kept, &refuse_directive_rivals(&mut paths, input.bypassed));
    let moved = refuse(&mut paths, |_, path| {
        let after = (path.rank as usize).checked_sub(sentence_paths)?;
        Some(lost[after].refusal)
    });
    record_refusals(kept, &moved);
    if paths.is_empty() {
        diagnostics.push("every path reads a structure across a directive".into());
        return Ok(Err(Unreadable::CrossesDirectives(diagnostics)));
    }
    let mut moved_paths: Readings<ParsedPath> = moved.into_iter().map(|(path, _)| path).collect();

    let listed = paths.len();
    let mut dropped = 0;
    let mut checked = Vec::new();
    if let Held::Sentence(limit) = held {
        let (reading_refused, verdicts, mut removed) =
            drop_refused(run.grammar, &mut paths, &run.verdicts);
        checked = verdicts;
        match limit {
            None => dropped = reading_refused,
            Some(limit) => removed.extend(refuse(&mut paths, |index, _| {
                (index >= limit).then_some(Refusal::BeyondNBest)
            })),
        }
        record_refusals(kept, &removed);
        // A listing to be widened drops its moved paths with the rest.
        if dropped == 0 && !moved_paths.is_empty() {
            // The sentence's verdicts first, so that no structure is checked
            // twice.
            record_verdicts(&mut run.verdicts, std::mem::take(&mut checked));
            let removed = refuse_moved_paths(run, &paths, &mut moved_paths, &listing_index, limit);
            record_refusals(kept, &removed);
        }
    }
    let codepoint = |&(refusal, byte): &(Refusal, usize)| {
        Some((refusal, (*input.byte_to_codepoint.get(byte)?)?))
    };
    Ok(Ok(Judged {
        raw_paths,
        paths,
        moved_paths,
        lost_at: lost
            .iter()
            .map(|moved| moved.lost.iter().filter_map(codepoint).collect())
            .collect(),
        sentence_paths,
        listed,
        dropped,
        checked,
        status,
        diagnostics,
    }))
}

/// Every path of `raw_paths` that parses, by rank, with the markers of the
/// rows that weigh it where the grammar names them, each pushed to `kept`;
/// one that does not parse is a diagnostic, and `None` is returned where
/// the one-best does not (the sentence is then `Pathological`, kept as
/// written).
fn parse_paths(
    run: &mut Run<'_>,
    input: &Input<'_>,
    raw_paths: &[Path],
    diagnostics: &mut Vec<String>,
    kept: &mut Vec<ClassifiedPath>,
) -> Result<Option<Readings<ParsedPath>>, Error> {
    let grammar = run.grammar;
    let marked = match (&grammar.rows, input.rows) {
        (Some(rows), Some(lattice)) => {
            let started = std::time::Instant::now();
            let marked = lattice.with_markers(raw_paths, &rows.markers)?;
            run.timings.compose_us += started.elapsed().as_micros() as u64;
            marked
        }
        _ => Vec::new(),
    };
    let mut paths: Readings<ParsedPath> = Readings::default();
    for (rank, raw) in raw_paths.iter().enumerate() {
        let keep = grammar.config.keep_paths;
        match parse_path(raw, grammar, input.bytes, input.byte_to_codepoint, keep) {
            Ok((tokens, stream, refused)) => {
                if rank == 0 {
                    diagnostics.extend(refused);
                }
                let rows = match &grammar.rows {
                    Some(rows) => marked
                        .get(rank)
                        .and_then(Option::as_ref)
                        .map(|marked| path_rows(marked, &tokens, &rows.symbols)),
                    None => Some(Vec::new()),
                };
                let path = ParsedPath {
                    rank: rank as u32,
                    weight: f64::from(raw.weight),
                    tokens,
                    rows,
                };
                if let Some(stream) = stream {
                    kept.push(classified_path(&path, stream, input.byte_to_codepoint));
                }
                paths.push(path);
            }
            Err(message) if rank == 0 => {
                diagnostics.push(format!("one-best path: {message}"));
                return Ok(None);
            }
            Err(message) => diagnostics.push(format!("n-best path {rank}: {message}")),
        }
    }
    Ok(Some(paths))
}

/// Removes from `paths` each path that reads a structure across a
/// directive that `bypassed` the classifier (`May[5]`, its brackets masked:
/// `May 5`), then each alternative that reads the first one left's
/// directives otherwise, or a structure where it reads a directive (`<6>`
/// and its `6`): a directive never overlaps a region.
fn refuse_directive_rivals(
    paths: &mut Readings<ParsedPath>,
    bypassed: &[CodepointRange],
) -> Vec<(ParsedPath, Refusal)> {
    let crosses = |path: &ParsedPath, directives: &[CodepointRange]| {
        path.tokens.iter().any(|token| {
            matches!(token.kind, TokenKind::Node(_))
                && directives
                    .iter()
                    .any(|directive| directive.overlaps(&token.range))
        })
    };
    let mut removed = refuse(paths, |_, path| {
        crosses(path, bypassed).then_some(Refusal::Directive)
    });
    let directives_of = |path: &ParsedPath| -> Vec<CodepointRange> {
        path.tokens
            .iter()
            .filter(|token| matches!(token.kind, TokenKind::Directive(..)))
            .map(|token| token.range)
            .collect()
    };
    let Some(first) = paths.first() else {
        return removed;
    };
    let best = directives_of(first);
    let best_rank = first.rank;
    removed.extend(refuse(paths, |_, path| {
        let admitted =
            path.rank == best_rank || directives_of(path) == best && !crosses(path, &best);
        (!admitted).then_some(Refusal::Directive)
    }));
    removed
}

/// Removes from `moved_paths` each path the rules a path of the sentence is
/// held to refuse, judged among `paths` and the rest of them: one that reads
/// a structure the structural rules refuse where another reads none, and one
/// past `limit` kept paths, counted in the listing's own order
/// (`listing_index`, by rank).
fn refuse_moved_paths(
    run: &mut Run<'_>,
    paths: &[ParsedPath],
    moved_paths: &mut Readings<ParsedPath>,
    listing_index: &[usize],
    limit: Option<usize>,
) -> Vec<(ParsedPath, Refusal)> {
    let mut every: Readings<ParsedPath> = paths.iter().chain(moved_paths.iter()).cloned().collect();
    let (_, verdicts, dropped) = drop_refused(run.grammar, &mut every, &run.verdicts);
    record_verdicts(&mut run.verdicts, verdicts);
    let listed_at = |path: &ParsedPath| listing_index[path.rank as usize];
    let kept_at: Vec<usize> = every.iter().map(listed_at).collect();
    refuse(moved_paths, |_, path| {
        let structural = dropped
            .iter()
            .find(|(other, _)| other.rank == path.rank)
            .map(|(_, refusal)| *refusal);
        let before = kept_at.iter().filter(|&&at| at < listed_at(path)).count();
        structural.or_else(|| {
            limit
                .is_some_and(|limit| before >= limit)
                .then_some(Refusal::BeyondNBest)
        })
    })
}

/// [`judge`] of `listing`, a listing of `lattice` at `n_best`; where the
/// structural rules refuse some of its paths, which spent places of the n
/// best, `lattice` listed once more at the n best plus their count and
/// judged keeping as many paths as the first listing kept, so that it keeps
/// at most the n best.
fn judge_widened(
    run: &mut Run<'_>,
    input: &Input<'_>,
    lattice: &dyn Lattice,
    listing: Listing,
    n_best: &crate::backend::NBestConfig,
    said: Option<&refusal::Said>,
    kept: &mut Vec<ClassifiedPath>,
) -> Result<Result<Judged, Unreadable>, Error> {
    let kept_before = kept.len();
    let judged = judge(run, input, listing, said, Held::Sentence(None), kept)?;
    let first = match judged {
        Ok(first) if first.dropped > 0 => first,
        other => return Ok(other),
    };
    // The wider listing checks only the structures this one did not.
    record_verdicts(&mut run.verdicts, first.checked);
    kept.truncate(kept_before);
    let wider = crate::backend::NBestConfig {
        n: n_best.n + first.dropped,
        ..*n_best
    };
    let listing = self::search(lattice, &wider, run.timings)?;
    judge(
        run,
        input,
        listing,
        said,
        Held::Sentence(Some(first.listed)),
        kept,
    )
}

/// The paths of a sentence composed as `lattice`, judged.
///
/// The composition is listed at most twice ([`judge_widened`]). Where every
/// path the rules keep reads as a mark a point glued inside a number, a code
/// or a name, the composition without those marks is listed in its place
/// ([`without_glued_points`]), at most twice as well. That lattice has no
/// mark at a glued point, so it is never cut again: a sentence runs at most
/// four searches, of at most two lattices.
pub(super) fn judge_sentence(
    run: &mut Run<'_>,
    input: &Input<'_>,
    lattice: &dyn Lattice,
    n_best: &crate::backend::NBestConfig,
    shapes: &refusal::Shapes<'_, impl Fn(quark::ByteRange) -> CodepointRange>,
    kept: &mut Vec<ClassifiedPath>,
) -> Result<Result<Judged, Unreadable>, Error> {
    let kept_before = kept.len();
    let listing = self::search(lattice, n_best, run.timings)?;
    let judged = judge_widened(run, input, lattice, listing, n_best, None, kept)?;
    let first = match judged {
        Ok(first) => first,
        unreadable => return Ok(unreadable),
    };
    // A path that reads a symbol glued between digits or into a code as a
    // word of its own, or cuts a word another reads whole (`server.go` read
    // `ser` and `ver.`), which the shape rules refuse, keeps no point where
    // another path reads none.
    let shape = shapes.of(&first.paths, |node| run.say(node));
    let mut considered: Vec<&ParsedPath> = first
        .paths
        .iter()
        .enumerate()
        .filter(|(index, path)| {
            !shapes.reads_glued_symbol(path) && !refusal::cuts_word(&shape, *index)
        })
        .map(|(_, path)| path)
        .collect();
    if considered.is_empty() {
        considered = first.paths.iter().collect();
    }
    let considered: Vec<&Path> = considered
        .iter()
        .map(|path| &first.raw_paths[path.rank as usize])
        .collect();
    let cut = without_glued_points(
        run.grammar,
        lattice,
        &considered,
        input.masked,
        shapes,
        n_best,
        run.timings,
    )?;
    let Some((cut, again, said)) = cut else {
        return Ok(Ok(first));
    };
    // The second lattice's listings check only the structures the first's did
    // not.
    record_verdicts(&mut run.verdicts, first.checked);
    kept.truncate(kept_before);
    judge_widened(run, input, cut.as_ref(), again, n_best, Some(&said), kept)
}

/// The paths of a region's text composed as `lattice`, read on its own,
/// judged: one listing of the
/// composition, or of it without the marks at glued points where every path
/// listed reads one, its refused paths kept ([`Held::Alone`]).
pub(super) fn judge_alone(
    run: &mut Run<'_>,
    input: &Input<'_>,
    lattice: &dyn Lattice,
    n_best: &crate::backend::NBestConfig,
    shapes: &refusal::Shapes<'_, impl Fn(quark::ByteRange) -> CodepointRange>,
    kept: &mut Vec<ClassifiedPath>,
) -> Result<Result<Judged, Unreadable>, Error> {
    let listed = self::search(lattice, n_best, run.timings)?;
    let cut = without_glued_points(
        run.grammar,
        lattice,
        &listed.0.iter().collect::<Vec<_>>(),
        input.masked,
        shapes,
        n_best,
        run.timings,
    )?;
    match cut {
        Some((_, again, said)) => judge(run, input, again, Some(&said), Held::Alone, kept),
        None => judge(run, input, listed, None, Held::Alone, kept),
    }
}
