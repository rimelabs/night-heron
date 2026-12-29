//! A span's decision from its logits under the export's deference rules
//! ([`decide`]), and the glyphs a spoken form may not put on the tape
//! ([`UnspeakableGlyphs`]).

use super::super::Deferral;
use super::SpanScorerError;
use super::features::{CandidateInput, SpanFeatures};
use std::collections::{HashMap, HashSet};

/// The deference rules: the threshold, the component training counts and
/// the language's unspeakable glyphs.
#[derive(Debug, Clone)]
pub struct Deference {
    /// Keep the model's argmax only when its probability is at least this.
    pub tau: f64,
    /// Each label component's training count; a component absent here has
    /// none.
    pub component_training_counts: HashMap<String, u64>,
    /// The glyphs the language's verbalizer never writes of its own, which
    /// the glyph guard keeps off the tape.
    pub unspeakable_glyphs: UnspeakableGlyphs,
}

/// One span's model decision.
#[derive(Debug, Clone, PartialEq)]
pub struct SpanDecision {
    /// Softmax argmax over the span's labels (the first on exact ties).
    pub predicted_slot: usize,
    /// Its probability (single-precision softmax).
    pub max_probability: f32,
    /// Per-slot probabilities.
    pub probabilities: Vec<f32>,
    /// `max_probability >= tau`.
    pub tau_accept: bool,
    /// The argmax label or the grammar-chosen label carries a component
    /// with no training count.
    pub component_defer: bool,
    /// The lowest-ranked speakable bearer of the predicted label.
    pub bearer_candidate: Option<usize>,
    /// The chosen candidate: the bearer when accepted, else the grammar's
    /// choice.
    pub serving_candidate: usize,
    /// Why the model deferred; `None` when it accepted.
    pub deferral: Option<Deferral>,
}

/// The name the grammar toolchain writes a language's
/// [`UnspeakableGlyphs`] under, beside its tables.
pub const UNSPEAKABLE_GLYPHS_NAME: &str = "unspeakable_glyphs.txt";

/// The characters of Unicode General Category P* or S* that a language's
/// verbalizer never writes of its own: a whitespace-delimited token made
/// only of these is a raw glyph standing on the spoken tape. Read from the
/// `unspeakable_glyphs.txt` the grammar toolchain derives from the
/// language's tables: UTF-8, one character per line, each line ending in
/// `\n`. Example: `#\n$\n%\n`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnspeakableGlyphs(HashSet<char>);

impl UnspeakableGlyphs {
    /// Read the file's bytes. Text that is not UTF-8, or a line that is not
    /// one character, is [`SpanScorerError::UnspeakableGlyphs`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SpanScorerError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| SpanScorerError::UnspeakableGlyphs("the file is not UTF-8".to_string()))?;
        text.lines()
            .map(|line| {
                let mut characters = line.chars();
                match (characters.next(), characters.next()) {
                    (Some(glyph), None) => Ok(glyph),
                    _ => Err(SpanScorerError::UnspeakableGlyphs(format!(
                        "the line {line:?} is not one character"
                    ))),
                }
            })
            .collect::<Result<_, _>>()
            .map(UnspeakableGlyphs)
    }

    /// Whether `c` is one of the glyphs.
    pub fn contains(&self, c: char) -> bool {
        self.0.contains(&c)
    }
}

/// Whether every candidate is speakable and spoken the same.
pub(super) fn spoken_alike(candidates: &[CandidateInput]) -> bool {
    match candidates.first() {
        Some(first) => {
            first.spoken.is_some()
                && candidates
                    .iter()
                    .all(|candidate| candidate.spoken == first.spoken)
        }
        None => true,
    }
}

/// The standalone-glyph tokens of a spoken form, as a multiset.
fn unspeakable_tokens<'a>(spoken: &'a str, glyphs: &UnspeakableGlyphs) -> HashMap<&'a str, usize> {
    let mut tokens: HashMap<&str, usize> = HashMap::new();
    for token in spoken.split_whitespace() {
        if token.chars().all(|c| glyphs.contains(c)) {
            *tokens.entry(token).or_insert(0) += 1;
        }
    }
    tokens
}

