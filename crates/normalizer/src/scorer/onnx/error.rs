//! The span scorer's construction and inference errors ([`SpanScorerError`]).

use std::path::PathBuf;

use crate::fingerprint::GrammarFingerprint;

/// Span scorer construction and inference errors.
#[derive(Debug, thiserror::Error)]
pub enum SpanScorerError {
    /// A sidecar file could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The file.
        path: PathBuf,
        /// The input/output error.
        source: std::io::Error,
    },
    /// A sidecar file could not be parsed or violated the contract.
    #[error("contract violation in {path}: {message}")]
    Contract {
        /// The file.
        path: PathBuf,
        /// What was wrong.
        message: String,
    },
    /// The export was trained against another grammar than the one it would
    /// score.
    #[error(
        "the model export {export} is paired with the grammar {model}, but \
     the grammar is {grammar}: a model scores only the grammar it was \
     trained against"
    )]
    Unpaired {
        /// The export directory.
        export: PathBuf,
        /// The fingerprint the export's `io.json` declares.
        model: String,
        /// The fingerprint of the grammar offered.
        grammar: GrammarFingerprint,
    },
    /// The deference threshold is not a probability.
    #[error("deference threshold {0} is not in [0, 1]")]
    Threshold(f64),
    /// The language's unspeakable glyphs file is malformed.
    #[error("unspeakable glyphs: {0}")]
    UnspeakableGlyphs(String),
    /// The tokenizer failed to load or run.
    #[error("tokenizer: {0}")]
    Tokenizer(String),
    /// ONNX Runtime failed.
    #[error("onnxruntime: {0}")]
    OnnxRuntime(String),
    /// The inference backend failed to run a batch.
    #[error("span scorer inference: {0}")]
    Inference(String),
    /// A batch submitted to the inference backend failed.
    #[error("span scorer batch failed")]
    Batch {
        /// The underlying backend error.
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl SpanScorerError {
    pub(super) fn onnx_runtime(error: impl std::fmt::Display) -> Self {
        SpanScorerError::OnnxRuntime(error.to_string())
    }
}
