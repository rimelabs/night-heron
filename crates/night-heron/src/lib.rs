//! Night Heron: a neurosymbolic approach to text normalization combining
//! compiled OpenFST WFST grammars and structural constraints with an optional
//! neural ONNX span scorer.
//!
//! This crate is the curated library facade over `night-heron-normalizer`,
//! `night-heron-structure`, and `night-heron-quark`. It re-exports the stable
//! runtime API for loading compiled OpenFST grammars, classifying and
//! disambiguating spans, and linearizing spoken output.
//!
//! # Grammar-only normalization
//!
//! By default, `night-heron` compiles with zero ONNX Runtime dependency and
//! chooses readings by grammar weight:
//!
//! ```rust,no_run
//! use night_heron::{Grammar, UnicodeFold};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let grammar = Grammar::open_dir("./en", "en")?;
//! let input = UnicodeFold::default().fold("Dr. Smith paid $4.20 on 4/20.");
//! let normalized = grammar.normalize(&input)?;
//! println!("{}", normalized.text);
//! # Ok(())
//! # }
//! ```
//!
//! [`Grammar::normalize`] preserves 1:1 codepoint offsets from its input string
//! so every span range in [`Normalized::analysis`] indexes the string passed to
//! it. Because [`UnicodeFold::fold`] can expand ligatures or compatibility
//! punctuation 1:N, apply it before calling `normalize` whenever folding raw
//! text.
//!
//! # Contextual disambiguation with the ONNX span scorer
//!
//! Enable the `scorer` Cargo feature to load a paired `OnnxScorer` export
//! alongside the grammar:
//!
//! ```rust,ignore
//! use std::path::Path;
//!
//! use night_heron::{Grammar, LoadOptions, OnnxScorer, UnspeakableGlyphs};
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let grammar = Grammar::open_dir("./en", "en")?;
//!     let fingerprint = grammar
//!         .fingerprint()
//!         .expect("disk-opened grammar carries a fingerprint");
//!     let glyphs = UnspeakableGlyphs::from_bytes(
//!         &std::fs::read("./en/unspeakable_glyphs.txt")?,
//!     )?;
//!     let scorer = OnnxScorer::load(
//!         Path::new("./en/scorer"),
//!         fingerprint,
//!         glyphs,
//!         LoadOptions::default(),
//!     )?;
//!     let grammar = grammar.with_scorer(Box::new(scorer));
//!     println!("{}", grammar.normalize("Meet at 42 Oak St. on 4/20.")?.text);
//!     Ok(())
//! }
//! ```
//!
//! # Feature flags
//!
//! - `default`: enables `ort-download-binaries` (a no-op until `scorer` is also
//!   enabled).
//! - `scorer`: enables `OnnxScorer`, `LoadOptions`, `Execution`,
//!   `ExportContract`, `JudgedSpans`, `UnspeakableGlyphs`, `SpanScorerError`,
//!   and `check_pairing`.
//! - `ort-download-binaries`: downloads prebuilt CPU ONNX Runtime libraries via
//!   `rustls` when `scorer` is enabled.
//! - `ort-load-dynamic`: enables `scorer` and loads a system `libonnxruntime`
//!   shared library via `ORT_DYLIB_PATH` at runtime.
//! - `cuda`: enables `scorer` and the ONNX Runtime CUDA execution provider.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub use night_heron_normalizer::backend::NBestConfig;
pub use night_heron_normalizer::directive::WrittenSpans;
pub use night_heron_normalizer::scorer::{ModelJudgement, Scored, ScorerFailure, SpanContext};
pub use night_heron_normalizer::{
    Analysis, ArtifactDigest, Error, Grammar, GrammarConfig, GrammarFingerprint, GrammarRespoken,
    GrammarWeightScorer, LetterStyle, LocaleTables, Normalized, OrderEntry, OrderKey, OrderTable,
    Scorer, SpokenPiece, Timings, UnicodeFold, Verbalizer, VerbalizerFingerprint,
    grammar_choice_respoken,
};

#[cfg(feature = "scorer")]
#[cfg_attr(docsrs, doc(cfg(feature = "scorer")))]
pub use night_heron_normalizer::scorer::onnx::{
    Execution, ExportContract, JudgedSpans, LoadOptions, OnnxScorer, SpanScorerError,
    UnspeakableGlyphs, check_pairing,
};

pub use night_heron_quark as quark;
pub use night_heron_structure as structure;
