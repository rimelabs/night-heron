//! Classification: n-best paths to the ambiguity envelope.
//!
//! 1. The sentence's bytes are the linear input, composed with the
//!    classifier once. The grammar one-best is `RmEpsilon` then
//!    `ShortestPath(1)` (rank 0); the encoded n-best adds the alternatives
//!    (ranks 1…). The composition is searched again only when refusal or
//!    reranking requires it.
//! 2. Every path is parsed with the quark span rule; byte spans become code
//!    point ranges.
//! 3. Region closure: node spans from every path are merged by overlap
//!    into regions; a word or mark of any path that overlaps a region is
//!    pulled in, until stable. A symbol said on its own at a region's edge
//!    is then split off. Each path then
//!    contributes one candidate per region, its single node, or a
//!    `Sequence` of its pieces when it segmented the region differently.
//!    With the grammar's rows ([`Grammar::with_rows`]) each path takes the
//!    markers of the rows that weigh it, and each candidate the rows of the
//!    markers read in its region (`CandidateSource::rows`).
//! 4. Candidates are marshalled and checked against the structural rules,
//!    every candidate of the sentence in one run of the constraint checker
//!    under the grammar's locale (invalid ones are removed with a
//!    diagnostic), merged when they differ only in wording, scored (every
//!    region of the sentence in one scorer call), and decided; the grammar
//!    one-best wins ties.
//! 5. The sentence layer is the one-best path's tokens with regions
//!    collapsed to `Span` tokens.

use night_heron_structure::envelope::*;
use night_heron_structure::node::Node;
use night_heron_structure::schema;

use crate::error::Error;
use crate::grammar::Grammar;
use crate::scorer::ScorerFailure;
use crate::verbalizer::Verbalizer;

pub mod refusal;
use refusal::Readings;

mod candidates;
mod paths;
mod reading;
mod regions;
mod search;
mod sentence_layer;
mod spans;
mod unread_pieces;
use candidates::{Drawn, check_drawn, draw_region};
pub use paths::{ClassifiedPath, chosen_reading, path_reading};
use paths::{ParsedPath, byte_to_codepoint_map, codepoint_ranges};
use reading::Reading;
pub use reading::{TOP_LEVEL_DOMAIN_TABLE, WORD_DOMAIN};
use regions::{close_regions, split_edge_symbols};
pub(crate) use search::Listing;
use search::{
    Alone, Input, Part, Run, Unreadable, judge_alone, judge_sentence, record_refusals,
    record_verdicts, sentence_compositions,
};
use sentence_layer::{sentence_tokens, set_space_after};
pub use spans::RIVAL_ATTRIBUTE_TABLE;
pub(crate) use spans::rival;
use spans::{decide_regions, directive_span};
use unread_pieces::{read_around_unreadable, read_between_directives};

/// Classify one sentence.
pub fn classify(grammar: &Grammar, sentence: &str) -> Result<SentenceAnalysis, Error> {
    classify_with(grammar, sentence, &grammar.config.n_best)
}

/// Wall-clock microseconds spent in the FST operations of one sentence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Timings {
    /// Composition with the classifier plus the one-best path.
    pub compose_us: u64,
    /// The encoded n-best search over the same composition.
    pub n_best_us: u64,
    /// Every verbalizer composition of the sentence.
    pub verbalize_us: u64,
    /// Every scorer call of the sentence (~0 for the grammar scorer; a
    /// model-backed scorer's cost).
    pub score_us: u64,
}

/// Classify `sentence` with the n-best configuration `n_best`.
pub fn classify_with(
    grammar: &Grammar,
    sentence: &str,
    n_best: &crate::backend::NBestConfig,
) -> Result<SentenceAnalysis, Error> {
    let mut timings = Timings::default();
    classify_timed(grammar, sentence, n_best, &mut timings)
}

/// [`classify_with`], accumulating FST wall-clock time into `timings`.
pub fn classify_timed(
    grammar: &Grammar,
    sentence: &str,
    n_best: &crate::backend::NBestConfig,
    timings: &mut Timings,
) -> Result<SentenceAnalysis, Error> {
    classify_timed_with_scorer(grammar, sentence, n_best, timings, None)
        .map(|(analysis, _)| analysis)
}

/// Each structure one sentence spoke, with its spoken form (its letter
/// marks still in it) or why it cannot be spoken, so
/// the verbalizer is asked once per structure.
#[derive(Debug, Default)]
pub struct SpokenForms(std::sync::Mutex<Vec<(Node, Result<String, UnverbalizableReason>)>>);

