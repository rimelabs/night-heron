//! The text-normalization runtime: classify a sentence with an FST grammar,
//! assemble the ambiguity envelope from the n-best paths, choose one
//! candidate per span, verbalize it, linearize the sentence.
//!
//! ```text
//! sentence ──bytes──▶ classifier FST ──n-best paths──▶ quark::parse_path
//!     ──▶ structure::from_quark + constraints ──▶ AnalyzedSpan { candidates }
//!     ──▶ Scorer ──▶ chosen ──▶ ORDER serialize ──▶ verbalizer FST ──▶ words
//! ```
//!
//! A sentence's bytes are composed with the classifier (the classifier
//! FAR's `TOKENIZE_AND_CLASSIFY` entry); each n-best path is parsed as a
//! quark stream ([`quark`]) and marshalled into the typed structure
//! ([`structure`]); the sentence's candidates are checked against the
//! structural rules in one run and assembled into the envelope
//! ([`classify`]); a [`Scorer`] chooses one per span (the grammar's weight
//! by default, or the span scorer model in `scorer::onnx` when the `scorer`
//! feature is enabled, paired with the grammar ([`fingerprint`])); the chosen
//! structure is serialized in the
//! verbalizer's `ORDER` ([`verbalizer::order`]) with the fields derived from the locale
//! tables ([`tables`]), spoken through the verbalizer FST (the verbalizer
//! FAR's `ALL` entry, [`verbalizer`]) and the pieces are linearized
//! ([`normalize`]). Every reading removed from a listing before the scorer
//! is removed through `classify::refusal::refuse` and names its
//! [`structure::envelope::Refusal`]; a search again without glued points
//! replaces a listing whole, offering only its paths that keep what the
//! first listing said. A `spell()` directive bypasses the classifier
//! ([`directive`]).
//!
//! The FST operations sit behind the [`backend`] traits: the OpenFST
//! implementation ([`openfst_backend`]) runs against compiled FAR archives,
//! and an in-memory fake (`testing::fake_backend`, `testing::toy_grammar`)
//! exercises the pipeline in tests. The fakes and the comparison helpers
//! (`testing::compare`) are compiled only for tests and with the `testing`
//! feature.

// Unsafe code is allowed in one place: the FST bridge under
// `openfst_backend`, which crosses raw pointers to OpenFST objects.
#![deny(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub mod backend;
pub mod classify;
pub mod directive;
pub mod distribution;
pub mod dropped;
/// Pipeline errors.
pub mod error;
pub mod fingerprint;
pub mod grammar;
mod letters;
pub mod normalize;
pub mod number_format;
pub mod openfst_backend;
mod quotation;
pub mod scorer;
pub mod tables;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod unicode_fold;
pub mod verbalizer;
pub mod whitespace;

pub use classify::Timings;
pub use error::Error;
pub use fingerprint::{ArtifactDigest, GrammarFingerprint, VerbalizerFingerprint};
pub use grammar::{Grammar, GrammarConfig};
pub use letters::LetterStyle;
pub use normalize::{Analysis, GrammarRespoken, Normalized, SpokenPiece, grammar_choice_respoken};
pub use scorer::{GrammarWeightScorer, Scorer};
pub use tables::LocaleTables;
pub use unicode_fold::UnicodeFold;
pub use verbalizer::Verbalizer;
pub use verbalizer::order::{OrderEntry, OrderKey, OrderTable};

pub use night_heron_quark as quark;
pub use night_heron_structure as structure;
