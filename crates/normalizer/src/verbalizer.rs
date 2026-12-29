//! A loaded verbalizer: the verbalizer FST, its symbol table, the `ORDER`
//! table and the locale tables. It speaks a node, and an analysis heard
//! through it. One verbalizer is shared, behind an `Arc`, by the grammars
//! whose classifiers analyze with it and by whatever speaks their analyses.

use std::path::Path as FilePath;
use std::sync::Arc;

use night_heron_quark as quark;
use night_heron_structure::catalogue::Catalogues;
use night_heron_structure::envelope::{FallbackPolicy, UnverbalizableReason};
use night_heron_structure::node::Node;

use crate::backend::{Archive, Backend, Transducer};
use crate::classify::Timings;
use crate::error::Error;
use crate::fingerprint::{ArtifactDigest, VerbalizerFingerprint};
use crate::grammar::{symbol_table, text_entry};
use crate::letters::LetterStyle;
use crate::normalize::{Analysis, Normalized};
use crate::tables::LocaleTables;
use order::OrderTable;

pub mod order;
pub mod speak;

/// The verbalizer FAR's verbalizer entry.
pub const VERBALIZE_ENTRY: &str = "ALL";
/// The verbalizer FAR's `ORDER` entry.
pub const ORDER_ENTRY: &str = "ORDER";
/// The verbalizer FAR's optional `NUMBER_WORDS` entry: a byte-to-byte
/// transducer that replaces each reference the verbalizer says with its
/// words and copies every other byte. A reference selects a number's rule set
/// or a code's letter run: 0x1C, the held transducer's index plus one, the
/// value's bytes with each ASCII digit as 0x10 plus its value, 0x1D.
pub const NUMBER_WORDS_ENTRY: &str = "NUMBER_WORDS";

/// A loaded verbalizer. `Send + Sync`: share one behind an `Arc`.
pub struct Verbalizer {
    pub(crate) transducer: Box<dyn Transducer>,
    /// The `NUMBER_WORDS` entry, applied to what `transducer` says; `None`
    /// where the verbalizer says every word itself.
    pub(crate) held_words: Option<Box<dyn Transducer>>,
    /// The verbalizer's input-side symbol table.
    pub(crate) symbols: quark::SymbolTable,
    pub(crate) order: OrderTable,
    pub(crate) tables: Arc<LocaleTables>,
    /// The identity of the archive's bytes and the tables when the verbalizer
    /// was opened from disk or bytes ([`Verbalizer::open_with`],
    /// [`Verbalizer::from_bytes_with`]); `None` for a verbalizer assembled
    /// directly from a transducer ([`Verbalizer::from_parts`]).
    pub(crate) fingerprint: Option<VerbalizerFingerprint>,
    /// How a spoken sentence writes its spelled letters.
    pub(crate) letter_style: LetterStyle,
}

impl Verbalizer {
    /// Open the verbalizer FAR with OpenFST. Reads the archive bytes once so
    /// the verbalizer carries a fingerprint matching the bytes parsed.
    pub fn open(
        verbalize_far: impl AsRef<FilePath>,
        tables: Arc<LocaleTables>,
    ) -> Result<Verbalizer, Error> {
        Verbalizer::open_with(
            &crate::openfst_backend::OpenFstBackend,
            verbalize_far.as_ref(),
            tables,
        )
    }

    /// Open the verbalizer FAR with any backend. Reads the archive bytes once
    /// and delegates to [`Verbalizer::from_bytes_with`] so the opened archive
    /// and its fingerprint come from the exact same bytes.
    pub fn open_with(
        backend: &dyn Backend,
        verbalize_far: &FilePath,
        tables: Arc<LocaleTables>,
    ) -> Result<Verbalizer, Error> {
        let bytes = std::fs::read(verbalize_far).map_err(|error| {
            Error::Backend(crate::backend::BackendError::Failed {
                operation: "FAR open",
                message: format!("{}: {error}", verbalize_far.display()),
            })
        })?;
        Verbalizer::from_bytes_named(backend, &bytes, &verbalize_far.to_string_lossy(), tables)
    }

    /// Open the verbalizer FAR from memory (`sttable` bytes) with OpenFST.
    pub fn from_bytes(verbalize: &[u8], tables: Arc<LocaleTables>) -> Result<Verbalizer, Error> {
        Verbalizer::from_bytes_with(&crate::openfst_backend::OpenFstBackend, verbalize, tables)
    }

    /// [`Verbalizer::from_bytes`] with any backend.
    pub fn from_bytes_with(
        backend: &dyn Backend,
        verbalize: &[u8],
        tables: Arc<LocaleTables>,
    ) -> Result<Verbalizer, Error> {
        Verbalizer::from_bytes_named(backend, verbalize, "<verbalize bytes>", tables)
    }

    /// Open the verbalizer from `verbalize` bytes, reporting `name` in
    /// missing-entry errors, and attach its fingerprint.
    fn from_bytes_named(
        backend: &dyn Backend,
        verbalize: &[u8],
        name: &str,
        tables: Arc<LocaleTables>,
    ) -> Result<Verbalizer, Error> {
        let archive = backend.open_bytes(verbalize)?;
        let mut verbalizer = Verbalizer::from_archive(archive.as_ref(), name, tables)?;
        verbalizer.fingerprint = Some(VerbalizerFingerprint {
            tables: verbalizer.tables.digest(),
            verbalizer: ArtifactDigest::of_bytes(verbalize),
        });
        Ok(verbalizer)
    }