/// Whether `proposal` puts a standalone glyph without sound on the tape
/// that `incumbent` did not already carry. An absent spoken form makes no
/// claim, so the guard abstains.
pub(super) fn introduces_unspeakable_glyph(
    proposal: Option<&str>,
    incumbent: Option<&str>,
    glyphs: &UnspeakableGlyphs,
) -> bool {
    let (Some(proposal), Some(incumbent)) = (proposal, incumbent) else {
        return false;
    };
    let carried = unspeakable_tokens(incumbent, glyphs);
    unspeakable_tokens(proposal, glyphs)
        .into_iter()
        .any(|(token, count)| count > carried.get(token).copied().unwrap_or(0))
}

fn softmax_f32(logits: &[f32]) -> Vec<f32> {
    let maximum = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let exponentials: Vec<f32> = logits.iter().map(|logit| (logit - maximum).exp()).collect();
    let total: f32 = exponentials.iter().sum();
    exponentials
        .into_iter()
        .map(|value| value / total)
        .collect()
}

/// Decide one span from its logits under the deference rules, in order:
/// below tau, then an untrained component, then the glyph guard, then a
/// missing speakable bearer defer; otherwise the bearer is chosen.
///
/// # Panics
///
/// When the inputs are not one span's: `logits` holds one logit per slot
/// of `features` (at least one), and `candidates` one input per candidate
/// `features` was built from.
pub fn decide(
    deference: &Deference,
    features: &SpanFeatures,
    logits: &[f32],
    candidates: &[CandidateInput],
) -> SpanDecision {
    let probabilities = softmax_f32(logits);
    let mut predicted_slot = 0;
    for (index, probability) in probabilities.iter().enumerate() {
        if *probability > probabilities[predicted_slot] {
            predicted_slot = index;
        }
    }
    let max_probability = probabilities[predicted_slot];
    let tau_accept = f64::from(max_probability) >= deference.tau;
    // The training counts key on component strings, untruncated.
    let untrained = |slot: usize| {
        features.slots[slot].components.iter().any(|component| {
            deference
                .component_training_counts
                .get(component)
                .copied()
                .unwrap_or(0)
                == 0
        })
    };
    let component_defer = untrained(predicted_slot) || untrained(features.grammar_slot);
    let predicted_canonical = &features.slots[predicted_slot].canonical;
    let bearer_candidate = candidates
        .iter()
        .enumerate()
        .filter(|(index, candidate)| {
            features.candidate_canonicals[*index] == *predicted_canonical && candidate.speakable
        })
        .min_by_key(|(_, candidate)| candidate.rank)
        .map(|(index, _)| index);
    let grammar_spoken = candidates
        .get(features.grammar_candidate)
        .and_then(|candidate| candidate.spoken.as_deref());
    let (serving_candidate, deferral) = if !tau_accept {
        (features.grammar_candidate, Some(Deferral::BelowTau))
    } else if component_defer {
        (
            features.grammar_candidate,
            Some(Deferral::UntrainedComponent),
        )
    } else {
        match bearer_candidate {
            Some(bearer)
                if introduces_unspeakable_glyph(
                    candidates[bearer].spoken.as_deref(),
                    grammar_spoken,
                    &deference.unspeakable_glyphs,
                ) =>
            {
                (features.grammar_candidate, Some(Deferral::GlyphGuard))
            }
            Some(bearer) => (bearer, None),
            None => (
                features.grammar_candidate,
                Some(Deferral::NoSpeakableBearer),
            ),
        }
    };
    SpanDecision {
        predicted_slot,
        max_probability,
        probabilities,
        tau_accept,
        component_defer,
        bearer_candidate,
        serving_candidate,
        deferral,
    }
}
