use night_heron_structure::envelope::UnverbalizableReason;

/// Pipeline failures. Per-span failures are *outcomes* in the envelope, not
/// errors; these are the ones that stop a sentence or a load.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    /// The backend could not load or run an FST.
    #[error("backend: {0}")]
    Backend(#[from] crate::backend::BackendError),
    /// A FAR entry is missing.
    #[error("FAR {far} has no entry {key:?}")]
    MissingEntry {
        /// The archive.
        far: String,
        /// The key.
        key: String,
    },
    /// An FST carries no symbol table on the side quark needs.
    #[error("{what} carries no symbol table")]
    NoSymbolTable {
        /// Which FST/side.
        what: &'static str,
    },
    /// The FAR's `#quark=<major>` does not match the runtime's schema.
    #[error("quark major version mismatch: FAR declares {far:?}, runtime is {runtime}")]
    VersionMismatch {
        /// The FAR's major, if declared.
        far: Option<u32>,
        /// The runtime's major.
        runtime: u32,
    },
    /// The row classifier's output symbols are not the classifier's and its
    /// row markers: a symbol of the classifier is missing or has another
    /// label.
    #[error("the row classifier's symbols differ from the classifier's at {name:?}")]
    RowsSymbols {
        /// The classifier's symbol that differs.
        name: String,
    },
    /// The symbol table is malformed.
    #[error("symbol table: {0}")]
    SymbolTable(night_heron_quark::Error),
    /// The `ORDER` entry could not be read.
    #[error("ORDER table: {0}")]
    Order(String),
    /// The locale tables could not be read.
    #[error("locale tables: {0}")]
    Tables(String),
    /// A span its caller marks as written is empty, ends past its sentence
    /// or overlaps another ([`crate::directive::WrittenSpans`]).
    #[error("the written span {range:?} is empty, past the sentence or overlaps another")]
    WrittenSpan {
        /// The span.
        range: night_heron_structure::envelope::CodepointRange,
    },
    /// The configuration's language tag names no language the locale
    /// parameters know.
    #[error("language: {0}")]
    Language(String),
    /// Under `strict_candidates`, a grammar-emitted candidate failed to
    /// marshal, alone or merged with another wording of its reading, or
    /// broke a structural rule.
    #[error("invalid candidate {rendering}: {reason}")]
    InvalidCandidate {
        /// The wire rendering.
        rendering: String,
        /// Why.
        reason: String,
    },
    /// Under `FallbackPolicy::RefuseSentence`, the sentence had no analysis
    /// to verbalize (a NUL byte, no classifier path, a pathological path).
    #[error("sentence refused: not analyzed ({status:?})")]
    SentenceNotAnalyzed {
        /// The analysis status.
        status: night_heron_structure::envelope::AnalysisStatus,
    },
    /// An analysis offered to a verbalizer other than the one it was heard
    /// through: its candidates were spoken, and chosen among, with that
    /// verbalizer and its locale tables.
    #[error(
        "the analysis was heard through the verbalizer {}, but this verbalizer is {}",
        describe_verbalizer(analysis),
        describe_verbalizer(verbalizer)
    )]
    UnpairedAnalysis {
        /// The verbalizer the analysis was heard through.
        analysis: Option<crate::fingerprint::VerbalizerFingerprint>,
        /// The verbalizer it was offered to.
        verbalizer: Option<crate::fingerprint::VerbalizerFingerprint>,
    },
    /// An analysis whose sentence layer and spans disagree: a span no token
    /// names, or a token naming a span that does not exist.
    #[error("malformed analysis: {0}")]
    MalformedAnalysis(String),
    /// Under `FallbackPolicy::RefuseSentence`, a span could not be verbalized.
    #[error("sentence refused: {span:?} is unverbalizable: {reason:?}")]
    SentenceRefused {
        /// The span text.
        span: String,
        /// Why.
        reason: UnverbalizableReason,
    },
}

fn describe_verbalizer(verbalizer: &Option<crate::fingerprint::VerbalizerFingerprint>) -> String {
    match verbalizer {
        Some(fingerprint) => fingerprint.to_string(),
        None => "(no fingerprint)".to_string(),
    }
}
