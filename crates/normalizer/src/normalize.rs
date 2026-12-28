//! The whole pipeline for one sentence, in two halves: analyze (classify
//! and choose a candidate per span), then speak (verbalize every span,
//! apply the fallback policy, linearize).

use night_heron_structure::envelope::*;

use crate::classify::{ClassifiedPath, SpokenForms, Timings};
use crate::error::Error;
use crate::fingerprint::{ArtifactDigest, GrammarFingerprint, VerbalizerFingerprint};
use crate::grammar::Grammar;
use crate::scorer::ScorerFailure;
use crate::tables::LocaleTables;
use crate::verbalizer::Verbalizer;
use std::sync::Arc;

mod joining_rules;
mod linearize;
mod outcome;
mod words;
pub(crate) use joining_rules::{ADDRESS_SYNTAX, Joined};
pub use joining_rules::{
    APOSTROPHES, BACKWARD_ERAS, COMPOUND_HYPHEN, ELIDED_PREFIXES, LINEARIZER_TABLE, Linearization,
    MARK_SOUND_TABLE, MARK_TABLE, MERIDIEM_ONCE, MERIDIEM_UNSAID, MeridiemOnce, NUMBERS_IN_ROWS,
    PAUSE_MARK, POSSESSIVE_SUFFIX, SILENT_MARKS, WORD_SEPARATOR, WRITTEN_COMPOUND, WordSeparator,
};
use linearize::linearize_pieces;
pub use linearize::{SpokenPiece, linearize};
pub use outcome::{GrammarRespoken, grammar_choice_respoken};
use outcome::{span_tokens, spoken_outcome, timed_linearization};
pub(crate) use words::{
    closing_bracket, ends_sentence, full_stop, identifier_boundary, leading_word_letters,
    spaced_word_char, trailing_word_letters, word_letter, word_letter_flags,
};

/// A normalized sentence with its envelope.
#[derive(Debug, Clone, PartialEq)]
pub struct Normalized {
    /// The spoken sentence: [`Normalized::pieces`] concatenated.
    pub text: String,
    /// The analysis, every span's outcome filled in.
    pub analysis: SentenceAnalysis,
    /// The tables of the verbalizer that spoke it, which say how its pieces
    /// are put together ([`Linearization`]).
    pub tables: Arc<LocaleTables>,
    /// The analysis's [`Analysis::paths`].
    pub paths: Vec<ClassifiedPath>,
    /// The analysis's [`Analysis::scorer_failures`].
    pub scorer_failures: Vec<ScorerFailure>,
}

impl Normalized {
    /// The spoken sentence as pieces, in order, each spoken token with the
    /// code points of the written sentence it speaks; concatenated, they are
    /// `text`. A sentence with nothing analyzed is its written form, one
    /// piece over all of it.
    pub fn pieces(&self) -> Vec<SpokenPiece> {
        pieces(&self.analysis, &self.tables)
    }
}

/// [`Normalized::pieces`] of `analysis`, its outcomes filled in and joined
/// as `tables` say.
pub fn pieces(analysis: &SentenceAnalysis, tables: &LocaleTables) -> Vec<SpokenPiece> {
    if nothing_analyzed(analysis) {
        return vec![SpokenPiece {
            text: analysis.input.clone(),
            range: Some(CodepointRange::new(0, analysis.input.chars().count())),
        }];
    }
    linearize_pieces(analysis, Linearization::of(tables.catalogues()))
}

/// Whether nothing of the sentence was analyzed: a NUL byte, no path, a
/// pathological grammar output.
fn nothing_analyzed(analysis: &SentenceAnalysis) -> bool {
    analysis.status != AnalysisStatus::Ok && analysis.tokens.is_empty()
}

/// Run the pipeline.
pub fn normalize(grammar: &Grammar, sentence: &str) -> Result<Normalized, Error> {
    let mut timings = Timings::default();
    normalize_timed(grammar, sentence, &mut timings)
}

/// Run the pipeline, accumulating FST wall-clock time into `timings`.
pub fn normalize_timed(
    grammar: &Grammar,
    sentence: &str,
    timings: &mut Timings,
) -> Result<Normalized, Error> {
    normalize_timed_with_scorer(grammar, sentence, timings, None)
}

/// [`normalize_timed`] scored by `scorer` in place of the grammar's own
/// (`None`: the grammar's): [`analyze_timed_with_scorer`], then
/// [`speak_timed`].
pub fn normalize_timed_with_scorer(
    grammar: &Grammar,
    sentence: &str,
    timings: &mut Timings,
    scorer: Option<&dyn crate::scorer::Scorer>,
) -> Result<Normalized, Error> {
    let analysis = analyze_timed_with_scorer(grammar, sentence, timings, scorer)?;
    grammar.speak_timed(analysis, timings)
}

