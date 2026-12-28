//! The field inventory of the quark wire schema, in Rust.
//!
//! Everything here is transcribed by hand and checked against the schema JSON
//! export (`data/structures.json`), field by field, by
//! `tests/schema_matches_quark.rs`. It drives the generic halves of
//! marshalling (which names are known, which are signature-bearing, what
//! value kind and cardinality), schema order for serialization and
//! signatures, and the canonical symbol table.

use crate::node::CoreKind;
use crate::vocabulary::*;

/// Schema major version, serialized into the symbol table as `#quark=1`.
pub const MAJOR: u32 = 1;

/// How many values a field may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cardinality {
    /// At most one.
    Single,
    /// Repeated; emission order kept.
    Repeated,
}

/// The vocabulary of a text-valued field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vocabulary {
    /// Copied from the input.
    Open,
    /// Enumerated here.
    Closed(&'static [&'static str]),
    /// A named generated catalogue (finite, so closed for the signature).
    Table(&'static str),
}

/// Which nodes a node-valued field accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildKind {
    /// Any core.
    Any,
    /// Exactly this type.
    Of(CoreKind),
    /// One of these types (`node:Text|SequencePosition`). Recorded from the
    /// schema; the marshaller and validator check only `Of`.
    OneOf(&'static [CoreKind]),
}

/// What a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    /// Text with the given vocabulary.
    Text(Vocabulary),
    /// A nested node.
    Node(ChildKind),
}

/// How a field participates in the signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureClass {
    /// By value (closed text only).
    ByValue,
    /// By presence.
    ByPresence,
    /// Never (open written forms kept for the written-form rule only).
    Never,
    /// Node-valued, recursive.
    Recursive,
}

/// One field of one type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldSpec {
    /// Wire name.
    pub name: &'static str,
    /// Cardinality.
    pub cardinality: Cardinality,
    /// Value kind.
    pub value: ValueKind,
    /// Signature participation.
    pub signature: SignatureClass,
    /// Derived: computed by the marshaller from other fields of the node,
    /// never emitted by a grammar, no `FIELD` label in the symbol table;
    /// always closed text. It exists to key an `ORDER` entry.
    pub derived: bool,
}

/// The three categories of type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeCategory {
    /// One of the orthographic-ambiguity types: `Quantity`, `Identifier`,
    /// `TemporalName`, `SequencePosition`, `IndexVector`, `DistributivePair`,
    /// `Interval`, `Text`.
    Core,
    /// A wrapper over typed children with named slots.
    Construction,
    /// The residue of segmentation.
    Sequence,
}

/// One type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeSpec {
    /// The Rust discriminant.
    pub kind: CoreKind,
    /// Category.
    pub category: TypeCategory,
    /// Fields in schema order.
    pub fields: &'static [FieldSpec],
    /// Realization attributes this type may carry.
    pub attributes: &'static [&'static str],
    /// Closed field whose value selects a spoken order in the verbalizer's
    /// `ORDER` table.
    pub order_discriminator: Option<&'static str>,
}

/// One realization attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttributeSpec {
    /// Wire name.
    pub name: &'static str,
    /// Closed values, or the catalogue of the one table-valued attribute
    /// (`language`, `Table("bcp47_registry")`); never `Open`.
    pub vocabulary: Vocabulary,
}

const fn single(
    name: &'static str,
    vocabulary: Vocabulary,
    signature: SignatureClass,
) -> FieldSpec {
    FieldSpec {
        name,
        cardinality: Cardinality::Single,
        value: ValueKind::Text(vocabulary),
        signature,
        derived: false,
    }
}