impl SpokenForms {
    /// `node`'s spoken form, its spelled letters hyphenated.
    pub(crate) fn speak(
        &self,
        node: &Node,
        verbalizer: &Verbalizer,
        linearization: crate::normalize::Linearization<'_>,
    ) -> Result<String, UnverbalizableReason> {
        self.speak_marked(node, verbalizer, linearization)
            .map(|marked| crate::letters::render(&marked, verbalizer.catalogues()))
    }

    /// `node`'s spoken form with its letter marks, verbalized the first time
    /// it is asked for, the verbalizer's tables read as `linearization`.
    pub(crate) fn speak_marked(
        &self,
        node: &Node,
        verbalizer: &Verbalizer,
        linearization: crate::normalize::Linearization<'_>,
    ) -> Result<String, UnverbalizableReason> {
        let known = |forms: &Self| {
            forms
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .find(|(known, _)| known == node)
                .map(|(_, said)| said.clone())
        };
        if let Some(said) = known(self) {
            return said;
        }
        let said = verbalizer.verbalize_marked(linearization, node);
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((node.clone(), said.clone()));
        said
    }
}

impl Clone for SpokenForms {
    fn clone(&self) -> Self {
        let forms = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        SpokenForms(std::sync::Mutex::new(forms))
    }
}

/// [`classify_timed`] scored by `scorer` in place of the grammar's own
/// (`None`: the grammar's).
///
/// With [`crate::GrammarConfig::keep_paths`] it also returns the sentence's
/// paths by rank, each refused one with its [`Refusal`]; otherwise none. A
/// region read again on its own text keeps none of its paths.
pub fn classify_timed_with_scorer(
    grammar: &Grammar,
    sentence: &str,
    n_best: &crate::backend::NBestConfig,
    timings: &mut Timings,
    scorer: Option<&dyn crate::scorer::Scorer>,
) -> Result<(SentenceAnalysis, Vec<ClassifiedPath>), Error> {
    classify_speaking(
        grammar,
        sentence,
        &crate::directive::WrittenSpans::default(),
        n_best,
        timings,
        scorer,
    )
    .map(|classified| (classified.analysis, classified.paths))
}

/// A sentence classified: its analysis, the paths its candidates were
/// drawn from, the spoken forms its stages spoke, the scorer's failures
/// and whether it ran out of compositions ([`sentence_compositions`]).
pub(crate) struct Classified {
    pub(crate) analysis: SentenceAnalysis,
    pub(crate) paths: Vec<ClassifiedPath>,
    pub(crate) spoken: SpokenForms,
    pub(crate) scorer_failures: Vec<ScorerFailure>,
    pub(crate) compositions_spent: bool,
}

/// [`classify_timed_with_scorer`] of a sentence with the spans its caller
/// marks as written (`spans`), with what else the sentence gives
/// ([`Classified`]).
pub(crate) fn classify_speaking(
    grammar: &Grammar,
    sentence: &str,
    spans: &crate::directive::WrittenSpans,
    n_best: &crate::backend::NBestConfig,
    timings: &mut Timings,
    scorer: Option<&dyn crate::scorer::Scorer>,
) -> Result<Classified, Error> {
    let mut kept = Vec::new();
    let linearization = crate::normalize::Linearization::of(grammar.catalogues());
    let reading = Reading::of(grammar, linearization, sentence, spans.ranges());
    let budget = sentence_compositions(grammar, sentence, &reading);
    let mut run = Run {
        grammar,
        scorer: scorer.unwrap_or(&*grammar.scorer),
        timings,
        verdicts: Vec::new(),
        spoken: SpokenForms::default(),
        linearization,
        reading: &reading,
        failures: Vec::new(),
        budget,
        spent: false,
    };
    let mut analysis = match classify_keeping(&mut run, sentence, n_best, None, &[], &mut kept)? {
        Ok(analysis) => analysis,
        Err(Unreadable::CrossesDirectives(diagnostics)) => {
            // The paths of the listing that read across are the sentence's no
            // more: each run's paths take their places.
            kept.clear();
            match read_between_directives(&mut run, sentence, n_best, &mut kept)? {
                Some(read) => read,
                None => Unreadable::CrossesDirectives(diagnostics).into_analysis(grammar, sentence),
            }
        }
        Err(unreadable) => unreadable.into_analysis(grammar, sentence),
    };
    if analysis.status == AnalysisStatus::NoPath
        && let Some(read) = read_around_unreadable(&mut run, sentence, n_best, &mut kept)?
    {
        analysis = read;
    }
    // A region no candidate of which the checker admits is searched again on
    // its own text: the paths listed may all read it one refused way, their
    // alternatives spent on the regions around it (`No. 106-102, 1 St. 1`,
    // `106-102` read as a falling range on every path). The scorer still
    // reads it in its sentence.
    let alone_n_best = crate::backend::NBestConfig {
        n: n_best.n.saturating_mul(ALONE_SEARCH_FACTOR),
        ..*n_best
    };
    for span in &mut analysis.spans {
        if span.decision.chosen.is_some() {
            continue;
        }
        let text = span.range.slice(sentence);
        let Ok(alone) = classify_keeping(
            &mut run,
            text,
            &alone_n_best,
            Some(Alone {
                sentence,
                offset: span.range.start,
                part: Part::Region,
            }),
            &[],
            &mut Vec::new(),
        )?
        else {
            continue;
        };
        if let [only] = alone.spans.as_slice()
            && only.range.start == 0
            && only.range.end == text.chars().count()
            && only.decision.chosen.is_some()
        {
            *span = AnalyzedSpan {
                range: span.range,
                ..only.clone()
            };
        }
    }
    if run.spent {
        analysis.diagnostics.push(
            "the sentence ran out of compositions; what it did not search is kept \
       as written"
                .into(),
        );
    }
    Ok(Classified {
        analysis,
        paths: kept,
        spoken: run.spoken,
        scorer_failures: run.failures,
        compositions_spent: run.spent,
    })
}

