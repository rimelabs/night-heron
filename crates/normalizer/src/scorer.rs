//! Candidate scoring: the `Scorer` trait. `GrammarWeightScorer` is the
//! default, grammar-only implementation; a model-backed scorer implements
//! the same trait and records its judgement in the envelope. With the
//! `scorer` feature enabled, `onnx::OnnxScorer` provides an ONNX span
//! scorer exported with its sidecars; [`components`] is its label encoding.

use night_heron_structure::envelope::CodepointRange;
pub use night_heron_structure::envelope::Deferral;
use night_heron_structure::envelope::{Candidate, UnverbalizableReason};
use night_heron_structure::node::Node;

pub mod components;
#[cfg(feature = "scorer")]
#[cfg_attr(docsrs, doc(cfg(feature = "scorer")))]
pub mod onnx;

/// What a scorer sees besides the candidates.
#[derive(Clone, Copy)]
pub struct SpanContext<'a> {
    /// The whole sentence.
    pub input: &'a str,
    /// The span's text.
    pub text: &'a str,
    /// The span, in code points over `input`.
    pub range: CodepointRange,
    /// Region-level verbalization of one candidate node — the same path
    /// the chosen candidate takes (`Grammar::verbalize`). A model-backed
    /// scorer needs it for the fallback-tier masking (a candidate the
    /// grammar cannot speak is never model-selectable); the grammar
    /// scorer ignores it.
    pub speak: &'a dyn Fn(&Node) -> Result<String, UnverbalizableReason>,
}

impl std::fmt::Debug for SpanContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpanContext")
            .field("input", &self.input)
            .field("text", &self.text)
            .field("range", &self.range)
            .finish_non_exhaustive()
    }
}

/// What a model-backed scorer decided, for the envelope's provenance
/// (`Decider::Model`, `Candidate::model_score`).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelJudgement {
    /// Model version string (the export's identity).
    pub version: String,
    /// Per-candidate model probability: the softmax probability of the
    /// candidate's label; `None` for candidates the model did not score
    /// (masked fallback-tier candidates).
    pub probabilities: Vec<Option<f64>>,
    /// The model's chosen candidate: `Some(candidate index)` when the
    /// model argmax is accepted (tau + component policy) and maps to a
    /// speakable bearer; `None` when the model deferred.
    pub accepted: Option<usize>,
    /// The argmax label's softmax probability.
    pub probability: f64,
    /// Why the model deferred, when it did; `None` when it accepted.
    pub deferral: Option<Deferral>,
}

/// A scoring result: the per-candidate scores the pipeline decides on,
/// plus the model's judgement when a model ran on the span.
#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    /// One score per candidate, in order.
    pub scores: Vec<f64>,
    /// `Some` iff a model scored this span (it may still have deferred).
    pub model: Option<ModelJudgement>,
    /// Why a model that the span needed did not judge it, where it failed;
    /// the grammar's choice stands.
    pub failure: Option<ScorerFailure>,
}

/// How a model-backed scorer failed a span that needed its judgement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScorerFailure {
    /// A candidate's rendering could not be encoded as a label.
    Encoding,
    /// The tokenizer could not read the sentence.
    Tokenizer {
        /// The tokenizer's error, as it reads.
        cause: String,
    },
    /// The sentence was cut to the model's length before the span, so the
    /// model reads none of it.
    Truncated,
    /// The model's inference failed.
    Inference {
        /// The inference backend's error, as it reads.
        cause: String,
    },
}

impl ScorerFailure {
    /// The stable name: `encoding`, `tokenizer`, `truncated`,
    /// `inference`.
    pub fn name(&self) -> &'static str {
        match self {
            ScorerFailure::Encoding => "encoding",
            ScorerFailure::Tokenizer { .. } => "tokenizer",
            ScorerFailure::Truncated => "truncated",
            ScorerFailure::Inference { .. } => "inference",
        }
    }

    /// The error behind the failure, where one is: the tokenizer's or the
    /// inference backend's.
    pub fn cause(&self) -> Option<&str> {
        match self {
            ScorerFailure::Tokenizer { cause } | ScorerFailure::Inference { cause } => Some(cause),
            ScorerFailure::Encoding | ScorerFailure::Truncated => None,
        }
    }
}

/// Scores the candidates of one span. Higher is better. The pipeline picks
/// the highest score and breaks exact ties by the lowest `grammar_rank`,
/// so with equal scores the grammar's one-best wins (OpenFST
/// `ShortestPath` tie ordering).
pub trait Scorer: Send + Sync {
    /// One score per candidate, in order.
    fn score(&self, context: SpanContext<'_>, candidates: &[Candidate]) -> Vec<f64>;

    /// Scores plus the model judgement, when there is one. The default
    /// wraps [`Scorer::score`]; a model-backed scorer overrides this and
    /// implements `score` in terms of it.
    fn judge(&self, context: SpanContext<'_>, candidates: &[Candidate]) -> Scored {
        Scored {
            scores: self.score(context, candidates),
            model: None,
            failure: None,
        }
    }

    /// Judge every analyzed span of one sentence, in order: one
    /// [`Scored`] per span. The default judges the spans one by one; a
    /// model-backed scorer runs them together.
    fn judge_spans(&self, spans: &[(SpanContext<'_>, &[Candidate])]) -> Vec<Scored> {
        spans
            .iter()
            .map(|(context, candidates)| self.judge(*context, candidates))
            .collect()
    }

    /// A name for the envelope's provenance.
    fn name(&self) -> &str;
}

/// Scores by the grammar's weight alone: `-grammar_weight`.
#[derive(Debug, Default, Clone, Copy)]
pub struct GrammarWeightScorer;

/// The grammar-only score vector: `-grammar_weight` per candidate. A
/// model-backed scorer returns exactly this when it defers, so the
/// grammar choice reproduces by construction through [`choose`].
pub fn grammar_weight_scores(candidates: &[Candidate]) -> Vec<f64> {
    candidates
        .iter()
        .map(|candidate| -candidate.source.grammar_weight)
        .collect()
}

impl Scorer for GrammarWeightScorer {
    fn score(&self, _context: SpanContext<'_>, candidates: &[Candidate]) -> Vec<f64> {
        grammar_weight_scores(candidates)
    }

    fn name(&self) -> &str {
        "grammar_weight"
    }
}

/// The index of the chosen candidate: highest score, ties to the lowest
/// grammar rank. `None` when there are no candidates.
pub fn choose(candidates: &[Candidate], scores: &[f64]) -> Option<usize> {
    (0..candidates.len()).min_by(|&a, &b| {
        scores[b].total_cmp(&scores[a]).then_with(|| {
            candidates[a]
                .source
                .grammar_rank
                .cmp(&candidates[b].source.grammar_rank)
        })
    })
}