const fn derived(name: &'static str, values: &'static [&'static str]) -> FieldSpec {
    FieldSpec {
        name,
        cardinality: Cardinality::Single,
        value: ValueKind::Text(Vocabulary::Closed(values)),
        // Never in the signature: a derived field is a function of fields
        // that already are.
        signature: SignatureClass::Never,
        derived: true,
    }
}

const fn repeated(
    name: &'static str,
    vocabulary: Vocabulary,
    signature: SignatureClass,
) -> FieldSpec {
    FieldSpec {
        name,
        cardinality: Cardinality::Repeated,
        value: ValueKind::Text(vocabulary),
        signature,
        derived: false,
    }
}

const fn child(name: &'static str, kind: ChildKind) -> FieldSpec {
    FieldSpec {
        name,
        cardinality: Cardinality::Single,
        value: ValueKind::Node(kind),
        signature: SignatureClass::Recursive,
        derived: false,
    }
}

const fn children(name: &'static str, kind: ChildKind) -> FieldSpec {
    FieldSpec {
        name,
        cardinality: Cardinality::Repeated,
        value: ValueKind::Node(kind),
        signature: SignatureClass::Recursive,
        derived: false,
    }
}

use ChildKind::*;
use SignatureClass::*;
use Vocabulary::*;

const MAGNITUDE: Vocabulary = Closed(PowerOfTen::VALUES);
const APPROXIMATION: Vocabulary = Closed(Approximation::VALUES);
const UNIT: Vocabulary = Table("unit_catalogue");
const DENOMINATION: Vocabulary = Closed(Denomination::VALUES);

/// `Quantity`: amount on a scale; chain = `part` repeated ≥ 2 with no
/// integer/unit on the outer node (Q1).
pub const QUANTITY: TypeSpec = TypeSpec {
    kind: CoreKind::Quantity,
    category: TypeCategory::Core,
    fields: &[
        single("sign", Closed(Sign::VALUES), ByValue),
        single("integer", Open, ByPresence),
        single("decimal_tail", Open, ByPresence),
        single("numerator", Open, ByPresence),
        single("denominator", Open, ByPresence),
        single("power", Open, ByPresence),
        single("magnitude", MAGNITUDE, ByValue),
        single("magnitude_written", Open, Never),
        single("unit", UNIT, ByValue),
        single("denomination", DENOMINATION, ByValue),
        repeated("per_unit", UNIT, ByValue),
        single("unit_written", Open, Never),
        single("unit_denominator_amount", Open, ByPresence),
        derived("unit_class", UnitClass::VALUES),
        single("approximation", APPROXIMATION, ByValue),
        single("approximation_written", Open, Never),
        children("part", Of(CoreKind::Quantity)),
    ],
    attributes: &[
        "grouping",
        "zero_word",
        "unit_wording",
        "minor_unit_style",
        "magnitude_wording",
        "gender",
        "number",
        "case",
        "definiteness",
        "agreement_provenance",
        "numeral_system",
        "language",
        "register",
        "decimal_mark",
    ],
    order_discriminator: Some("unit_class"),
};

/// `Identifier`: a label; segments are whitespace-free runs, each preceded
/// by its closed separator.
pub const IDENTIFIER: TypeSpec = TypeSpec {
    kind: CoreKind::Identifier,
    category: TypeCategory::Core,
    fields: &[
        single("scheme", Closed(IdentifierScheme::VALUES), ByValue),
        repeated("separator", Closed(IdentifierSeparator::VALUES), ByValue),
        repeated("segment", Open, ByPresence),
        single("country_code", Open, ByPresence),
        single("extension", Open, ByPresence),
        single("postal_country", Table("iso3166"), ByValue),
        single("electronic_kind", Closed(ElectronicKind::VALUES), ByValue),
        single("protocol", Open, ByPresence),
        single("username", Open, ByPresence),
        repeated("host", Open, ByPresence),
        single("port", Open, ByPresence),
        single("path", Open, ByPresence),
        single("query", Open, ByPresence),
        single("fragment", Open, ByPresence),
    ],
    attributes: &[
        "grouping",
        "zero_word",
        "separator_reading",
        "letter_pronunciation",
        "language",
    ],
    order_discriminator: Some("scheme"),
};

/// `TemporalName`: calendar, clock and fiscal parts flattened.
pub const TEMPORAL_NAME: TypeSpec = TypeSpec {
    kind: CoreKind::TemporalName,
    category: TypeCategory::Core,
    fields: &[
        single("written_order", Closed(WrittenOrder::VALUES), ByValue),
        single("weekday", Closed(Weekday::VALUES), ByValue),
        single("day", Open, ByPresence),
        single("day_suffix_written", Open, Never),
        single("month", Closed(Month::VALUES), ByValue),
        single("year", Open, ByPresence),
        single("era", Table("era_table"), ByValue),
        single("named_era", Closed(NamedEra::VALUES), ByValue),
        single("named_era_written", Open, Never),
        single("decade", Open, ByPresence),
        single("century", Open, ByPresence),
        single("season_second_year", Open, ByPresence),
        single("role", Closed(YearPairRole::VALUES), ByValue),
        single("part_of_period", Closed(PartOfPeriod::VALUES), ByValue),
        single("hour", Open, ByPresence),
        single("minute", Open, ByPresence),
        single("second", Open, ByPresence),
        single("meridiem", Closed(Meridiem::VALUES), ByValue),
        single("named_time", Closed(NamedTime::VALUES), ByValue),
        single("day_part", Closed(DayPart::VALUES), ByValue),
        single("zone", Open, ByPresence),
        single("utc_offset", Open, ByPresence),
        single("fiscal_period", Closed(FiscalPeriod::VALUES), ByValue),
    ],
    attributes: &[
        "date_order",
        "year_reading",
        "day_form",
        "article",
        "clock_style",
        "zero_word",
        "gender",
        "number",
        "case",
        "definiteness",
        "agreement_provenance",
        "language",
        "register",
    ],
    order_discriminator: Some("written_order"),
};

/// `SequencePosition`: a position in an ordered series.
pub const SEQUENCE_POSITION: TypeSpec = TypeSpec {
    kind: CoreKind::SequencePosition,
    category: TypeCategory::Core,
    fields: &[
        single("value", Open, ByPresence),
        single(
            "construction",
            Closed(PositionConstruction::VALUES),
            ByValue,
        ),
        single("written_form", Closed(PositionWrittenForm::VALUES), ByValue),
        single("suffix_written", Open, Never),
        single("counter", Table("counter_catalogue"), ByValue),
    ],
    attributes: &[
        "position_form",
        "article",
        "gender",
        "number",
        "case",
        "definiteness",
        "agreement_provenance",
        "language",
        "register",
    ],
    order_discriminator: None,
};

/// `IndexVector`: an ordered vector of independent bounded indexes.
pub const INDEX_VECTOR: TypeSpec = TypeSpec {
    kind: CoreKind::IndexVector,
    category: TypeCategory::Core,
    fields: &[
        single("scheme", Closed(IndexScheme::VALUES), ByValue),
        single("separator", Closed(IndexSeparator::VALUES), ByValue),
        repeated("component", Open, ByPresence),
    ],
    attributes: &["separator_reading", "prefix_letter", "year_reading"],
    order_discriminator: None,
};

/// `DistributivePair`: two (or three, or for a `series` more) independent
/// values in a conventional pairing whose role is the content.
pub const DISTRIBUTIVE_PAIR: TypeSpec = TypeSpec {
    kind: CoreKind::DistributivePair,
    category: TypeCategory::Core,
    fields: &[
        single("role", Closed(PairRole::VALUES), ByValue),
        children("part", Any),
        single("unit", UNIT, ByValue),
        single("denomination", DENOMINATION, ByValue),
        repeated("per_unit", UNIT, ByValue),
        single("unit_written", Open, Never),
        single("unit_denominator_amount", Open, ByPresence),
        single("magnitude", MAGNITUDE, ByValue),
        single("magnitude_written", Open, Never),
    ],
    attributes: &["connector"],
    order_discriminator: Some("role"),
};

/// `Interval`: one stretch between two endpoints of the same kind.
pub const INTERVAL: TypeSpec = TypeSpec {
    kind: CoreKind::Interval,
    category: TypeCategory::Core,
    fields: &[
        child("from", Any),
        child("to", Any),
        single("end_abbreviated", Closed(EndAbbreviated::VALUES), ByValue),
        single("intro", Open, ByPresence),
        single("approximation", APPROXIMATION, ByValue),
        single("approximation_written", Open, Never),
        single("unit", UNIT, ByValue),
        single("denomination", DENOMINATION, ByValue),
        repeated("per_unit", UNIT, ByValue),
        single("unit_written", Open, Never),
        single("unit_denominator_amount", Open, ByPresence),
        single("magnitude", MAGNITUDE, ByValue),
        single("magnitude_written", Open, Never),
    ],
    attributes: &["connector", "unit_once"],
    order_discriminator: None,
};

/// `Text`: exactly one of words / written+expansion / spelled /
/// symbol+reading; the variant is derived.
pub const TEXT: TypeSpec = TypeSpec {
    kind: CoreKind::Text,
    category: TypeCategory::Core,
    fields: &[
        single("words", Open, ByPresence),
        single("written", Open, Never),
        single("expansion", Table("expansion_table"), ByValue),
        single("expansion_class", Closed(ExpansionClass::VALUES), ByValue),
        repeated("spelled", Open, ByPresence),
        single("symbol", Open, ByPresence),
        single("reading", Table("reading_table"), ByValue),
    ],
    attributes: &["letter_separator", "case_style", "language", "register"],
    order_discriminator: None,
};

/// `HeadedNumber`: a head word governing one or more numbers.
pub const HEADED_NUMBER: TypeSpec = TypeSpec {
    kind: CoreKind::HeadedNumber,
    category: TypeCategory::Construction,
    fields: &[
        children("head", Of(CoreKind::Text)),
        children("number", Any),
        children("coordinator", Of(CoreKind::Text)),
        single("head_position", Closed(HeadPosition::VALUES), ByValue),
    ],
    attributes: &[],
    order_discriminator: Some("head_position"),
};

/// `Address`.
pub const ADDRESS: TypeSpec = TypeSpec {
    kind: CoreKind::Address,
    category: TypeCategory::Construction,
    fields: &[
        child("house_number", Of(CoreKind::Identifier)),
        children("street", Of(CoreKind::Street)),
        child("unit", Of(CoreKind::HeadedNumber)),
        children("locality", Of(CoreKind::Text)),
        child("region", Of(CoreKind::Text)),
        child("postal_code", Of(CoreKind::Identifier)),
        child("country", Of(CoreKind::Text)),
    ],
    attributes: &[],
    order_discriminator: None,
};

/// `Street`: the only construction child that is not a leaf.
pub const STREET: TypeSpec = TypeSpec {
    kind: CoreKind::Street,
    category: TypeCategory::Construction,
    fields: &[
        child("direction", Of(CoreKind::Text)),
        children("name", OneOf(&[CoreKind::Text, CoreKind::SequencePosition])),
        child("kind", Of(CoreKind::Text)),
    ],
    attributes: &[],
    order_discriminator: None,
};

/// `Citation`.
pub const CITATION: TypeSpec = TypeSpec {
    kind: CoreKind::Citation,
    category: TypeCategory::Construction,
    fields: &[
        child("volume", Of(CoreKind::Quantity)),
        child("source", Of(CoreKind::Text)),
        child("book", Of(CoreKind::Text)),
        child("section_marker", Of(CoreKind::Text)),
        child("section", Any),
        child("locator", Any),
    ],
    attributes: &[],
    order_discriminator: None,
};

/// `TitledName`: `Dr. Whitcomb` as one node, one span.
pub const TITLED_NAME: TypeSpec = TypeSpec {
    kind: CoreKind::TitledName,
    category: TypeCategory::Construction,
    fields: &[
        child("title", Of(CoreKind::Text)),
        child("name", Of(CoreKind::Text)),
    ],
    attributes: &[],
    order_discriminator: None,
};

/// `Expression`: operands and operators left to right.
pub const EXPRESSION: TypeSpec = TypeSpec {
    kind: CoreKind::Expression,
    category: TypeCategory::Construction,
    fields: &[children("element", Any)],
    attributes: &[],
    order_discriminator: None,
};

/// `Sequence`: the residue of segmentation; items positionally.
pub const SEQUENCE: TypeSpec = TypeSpec {
    kind: CoreKind::Sequence,
    category: TypeCategory::Sequence,
    fields: &[children("item", Any)],
    attributes: &[],
    order_discriminator: None,
};

/// Every type, in schema (symbol table) order.
pub const TYPES: &[TypeSpec] = &[
    QUANTITY,
    IDENTIFIER,
    TEMPORAL_NAME,
    SEQUENCE_POSITION,
    INDEX_VECTOR,
    DISTRIBUTIVE_PAIR,
    INTERVAL,
    TEXT,
    HEADED_NUMBER,
    ADDRESS,
    STREET,
    CITATION,
    TITLED_NAME,
    EXPRESSION,
    SEQUENCE,
];

/// Attachment fields, global to every type.
pub const ATTACHMENT_FIELDS: &[FieldSpec] = &[
    repeated("proclitic", Open, ByPresence),
    repeated(
        "proclitic_function",
        Closed(CliticFunction::VALUES),
        ByValue,
    ),
    repeated("enclitic", Open, ByPresence),
    repeated("enclitic_function", Closed(CliticFunction::VALUES), ByValue),
    single("suffix", Open, ByPresence),
    single("suffix_function", Closed(SuffixFunction::VALUES), ByValue),
];

/// Realization attributes, in schema order.
pub const ATTRIBUTES: &[AttributeSpec] = &[
    AttributeSpec {
        name: "grouping",
        vocabulary: Closed(DigitGrouping::VALUES),
    },
    AttributeSpec {
        name: "zero_word",
        vocabulary: Closed(ZeroWord::VALUES),
    },
    AttributeSpec {
        name: "gender",
        vocabulary: Closed(Gender::VALUES),
    },
    AttributeSpec {
        name: "number",
        vocabulary: Closed(GrammaticalNumber::VALUES),
    },
    AttributeSpec {
        name: "case",
        vocabulary: Closed(GrammaticalCase::VALUES),
    },
    AttributeSpec {
        name: "definiteness",
        vocabulary: Closed(Definiteness::VALUES),
    },
    AttributeSpec {
        name: "agreement_provenance",
        vocabulary: Closed(AgreementProvenance::VALUES),
    },
    AttributeSpec {
        name: "numeral_system",
        vocabulary: Closed(NumeralSystem::VALUES),
    },
    AttributeSpec {
        name: "language",
        vocabulary: Table("bcp47_registry"),
    },
    AttributeSpec {
        name: "register",
        vocabulary: Closed(Register::VALUES),
    },
    AttributeSpec {
        name: "article",
        vocabulary: Closed(ArticleUse::VALUES),
    },
    AttributeSpec {
        name: "unit_wording",
        vocabulary: Closed(UnitWording::VALUES),
    },
    AttributeSpec {
        name: "year_reading",
        vocabulary: Closed(YearReading::VALUES),
    },
    AttributeSpec {
        name: "date_order",
        vocabulary: Closed(DateOrder::VALUES),
    },
    AttributeSpec {
        name: "day_form",
        vocabulary: Closed(DayForm::VALUES),
    },
    AttributeSpec {
        name: "clock_style",
        vocabulary: Closed(ClockStyle::VALUES),
    },
    AttributeSpec {
        name: "connector",
        vocabulary: Closed(Connector::VALUES),
    },
    AttributeSpec {
        name: "separator_reading",
        vocabulary: Closed(SeparatorReading::VALUES),
    },
    AttributeSpec {
        name: "minor_unit_style",
        vocabulary: Closed(MinorUnitStyle::VALUES),
    },
    AttributeSpec {
        name: "magnitude_wording",
        vocabulary: Closed(MagnitudeWording::VALUES),
    },
    AttributeSpec {
        name: "position_form",
        vocabulary: Closed(PositionForm::VALUES),
    },
    AttributeSpec {
        name: "letter_pronunciation",
        vocabulary: Closed(LetterPronunciation::VALUES),
    },
    AttributeSpec {
        name: "unit_once",
        vocabulary: Closed(UnitOnce::VALUES),
    },
    AttributeSpec {
        name: "prefix_letter",
        vocabulary: Closed(PrefixLetter::VALUES),
    },
    AttributeSpec {
        name: "letter_separator",
        vocabulary: Closed(LetterSeparator::VALUES),
    },
    AttributeSpec {
        name: "case_style",
        vocabulary: Closed(CaseStyle::VALUES),
    },
    AttributeSpec {
        name: "decimal_mark",
        vocabulary: Closed(DecimalMark::VALUES),
    },
];

/// The spec of a type.
pub fn type_spec(kind: CoreKind) -> &'static TypeSpec {
    TYPES
        .iter()
        .find(|spec| spec.kind == kind)
        .expect("every CoreKind has a spec")
}