/// The factor of the n best a region read again on its own text is searched
/// with: its alternatives may all be one refused reading in its
/// wordings (`3-1-0.300`, a falling range under every dash's reading).
const ALONE_SEARCH_FACTOR: usize = 8;

/// [`classify_timed_with_scorer`] of a sentence ([`judge_sentence`]), or of
/// a piece of it `alone` read on its own (a region, [`judge_alone`], or a
/// run between directives), each of `blank` read as spaces, the kept paths
/// pushed to `kept`.
fn classify_keeping(
    run: &mut Run<'_>,
    sentence: &str,
    n_best: &crate::backend::NBestConfig,
    alone: Option<Alone<'_>>,
    blank: &[CodepointRange],
    kept: &mut Vec<ClassifiedPath>,
) -> Result<Result<SentenceAnalysis, Unreadable>, Error> {
    let kept_before = kept.len();
    let grammar = run.grammar;
    let mut analysis = empty_analysis(grammar, sentence);
    if sentence.as_bytes().contains(&0) {
        return Ok(Err(Unreadable::Unsupported(vec![
            "input contains a NUL byte".into(),
        ])));
    }
    // Input-side directives bypass the classifier ([`crate::directive`]): their
    // structure is mechanical, so they get one candidate, no n-best and no
    // scorer call. The classifier is given the sentence with their characters
    // masked to spaces and its whitespace folded, one code point per code
    // point, so every code point index below indexes the sentence as written,
    // which `analysis.input`, every span range and `region.slice` use.
    let offset = alone.as_ref().map_or(0, |alone| alone.offset);
    let (directives, masked, stops) = run.reading.input(
        CodepointRange::new(offset, offset + sentence.chars().count()),
        blank,
    );
    let bypassed: Vec<CodepointRange> = directives.iter().map(|found| found.range).collect();
    let bytes = masked.as_bytes();
    if bytes.iter().all(|byte| byte.is_ascii_whitespace()) {
        read_directives_alone(&mut analysis, &directives);
        return Ok(Ok(analysis));
    }
    let Some(composed) = run.compose(bytes)? else {
        return Ok(Err(Unreadable::NoPath(Vec::new())));
    };
    let rows = run.compose_rows(bytes)?;
    let byte_to_codepoint = byte_to_codepoint_map(&masked);
    let chars: Vec<char> = masked.chars().collect();
    let input = Input {
        bytes,
        masked: &masked,
        byte_to_codepoint: &byte_to_codepoint,
        bypassed: &bypassed,
        rows: rows.as_deref(),
    };
    let codepoints = codepoint_ranges(&byte_to_codepoint);
    let reading = run.reading;
    let shapes = refusal::Shapes::new(
        &chars,
        &codepoints,
        run.linearization,
        &reading.facts,
        &reading.quotations,
        offset,
    );
    let lattice = composed.as_ref();
    let judged = match alone {
        Some(Alone {
            part: Part::Region, ..
        }) => judge_alone(run, &input, lattice, n_best, &shapes, kept)?,
        _ => judge_sentence(run, &input, lattice, n_best, &shapes, kept)?,
    };
    let mut judged = match judged {
        Ok(judged) => judged,
        Err(unreadable) => return Ok(Err(unreadable)),
    };
    analysis.status = judged.status;
    analysis.diagnostics = std::mem::take(&mut judged.diagnostics);

    // The regions are the sentence's paths'. A path that reads what the shape
    // rules refuse where another path does not is dropped from the sentence
    // layer ([`refusal::refuse_improved_on`]); it and a path that loses what
    // the first listing said still offer a region their reading of it
    // ([`draw_region`]).
    // Regions close over every path before the shape rules drop any, so a
    // refused path's reading still offers the region its candidate.
    let closed = close_regions(&judged.paths, &bypassed);
    let listed: Readings<ParsedPath> = judged
        .paths
        .iter()
        .chain(judged.moved_paths.iter())
        .cloned()
        .collect();
    let read = shapes.of(&listed, |node| run.say(node));
    let of_sentence: Vec<&refusal::Shape> = read.iter().take(judged.paths.len()).collect();
    let removed = refusal::refuse_improved_on(&mut judged.paths, &of_sentence, |_| true);
    record_refusals(&mut kept[kept_before..], &removed);
    let regions = match closed {
        Ok(regions) => split_edge_symbols(&judged.paths[0], regions),
        Err(message) => {
            let mut diagnostics = std::mem::take(&mut analysis.diagnostics);
            diagnostics.push(message);
            return Ok(Err(Unreadable::Pathological(diagnostics)));
        }
    };

    // Directive regions are merged in by position, so `analysis.spans` stays
    // in sentence order and the sentence layer's `span_index` keeps indexing
    // it.
    let mut merged: Vec<MergedRegion<'_>> = regions.iter().map(|region| (*region, None)).collect();
    merged.extend(directives.iter().map(|found| (found.range, Some(found))));
    merged.sort_by_key(|(range, _)| (range.start, range.end));
    let mut drawn: Vec<Vec<Drawn>> = merged
        .iter()
        .map(|(region, found)| match found {
            Some(_) => Vec::new(),
            None => draw_region(grammar, *region, &judged, &listed, &read, &|at| {
                shapes.mark_role(at)
            }),
        })
        .collect();
    record_verdicts(&mut run.verdicts, std::mem::take(&mut judged.checked));
    check_drawn(grammar, &mut drawn, &mut run.verdicts);
    analysis.spans = decide_regions(run, sentence, alone, &merged, drawn)?;
    let scored_by_model = |span: &AnalyzedSpan| {
        let mut candidates = span.candidates.iter();
        candidates.any(|candidate| candidate.model_score.is_some())
    };
    if analysis.spans.iter().any(scored_by_model) {
        analysis.provenance.model_version = Some(run.scorer.name().to_string());
    }
    // The sentence layer from the one-best path.
    let regions: Vec<CodepointRange> = merged.iter().map(|(range, _)| *range).collect();
    analysis.tokens = sentence_tokens(&judged.paths[0], &regions, &stops, |at| {
        reading.quotations.role(offset + at)
    });
    Ok(Ok(analysis))
}

