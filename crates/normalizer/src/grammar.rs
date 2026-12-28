//! A loaded grammar: the classifier and its symbol table, and the
//! verbalizer it speaks candidates with, shared with whatever else holds it.

use std::path::Path as FilePath;
use std::sync::Arc;

use night_heron_quark as quark;
use night_heron_structure::catalogue::Catalogues;
use night_heron_structure::constraints::locale::Locale;
use night_heron_structure::envelope::{CodepointRange, FallbackPolicy, SentenceAnalysis};
use night_heron_structure::marshal::Strictness;
use night_heron_structure::node::Node;
use night_heron_structure::schema;

use crate::backend::{Backend, NBestConfig, Transducer};
use crate::error::Error;
use crate::fingerprint::{ArtifactDigest, GrammarFingerprint};
use crate::normalize::{Analysis, Normalized};
use crate::scorer::{GrammarWeightScorer, Scorer};
use crate::verbalizer::Verbalizer;
use crate::verbalizer::order::OrderTable;

/// Configuration.
#[derive(Clone)]
pub struct GrammarConfig {
    /// Language tag recorded in every analysis; the structural rules
    /// consult its locale's parameters (`en` is `en-Latn-US`), and a tag of
    /// no language they know refuses the grammar ([`Error::Language`]).
    pub language: String,
    /// Classifier FAR entry.
    pub classify_key: String,
    /// The n-best search.
    pub n_best: NBestConfig,
    /// Strict or lenient marshalling.
    pub strictness: Strictness,
    /// What to do with an unverbalizable span.
    pub fallback: FallbackPolicy,
    /// Whether an invalid grammar-emitted candidate fails the sentence
    /// (instead of being removed with a diagnostic).
    pub strict_candidates: bool,
    /// Grammar version recorded in the provenance.
    pub grammar_version: String,
    /// Whether an analysis keeps the classifier paths its candidates were
    /// drawn from ([`Analysis::paths`]).
    pub keep_paths: bool,
}

impl GrammarConfig {
    /// The configuration of a grammar of `language`: strict marshalling,
    /// the default search, written forms shipped for an unverbalizable
    /// span, and nothing else kept.
    pub fn new(language: impl Into<String>) -> Self {
        GrammarConfig {
            language: language.into(),
            classify_key: "TOKENIZE_AND_CLASSIFY".into(),
            n_best: NBestConfig::default(),
            strictness: Strictness::Strict,
            fallback: FallbackPolicy::ShipWrittenForm,
            strict_candidates: false,
            grammar_version: String::new(),
            keep_paths: false,
        }
    }
}

/// A loaded grammar. `Send + Sync`: share one behind an `Arc` across threads.
pub struct Grammar {
    pub(crate) classifier: Box<dyn Transducer>,
    /// The classifier's output-side symbol table.
    pub(crate) classifier_symbols: quark::SymbolTable,
    /// The verbalizer candidates are spoken with.
    pub(crate) verbalizer: Arc<Verbalizer>,
    pub(crate) config: GrammarConfig,
    /// The locale whose parameters the structural rules consult, resolved
    /// from `config.language`.
    pub(crate) locale: &'static Locale,
    /// The eras whose years count backward, which the structural rules read
    /// ([`crate::normalize::BACKWARD_ERAS`]).
    pub(crate) backward_eras: Vec<String>,
    pub(crate) scorer: Box<dyn Scorer>,
    /// The identity of the classifier's bytes and the verbalizer when both
    /// were opened from disk or bytes ([`Grammar::open_with`],
    /// [`Grammar::from_bytes_with`], [`Verbalizer::open_with`],
    /// [`Verbalizer::from_bytes_with`]); `None` otherwise.
    pub(crate) fingerprint: Option<GrammarFingerprint>,
    /// The classifier with the grammar's row markers
    /// ([`Grammar::with_rows`]); `None` names no rows.
    pub(crate) rows: Option<Rows>,
}