/// A sentence analyzed by one grammar: every span with its candidates and
/// the chosen one, no span spoken yet. It names the classifier and the
/// verbalizer that built it, and only that verbalizer speaks it
/// ([`speak_timed`]): its candidates were heard, and the model chose among
/// them, through that verbalizer and its locale tables.
#[derive(Debug, Clone)]
pub struct Analysis {
    /// The classifier archive that built the analysis; `None` for a grammar
    /// assembled without archive bytes ([`Grammar::fingerprint`]).
    pub classifier: Option<ArtifactDigest>,
    /// The verbalizer the candidates were heard through; `None` for a
    /// verbalizer assembled without archive bytes ([`Verbalizer::fingerprint`]).
    pub verbalizer: Option<VerbalizerFingerprint>,
    /// The envelope: every span's outcome is still `Pending`.
    pub sentence: SentenceAnalysis,
    /// The spoken forms of the structures the analysis already spoke, which
    /// [`speak_timed`] reuses.
    pub(crate) spoken: SpokenForms,
    /// The classifier paths the regions' candidates were drawn from, by rank,
    /// after the paths that give no reading are dropped; empty unless
    /// [`crate::GrammarConfig::keep_paths`].
    pub paths: Vec<ClassifiedPath>,
    /// The scorer's failures, one per region a search of the sentence
    /// judged that needed the model and kept the grammar's choice (a region
    /// searched again counts again).
    pub scorer_failures: Vec<ScorerFailure>,
    /// Whether the sentence ran out of the compositions one sentence may run
    /// (`classify::sentence_compositions`): a later search found no path, so
    /// the reading may be poorer than the grammar's.
    pub compositions_spent: bool,
}

/// Two analyses are equal where all but their spoken-form caches are: a
/// cache holds what the analysis's verbalizer says of its structures.
impl PartialEq for Analysis {
    fn eq(&self, other: &Self) -> bool {
        self.classifier == other.classifier
            && self.verbalizer == other.verbalizer
            && self.sentence == other.sentence
            && self.paths == other.paths
            && self.scorer_failures == other.scorer_failures
            && self.compositions_spent == other.compositions_spent
    }
}

impl Analysis {
    /// The grammar that built the analysis, when both of its archives were
    /// opened from disk or bytes.
    pub fn grammar(&self) -> Option<GrammarFingerprint> {
        Some(GrammarFingerprint {
            classifier: self.classifier?,
            verbalizer: self.verbalizer?,
        })
    }
}

/// Classify a sentence and choose one candidate per span with `scorer`, or
/// the grammar's own scorer when `None`.
pub fn analyze_timed_with_scorer(
    grammar: &Grammar,
    sentence: &str,
    timings: &mut Timings,
    scorer: Option<&dyn crate::scorer::Scorer>,
) -> Result<Analysis, Error> {
    analyze_written(
        grammar,
        sentence,
        &crate::directive::WrittenSpans::default(),
        timings,
        scorer,
    )
}

/// [`analyze_timed_with_scorer`] of a sentence with the spans its caller
/// marks as written, each kept as written and never read by the classifier
/// ([`crate::directive::WrittenSpans`]).
pub fn analyze_written(
    grammar: &Grammar,
    sentence: &str,
    written: &crate::directive::WrittenSpans,
    timings: &mut Timings,
    scorer: Option<&dyn crate::scorer::Scorer>,
) -> Result<Analysis, Error> {
    let classified = crate::classify::classify_speaking(
        grammar,
        sentence,
        written,
        &grammar.config().n_best,
        timings,
        scorer,
    )?;
    Ok(Analysis {
        classifier: grammar
            .fingerprint
            .map(|fingerprint| fingerprint.classifier),
        verbalizer: grammar.verbalizer().fingerprint().copied(),
        sentence: classified.analysis,
        paths: classified.paths,
        spoken: classified.spoken,
        scorer_failures: classified.scorer_failures,
        compositions_spent: classified.compositions_spent,
    })
}

/// Verbalize every span of `analysis` under `fallback` and linearize the
/// sentence. A sentence with nothing analyzed keeps its written form, as an
/// unverbalizable span does; under `FallbackPolicy::RefuseSentence` either
/// is an error instead. An analysis built by a grammar with another
/// verbalizer is [`Error::UnpairedAnalysis`].
pub fn speak_timed(
    verbalizer: &Verbalizer,
    analysis: Analysis,
    fallback: FallbackPolicy,
    timings: &mut Timings,
) -> Result<Normalized, Error> {
    if analysis.verbalizer.as_ref() != verbalizer.fingerprint() {
        return Err(Error::UnpairedAnalysis {
            analysis: analysis.verbalizer,
            verbalizer: verbalizer.fingerprint().copied(),
        });
    }
    let paths = analysis.paths;
    let spoken = analysis.spoken;
    let scorer_failures = analysis.scorer_failures;
    let mut analysis = analysis.sentence;
    if nothing_analyzed(&analysis) {
        // The fallback policy decides, as it does for a span.
        if fallback == FallbackPolicy::RefuseSentence {
            return Err(Error::SentenceNotAnalyzed {
                status: analysis.status,
            });
        }
        return Ok(Normalized {
            text: analysis.input.clone(),
            analysis,
            tables: Arc::clone(verbalizer.tables()),
            paths,
            scorer_failures,
        });
    }
    let linearization = timed_linearization(verbalizer.catalogues(), timings);
    let span_tokens = span_tokens(&analysis)?;
    for (index, span) in analysis.spans.iter_mut().enumerate() {
        let source_token = span_tokens[index];
        let outcome = spoken_outcome(
            verbalizer,
            linearization,
            &spoken,
            span,
            source_token,
            timings,
        );
        match outcome {
            Ok(outcome) => span.outcome = outcome,
            Err(reason) => {
                let policy = fallback;
                if policy == FallbackPolicy::RefuseSentence {
                    analysis.status = AnalysisStatus::NoPath;
                    return Err(Error::SentenceRefused {
                        span: span.range.slice(&analysis.input).to_string(),
                        reason,
                    });
                }
                span.outcome = Outcome::Unverbalizable {
                    reason,
                    policy_applied: policy,
                };
            }
        }
    }
    let text = linearize(&analysis, linearization);
    Ok(Normalized {
        text,
        analysis,
        tables: Arc::clone(verbalizer.tables()),
        paths,
        scorer_failures,
    })
}

#[cfg(test)]
mod tests;