/// The spec of a type by wire name.
pub fn type_spec_by_name(name: &str) -> Option<&'static TypeSpec> {
    TYPES.iter().find(|spec| spec.kind.type_name() == name)
}

/// The spec of a field of a type, or of a global attachment field.
pub fn field_spec(kind: CoreKind, name: &str) -> Option<&'static FieldSpec> {
    type_spec(kind)
        .fields
        .iter()
        .chain(ATTACHMENT_FIELDS)
        .find(|field| field.name == name)
}

/// The spec of an attribute.
pub fn attribute_spec(name: &str) -> Option<&'static AttributeSpec> {
    ATTRIBUTES.iter().find(|spec| spec.name == name)
}

/// Whether the name is a field of *some* type.
pub fn is_known_field_name(name: &str) -> bool {
    TYPES
        .iter()
        .flat_map(|spec| spec.fields)
        .chain(ATTACHMENT_FIELDS)
        .any(|field| field.name == name)
}

/// Whether the name is signature-bearing (by value) on *some* type.
/// An unknown field by this name is a hard error in every mode: it could
/// silently merge two readings.
pub fn is_signature_bearing_name(name: &str) -> bool {
    TYPES
        .iter()
        .flat_map(|spec| spec.fields)
        .chain(ATTACHMENT_FIELDS)
        .any(|field| field.name == name && field.signature == ByValue)
}

/// Every distinct field name that has a `FIELD` label (per-type and
/// attachment; derived fields have none), sorted, as the symbol table
/// generator orders them.
pub fn field_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = TYPES
        .iter()
        .flat_map(|spec| spec.fields)
        .chain(ATTACHMENT_FIELDS)
        .filter(|field| !field.derived)
        .map(|field| field.name)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The canonical symbol table for this schema (the layout the grammar
/// toolchain writes into a FAR).
pub fn symbol_table() -> night_heron_quark::SymbolTable {
    let types: Vec<&str> = TYPES.iter().map(|spec| spec.kind.type_name()).collect();
    let attributes: Vec<&str> = ATTRIBUTES.iter().map(|spec| spec.name).collect();
    night_heron_quark::SymbolTable::canonical(MAJOR, &types, &field_names(), &attributes)
        .expect("the schema has no duplicate names")
}

#[cfg(test)]
mod tests;