/// The classifier built with the row markers of the grammar's weights
/// (`#row+<row>`, `#row-<row>`): the classifier's every path, each with the
/// markers of the rows that weigh it.
pub(crate) struct Rows {
    pub(crate) classifier: Box<dyn Transducer>,
    /// Its output-side symbol table, which names the markers.
    pub(crate) symbols: quark::SymbolTable,
    /// The labels of its markers.
    pub(crate) markers: Vec<crate::backend::Label>,
}

impl Grammar {
    /// Open the classifier FAR of a grammar of `language` with OpenFST,
    /// speaking with `verbalizer`. Reads the archive bytes once so the
    /// grammar carries a fingerprint matching the bytes parsed.
    pub fn open(
        classify_far: impl AsRef<FilePath>,
        verbalizer: Arc<Verbalizer>,
        language: &str,
    ) -> Result<Grammar, Error> {
        Grammar::open_with(
            &crate::openfst_backend::OpenFstBackend,
            classify_far.as_ref(),
            verbalizer,
            GrammarConfig::new(language),
        )
    }

    /// Open with any backend and configuration. Reads the archive bytes once
    /// and delegates to [`Grammar::from_bytes_with`] so the opened archive
    /// and its fingerprint come from the exact same bytes.
    pub fn open_with(
        backend: &dyn Backend,
        classify_far: &FilePath,
        verbalizer: Arc<Verbalizer>,
        config: GrammarConfig,
    ) -> Result<Grammar, Error> {
        let bytes = std::fs::read(classify_far).map_err(|error| {
            Error::Backend(crate::backend::BackendError::Failed {
                operation: "FAR open",
                message: format!("{}: {error}", classify_far.display()),
            })
        })?;
        Grammar::from_bytes_named(
            backend,
            &bytes,
            &classify_far.to_string_lossy(),
            verbalizer,
            config,
        )
    }

    /// Open a grammar from a directory containing `classify.far`,
    /// `verbalize.far`, and `tables.tsv` with OpenFST.
    pub fn open_dir(dir: impl AsRef<FilePath>, language: &str) -> Result<Grammar, Error> {
        Grammar::open_dir_with(dir, GrammarConfig::new(language))
    }

    /// [`Grammar::open_dir`] with an explicit [`GrammarConfig`].
    pub fn open_dir_with(
        dir: impl AsRef<FilePath>,
        config: GrammarConfig,
    ) -> Result<Grammar, Error> {
        let dir = dir.as_ref();
        let tables_path = dir.join("tables.tsv");
        let tables_bytes = std::fs::read(&tables_path)
            .map_err(|error| Error::Tables(format!("{}: {error}", tables_path.display())))?;
        let tables = Arc::new(crate::tables::LocaleTables::from_bytes(&tables_bytes)?);
        let verbalizer = Arc::new(Verbalizer::open(dir.join("verbalize.far"), tables)?);
        Grammar::open_with(
            &crate::openfst_backend::OpenFstBackend,
            &dir.join("classify.far"),
            verbalizer,
            config,
        )
    }

    /// Open the classifier from memory (`sttable` bytes) with OpenFST.
    pub fn from_bytes(
        classify: &[u8],
        verbalizer: Arc<Verbalizer>,
        language: &str,
    ) -> Result<Grammar, Error> {
        Grammar::from_bytes_with(
            &crate::openfst_backend::OpenFstBackend,
            classify,
            verbalizer,
            GrammarConfig::new(language),
        )
    }

    /// [`Grammar::from_bytes`] with any backend and configuration.
    pub fn from_bytes_with(
        backend: &dyn Backend,
        classify: &[u8],
        verbalizer: Arc<Verbalizer>,
        config: GrammarConfig,
    ) -> Result<Grammar, Error> {
        Grammar::from_bytes_named(backend, classify, "<classify bytes>", verbalizer, config)
    }

