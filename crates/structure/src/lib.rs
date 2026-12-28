//! The typed linguistic structure of a text-normalization analysis.
//!
//! One uniform [`Node`] = a typed [`Core`] (one of the eight
//! orthographic-ambiguity types, six constructions, or a [`Sequence`]) +
//! [`Attachments`] (clitics and affixes glued to the span) + a
//! [`Realization`] zone of defaultable [`Hint`]s. Closed vocabularies are
//! enums; open fields are strings copied from the input; digit strings stay
//! strings.
//!
//! The crate provides:
//!
//! * [`from_quark`] / [`to_quark`]: the marshalling contract with the wire
//!   format (`night_heron_quark`), including distribution of `unit` and
//!   `magnitude` into interval endpoints and pair parts;
//! * [`constraints`]: the coded invariants that need no grammar or
//!   sentence context, as Datalog rules over the schema's declarations;
//! * [`signature()`]: the label as a pure function of the structure — closed
//!   fields by value, open fields by presence, hints never;
//! * [`distance_in_kind`] and [`assertion_delta`]: where two candidates
//!   differ;
//! * the ambiguity [`envelope`]: [`SentenceAnalysis`], [`AnalyzedSpan`],
//!   [`Candidate`], [`Decision`], [`Outcome`].
//!
//! [`schema`] is the hand-transcribed field inventory of the quark schema,
//! checked against its JSON export (`data/structures.json`) by
//! `tests/schema_matches_quark.rs`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod catalogue;
pub mod constraints;
pub mod digits;
pub mod distance;
pub mod envelope;
pub mod hint;
pub mod label;
pub mod marshal;
pub mod node;
pub mod schema;
pub mod signature;
pub mod unit;
pub mod vocabulary;

pub use catalogue::{
    Catalogues, MinorUnitReading, derived_fields, minor_unit_reading, unknown_unit,
};
pub use constraints::InvariantViolation;
pub use distance::{
    AssertionDelta, CoreDifference, DistanceInKind, assertion_delta, distance_in_kind,
};
pub use envelope::{
    AnalysisStatus, AnalyzedSpan, Candidate, CandidateSource, CandidateTier, Decider, Decision,
    DecisionStatus, DirectiveKind, FallbackPolicy, NearestRival, Outcome, PauseHint, Piece,
    SentenceAnalysis, SentenceToken, SpanLink, SpanLinkKind, SpokenWord, UnverbalizableReason,
    pieces,
};
pub use hint::Hint;
pub use marshal::{Factoring, MarshalError, Strictness, from_quark, to_quark, to_quark_with};
pub use node::{
    Address, Attachments, Citation, Core, CoreKind, Digits, DistributivePair, Expression,
    HeadedNumber, Identifier, IndexVector, Interval, Node, Quantity, Realization, Sequence,
    SequencePosition, Street, TemporalName, Text, TextVariant, TitledName,
};
pub use signature::{Signature, signature};
pub use unit::{Unit, UnitFactor};