/// A region of a sentence, with the directive it is, where it is one.
type MergedRegion<'d> = (CodepointRange, Option<&'d crate::directive::Directive>);

/// The analysis of `sentence` before anything is read in it.
fn empty_analysis(grammar: &Grammar, sentence: &str) -> SentenceAnalysis {
    SentenceAnalysis {
        language: grammar.config.language.clone(),
        input: sentence.to_string(),
        status: AnalysisStatus::Ok,
        tokens: Vec::new(),
        spans: Vec::new(),
        provenance: AnalysisProvenance {
            grammar_version: grammar.config.grammar_version.clone(),
            label_space_version: format!("quark={}", schema::MAJOR),
            model_version: None,
        },
        diagnostics: Vec::new(),
    }
}

/// `analysis` of a sentence that holds nothing but its `directives` and
/// whitespace, which the classifier has no path for: the directives alone,
/// or no path where there is none.
fn read_directives_alone(
    analysis: &mut SentenceAnalysis,
    directives: &[crate::directive::Directive],
) {
    if directives.is_empty() {
        analysis.status = AnalysisStatus::NoPath;
    }
    for (index, found) in directives.iter().enumerate() {
        analysis.spans.push(directive_span(found));
        analysis.tokens.push(SentenceToken::Span {
            range: found.range,
            span_index: index,
            space_after: false,
        });
    }
    set_space_after(&mut analysis.tokens);
}

#[cfg(test)]
mod tests;