    /// Open the classifier from `classify` bytes, reporting `name` in
    /// missing-entry errors, and attach the fingerprint of `classify` when
    /// `verbalizer` carries one.
    fn from_bytes_named(
        backend: &dyn Backend,
        classify: &[u8],
        name: &str,
        verbalizer: Arc<Verbalizer>,
        config: GrammarConfig,
    ) -> Result<Grammar, Error> {
        let archive = backend.open_bytes(classify)?;
        let mut grammar = Grammar::from_archive(archive.as_ref(), name, verbalizer, config)?;
        grammar.fingerprint =
            grammar
                .verbalizer
                .fingerprint()
                .map(|verbalizer| GrammarFingerprint {
                    classifier: ArtifactDigest::of_bytes(classify),
                    verbalizer: *verbalizer,
                });
        Ok(grammar)
    }

    /// Assemble from an open classifier archive.
    fn from_archive(
        archive: &dyn crate::backend::Archive,
        name: &str,
        verbalizer: Arc<Verbalizer>,
        config: GrammarConfig,
    ) -> Result<Grammar, Error> {
        if !archive.entry_names()?.contains(&config.classify_key) {
            return Err(Error::MissingEntry {
                far: name.to_string(),
                key: config.classify_key.clone(),
            });
        }
        let classifier = archive.get(&config.classify_key)?;
        Grammar::from_parts(classifier, verbalizer, config)
    }

    /// Assemble from a loaded classifier, whose symbol table must carry the
    /// schema's major version.
    pub fn from_parts(
        classifier: Box<dyn Transducer>,
        verbalizer: Arc<Verbalizer>,
        config: GrammarConfig,
    ) -> Result<Grammar, Error> {
        let classifier_symbols =
            symbol_table(classifier.output_symbols(), "the classifier's output side")?;
        let backward_eras = crate::normalize::Linearization::of(verbalizer.catalogues())
            .backward_eras()
            .map(str::to_string)
            .collect();
        Ok(Grammar {
            classifier,
            classifier_symbols,
            verbalizer,
            locale: Locale::get(&config.language).map_err(Error::Language)?,
            backward_eras,
            config,
            scorer: Box::new(GrammarWeightScorer),
            fingerprint: None,
            rows: None,
        })
    }

    /// Name the rows behind each candidate (`CandidateSource::rows`) from
    /// `classifier`, this grammar's classifier built with its row markers;
    /// the analysis is otherwise the classifier's own. Refused unless its
    /// symbols are the classifier's, each under the same label, and the
    /// markers.
    pub fn with_rows(mut self, classifier: Box<dyn Transducer>) -> Result<Grammar, Error> {
        let symbols = symbol_table(
            classifier.output_symbols(),
            "the row classifier's output side",
        )?;
        if let Some((_, name)) = self
            .classifier_symbols
            .entries()
            .into_iter()
            .find(|&(label, name)| symbols.label(name) != Some(label))
        {
            return Err(Error::RowsSymbols {
                name: name.to_string(),
            });
        }
        let markers = symbols
            .entries()
            .into_iter()
            .filter(|(label, _)| symbols.row(*label).is_some())
            .filter_map(|(label, _)| crate::backend::Label::try_from(label).ok())
            .collect();
        self.rows = Some(Rows {
            classifier,
            symbols,
            markers,
        });
        Ok(self)
    }

    /// The verbalizer candidates are spoken with.
    pub fn verbalizer(&self) -> &Arc<Verbalizer> {
        &self.verbalizer
    }

    /// The catalogues of the verbalizer's locale tables.
    pub fn catalogues(&self) -> &Catalogues {
        self.verbalizer.catalogues()
    }

    /// Load-time warnings from the locale tables (unknown attribute names).
    pub fn load_warnings(&self) -> &[String] {
        self.verbalizer.tables().warnings()
    }

