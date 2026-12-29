//! The span scorer: a disambiguation model exported as `span_scorer.onnx`
//! with its sidecars, implementing [`super::Scorer`].
//!
//! An export directory holds:
//! - `span_scorer.onnx`, the graph (inputs and outputs below);
//! - `io.json`, the export contract: the deference threshold
//!   (`deference.recommended_threshold.tau`), the component policy
//!   (`deference.component_policy.version`, 2) and the fingerprint of the
//!   grammar the model was trained against
//!   (`deference.component_training_counts_far.far_fingerprint`, a
//!   [`crate::GrammarFingerprint`]: classifier archive, locale tables, verbalizer
//!   archive), and, where the export declares them, the most labels a span
//!   carries (`label_capacity`, as the model was trained) and the subwords
//!   per sentence it was trained on (`maximum_sequence_length`, refused
//!   unless [`MAXIMUM_SEQUENCE_LENGTH`]);
//! - `label_components.json`, the label component vocabulary;
//! - `component_training_counts.json`, each component's training count;
//! - `fallback_tier_masking.json`, the masking version (2) (an export that
//!   sets an unknown-scheme delta, a mask by one reading's rendering, is
//!   refused);
//! - `tokenizer/tokenizer.json`, the sentence tokenizer.
//!
//! A span is scored when it has at least two unique labels after masking,
//! with at most the label capacity: the export's, else the one-best and the
//! n best of the span scorer's search ([`label_capacity`]), every backend's
//! sessions sized to it ([`Inference::label_capacity`]).
//! The span scorer featurizes it (the sentence's subwords overlapping the span,
//! and per unique label its components, weight delta, grammar-choice flag
//! and normalized rank), runs the graph and decides with the export's
//! deference rules: keep the model's argmax label only when its softmax
//! probability is at least tau, defer when the argmax label or the
//! grammar-chosen label carries a component with no training count, map
//! the label to its lowest-ranked speakable bearer, and refuse a bearer
//! whose spoken form puts a standalone glyph without sound on the tape
//! that the grammar's choice did not carry. When the model defers, or a
//! span never reaches it, the scorer returns the grammar-weight score
//! vector, so the grammar's choice is reproduced by [`super::choose`].
//!
//! A model and its grammar are a pair: the training counts and the
//! candidates the model learned from, with their spoken forms, belong to
//! one grammar and its locale tables. The span scorer loads only against the
//! fingerprint of the grammar it will score ([`crate::GrammarFingerprint`]) and
//! refuses any other.

mod collate;
mod contract;
mod deference;
mod error;
mod features;
mod inference;
mod onnx_scorer;
pub use collate::{Collated, InputData, PaddedShape, collate, collate_padded};
pub use contract::{
    COMPONENT_POLICY_VERSION, ENCODING_RULES, ExportContract, HASH_BUCKET_COUNT, MASKING_VERSION,
    MAXIMUM_COMPONENTS_PER_LABEL, MAXIMUM_LABEL_CAPACITY, MAXIMUM_SEQUENCE_LENGTH, Vocabulary,
    check_pairing, label_capacity,
};
pub use deference::{Deference, SpanDecision, UNSPEAKABLE_GLYPHS_NAME, UnspeakableGlyphs, decide};
pub use error::SpanScorerError;
pub use features::{
    CandidateInput, LabelSlot, SentenceEncoding, SkipReason, SpanFeatures, SpanFeaturization,
    fallback_tier_flags, featurize_span,
};
pub use inference::{
    Execution, GraphSource, Inference, LoadOptions, SessionInference, SpanBatch, collate_batches,
    logits_by_batch,
};
pub use onnx_scorer::{JudgedSpans, OnnxScorer};

#[cfg(test)]
mod tests;