    /// Assemble from an open archive: the verbalizer entry and `ORDER`.
    fn from_archive(
        archive: &dyn Archive,
        name: &str,
        tables: Arc<LocaleTables>,
    ) -> Result<Verbalizer, Error> {
        let entries = archive.entry_names()?;
        for key in [VERBALIZE_ENTRY, ORDER_ENTRY] {
            if !entries.iter().any(|entry| entry == key) {
                return Err(Error::MissingEntry {
                    far: name.to_string(),
                    key: key.to_string(),
                });
            }
        }
        let transducer = archive.get(VERBALIZE_ENTRY)?;
        let order = OrderTable::parse(&text_entry(archive, ORDER_ENTRY)?).map_err(Error::Order)?;
        let mut verbalizer = Verbalizer::from_parts(transducer, order, tables)?;
        if entries.iter().any(|entry| entry == NUMBER_WORDS_ENTRY) {
            verbalizer.held_words = Some(archive.get(NUMBER_WORDS_ENTRY)?);
        }
        Ok(verbalizer)
    }

    /// Assemble from a loaded transducer, whose symbol table must carry the
    /// schema's major version.
    pub fn from_parts(
        transducer: Box<dyn Transducer>,
        order: OrderTable,
        tables: Arc<LocaleTables>,
    ) -> Result<Verbalizer, Error> {
        let symbols = symbol_table(transducer.input_symbols(), "the verbalizer's input side")?;
        Ok(Verbalizer {
            transducer,
            held_words: None,
            symbols,
            order,
            tables,
            fingerprint: None,
            letter_style: LetterStyle::default(),
        })
    }

    /// This verbalizer writing a spoken sentence's spelled letters in
    /// `style`. A candidate's spoken form keeps the language's joined letters
    /// whatever the style.
    pub fn with_letter_style(mut self, style: LetterStyle) -> Verbalizer {
        self.letter_style = style;
        self
    }

    /// The locale tables.
    pub fn tables(&self) -> &Arc<LocaleTables> {
        &self.tables
    }

    /// The catalogues derived fields are computed from.
    pub fn catalogues(&self) -> &Catalogues {
        self.tables.catalogues()
    }

    /// The `ORDER` table.
    pub fn order(&self) -> &OrderTable {
        &self.order
    }

    /// The verbalizer's input-side symbol table.
    pub fn symbols(&self) -> &quark::SymbolTable {
        &self.symbols
    }

    /// The identity of the archive and the tables, for a verbalizer opened
    /// from disk or from bytes.
    pub fn fingerprint(&self) -> Option<&VerbalizerFingerprint> {
        self.fingerprint.as_ref()
    }

    /// The minor-unit observation for a currency `Quantity` with a decimal
    /// tail (`minor_digits` from the tables); `None` for anything else.
    pub fn minor_unit_reading(
        &self,
        node: &Node,
    ) -> Option<night_heron_structure::MinorUnitReading> {
        night_heron_structure::minor_unit_reading(
            &night_heron_structure::to_quark(node),
            self.catalogues(),
        )
    }

    /// The verbalizer's input labels for a node (the serialized V stream).
    pub fn verbalizer_input(&self, node: &Node) -> Result<Vec<i32>, UnverbalizableReason> {
        speak::verbalizer_input(self, node)
    }

    /// Verbalize one node: the spoken string, or why it cannot be spoken.
    pub fn verbalize(&self, node: &Node) -> Result<String, UnverbalizableReason> {
        speak::verbalize(self, node)
    }

    /// [`Verbalizer::verbalize`] with the letter marks
    /// ([`crate::letters`]) still in the words.
    pub(crate) fn verbalize_marked(
        &self,
        linearization: crate::normalize::Linearization<'_>,
        node: &Node,
    ) -> Result<String, UnverbalizableReason> {
        speak::verbalize_marked(self, linearization, node)
    }

    /// Another spoken form of `node` tied with its best
    /// ([`speak::tied_spoken`]).
    pub fn tied_spoken(&self, node: &Node) -> Result<Option<String>, UnverbalizableReason> {
        speak::tied_spoken(self, node)
    }

    /// The spoken string of a literal verbalizer input, held words expanded,
    /// or `None` when no reader accepts it.
    pub fn speak_labels(&self, labels: &[i32]) -> Result<Option<String>, Error> {
        let Some(path) = self.transducer.best_path(labels)? else {
            return Ok(None);
        };
        let failed = |message: String| {
            Error::Backend(crate::backend::BackendError::Failed {
                operation: "verbalizer output",
                message,
            })
        };
        let bytes = path
            .output_bytes()
            .map_err(|label| failed(format!("non-byte label {label}")))?;
        let bytes = match speak::expand_held_words(self.held_words.as_deref(), &bytes, "the input")
        {
            Ok(bytes) => bytes,
            Err(UnverbalizableReason::NoPath { .. }) => return Ok(None),
            Err(reason) => return Err(failed(format!("{reason:?}"))),
        };
        let spoken =
            String::from_utf8(bytes).map_err(|_| failed("bytes that are not UTF-8".to_string()))?;
        Ok(Some(
            spoken.split_whitespace().collect::<Vec<_>>().join(" "),
        ))
    }

    /// Verbalize every span of an analysis heard through this verbalizer,
    /// apply `fallback` and linearize: the second half of
    /// [`crate::Grammar::normalize`]. An analysis heard through another
    /// verbalizer is refused ([`Error::UnpairedAnalysis`]).
    pub fn speak_timed(
        &self,
        analysis: Analysis,
        fallback: FallbackPolicy,
        timings: &mut Timings,
    ) -> Result<Normalized, Error> {
        crate::normalize::speak_timed(self, analysis, fallback, timings)
    }
}