    /// The minor-unit observation for a currency `Quantity` with a decimal
    /// tail (`minor_digits` from the tables); `None` for anything else.
    pub fn minor_unit_reading(
        &self,
        node: &Node,
    ) -> Option<night_heron_structure::MinorUnitReading> {
        self.verbalizer.minor_unit_reading(node)
    }

    /// Replace the scorer.
    pub fn with_scorer(mut self, scorer: Box<dyn Scorer>) -> Self {
        self.scorer = scorer;
        self
    }

    /// The identity of the grammar, for a classifier and a verbalizer both
    /// opened from disk or from bytes.
    pub fn fingerprint(&self) -> Option<&GrammarFingerprint> {
        self.fingerprint.as_ref()
    }

    /// The configuration.
    pub fn config(&self) -> &GrammarConfig {
        &self.config
    }

    /// The verbalizer's `ORDER` table.
    pub fn order(&self) -> &OrderTable {
        self.verbalizer.order()
    }

    /// Whether it names the rows behind each candidate
    /// ([`Grammar::with_rows`]).
    pub fn names_rows(&self) -> bool {
        self.rows.is_some()
    }

    /// The classifier's symbol table.
    pub fn classifier_symbols(&self) -> &quark::SymbolTable {
        &self.classifier_symbols
    }

    /// Classify a sentence: the ambiguity envelope with every span decided.
    pub fn classify(&self, sentence: &str) -> Result<SentenceAnalysis, Error> {
        crate::classify::classify(self, sentence)
    }

    /// Classify with an explicit n-best configuration.
    pub fn classify_with(
        &self,
        sentence: &str,
        n_best: &NBestConfig,
    ) -> Result<SentenceAnalysis, Error> {
        crate::classify::classify_with(self, sentence, n_best)
    }

    /// The verbalizer's input labels for a node (the serialized V stream).
    pub fn verbalizer_input(
        &self,
        node: &Node,
    ) -> Result<Vec<i32>, night_heron_structure::envelope::UnverbalizableReason> {
        self.verbalizer.verbalizer_input(node)
    }

    /// The verbalizer's input-side symbol table.
    pub fn verbalizer_symbols(&self) -> &quark::SymbolTable {
        self.verbalizer.symbols()
    }

    /// The spoken string of a literal verbalizer input, or `None` when no
    /// reader accepts it.
    pub fn speak_labels(&self, labels: &[i32]) -> Result<Option<String>, Error> {
        self.verbalizer.speak_labels(labels)
    }

    /// Verbalize one node: the spoken string, or why it cannot be spoken.
    pub fn verbalize(
        &self,
        node: &Node,
    ) -> Result<String, night_heron_structure::envelope::UnverbalizableReason> {
        self.verbalizer.verbalize(node)
    }

    /// [`Grammar::normalize`] with FST wall-clock time accumulated into
    /// `timings`.
    pub fn normalize_timed(
        &self,
        sentence: &str,
        timings: &mut crate::classify::Timings,
    ) -> Result<Normalized, Error> {
        crate::normalize::normalize_timed(self, sentence, timings)
    }

    /// Classify, decide, verbalize every span, linearize.
    pub fn normalize(&self, sentence: &str) -> Result<Normalized, Error> {
        crate::normalize::normalize(self, sentence)
    }

    /// Classify a sentence and choose one candidate per span: the first
    /// half of [`Grammar::normalize`], whose second half is
    /// [`Grammar::speak_timed`]. `scorer` overrides the grammar's scorer
    /// for this call; `None` uses the grammar's own.
    pub fn analyze_timed_with_scorer(
        &self,
        sentence: &str,
        timings: &mut crate::classify::Timings,
        scorer: Option<&dyn crate::scorer::Scorer>,
    ) -> Result<Analysis, Error> {
        crate::normalize::analyze_timed_with_scorer(self, sentence, timings, scorer)
    }

    /// [`Grammar::analyze_timed_with_scorer`] of a sentence with the spans
    /// its caller marks as written ([`crate::directive::WrittenSpans`]).
    pub fn analyze_written(
        &self,
        sentence: &str,
        written: &crate::directive::WrittenSpans,
        timings: &mut crate::classify::Timings,
        scorer: Option<&dyn crate::scorer::Scorer>,
    ) -> Result<Analysis, Error> {
        crate::normalize::analyze_written(self, sentence, written, timings, scorer)
    }

    /// The quotations of `text` whose marks face each other and can be
    /// nothing but quotation marks (`“It ended. We left.”`; not `"…"`, `'…'`
    /// or `‘…’`), each from its opening mark to its closing mark, both
    /// included, in code points, as the classifier pairs them when it reads
    /// `text` as one sentence.
    pub fn quotations(&self, text: &str) -> Vec<CodepointRange> {
        // As the classifier reads a sentence: folded, one code point per code
        // point.
        let folded = crate::whitespace::fold(text);
        crate::quotation::Quotations::of(
            &folded.chars().collect::<Vec<_>>(),
            crate::normalize::Linearization::of(self.catalogues()),
        )
        .unambiguous()
        .to_vec()
    }

    /// [`Grammar::normalize`] of a sentence with the spans its caller marks
    /// as written ([`crate::directive::WrittenSpans`]).
    pub fn normalize_written(
        &self,
        sentence: &str,
        written: &crate::directive::WrittenSpans,
    ) -> Result<Normalized, Error> {
        let mut timings = crate::classify::Timings::default();
        let analysis = self.analyze_written(sentence, written, &mut timings, None)?;
        self.speak_timed(analysis, &mut timings)
    }

    /// Speak an analysis through this grammar's verbalizer under its
    /// fallback policy: the second half of [`Grammar::normalize`]
    /// ([`Verbalizer::speak_timed`]).
    pub fn speak_timed(
        &self,
        analysis: Analysis,
        timings: &mut crate::classify::Timings,
    ) -> Result<Normalized, Error> {
        self.verbalizer
            .speak_timed(analysis, self.config.fallback, timings)
    }

    /// [`Grammar::normalize_timed`] scored by `scorer` in place of the
    /// grammar's own for this call.
    pub fn normalize_timed_with_scorer(
        &self,
        sentence: &str,
        timings: &mut crate::classify::Timings,
        scorer: Option<&dyn crate::scorer::Scorer>,
    ) -> Result<Normalized, Error> {
        crate::normalize::normalize_timed_with_scorer(self, sentence, timings, scorer)
    }
}

/// A FAR data entry (a linear byte acceptor) as text.
pub(crate) fn text_entry(
    archive: &dyn crate::backend::Archive,
    key: &str,
) -> Result<String, Error> {
    let entry = archive.get(key)?;
    let paths = entry.paths(1)?;
    let bytes = paths
        .first()
        .ok_or_else(|| Error::Order(format!("the {key} entry accepts nothing")))?
        .output_bytes()
        .map_err(|label| Error::Order(format!("non-byte label {label} in {key}")))?;
    String::from_utf8(bytes).map_err(|_| Error::Order(format!("{key} is not UTF-8")))
}

pub(crate) fn symbol_table(
    pairs: Option<Vec<(i32, String)>>,
    what: &'static str,
) -> Result<quark::SymbolTable, Error> {
    let pairs = pairs.ok_or(Error::NoSymbolTable { what })?;
    let mut entries = Vec::with_capacity(pairs.len());
    for (label, name) in pairs {
        if let Ok(label) = u32::try_from(label) {
            entries.push((label, name));
        }
    }
    let table = quark::SymbolTable::from_pairs(entries).map_err(Error::SymbolTable)?;
    if table.major_version() != Some(schema::MAJOR) {
        return Err(Error::VersionMismatch {
            far: table.major_version(),
            runtime: schema::MAJOR,
        });
    }
    Ok(table)
}
