//! The typed node: core + attachments + realization.
//!
//! Field names follow the quark wire schema (`data/structures.json`);
//! calendar, clock, and fiscal parts and attachments are flattened, and
//! grammatical agreement is represented as four separate hints.

use night_heron_quark as quark;

use crate::hint::Hint;
use crate::unit::Unit;
use crate::vocabulary::*;

/// ASCII digits as written (after script normalization). Leading zeros are
/// meaningful: "007" and "7" are different analyses.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Digits(pub String);

impl Digits {
    /// Wrap a string.
    pub fn new(text: impl Into<String>) -> Self {
        Digits(text.into())
    }

    /// The digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether every character is an ASCII digit and there is at least one.
    pub fn is_well_formed(&self) -> bool {
        !self.0.is_empty() && self.0.bytes().all(|b| b.is_ascii_digit())
    }

    /// Numeric value, when it fits.
    pub fn value(&self) -> Option<u64> {
        self.is_well_formed().then(|| self.0.parse().ok()).flatten()
    }

    /// The digits without leading zeros ("0" for all zeros).
    pub fn canonical(&self) -> &str {
        let trimmed = self.0.trim_start_matches('0');
        if trimmed.is_empty() && !self.0.is_empty() {
            "0"
        } else {
            trimmed
        }
    }
}

impl std::fmt::Display for Digits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Discriminant of a known core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)]
pub enum CoreKind {
    Quantity,
    Identifier,
    TemporalName,
    SequencePosition,
    IndexVector,
    DistributivePair,
    Interval,
    Text,
    HeadedNumber,
    Address,
    Street,
    Citation,
    TitledName,
    Expression,
    Sequence,
}

impl CoreKind {
    /// The wire / symbol-table type name.
    pub fn type_name(self) -> &'static str {
        match self {
            CoreKind::Quantity => "Quantity",
            CoreKind::Identifier => "Identifier",
            CoreKind::TemporalName => "TemporalName",
            CoreKind::SequencePosition => "SequencePosition",
            CoreKind::IndexVector => "IndexVector",
            CoreKind::DistributivePair => "DistributivePair",
            CoreKind::Interval => "Interval",
            CoreKind::Text => "Text",
            CoreKind::HeadedNumber => "HeadedNumber",
            CoreKind::Address => "Address",
            CoreKind::Street => "Street",
            CoreKind::Citation => "Citation",
            CoreKind::TitledName => "TitledName",
            CoreKind::Expression => "Expression",
            CoreKind::Sequence => "Sequence",
        }
    }

    /// Whether this is one of the six constructions.
    pub fn is_construction(self) -> bool {
        matches!(
            self,
            CoreKind::HeadedNumber
                | CoreKind::Address
                | CoreKind::Street
                | CoreKind::Citation
                | CoreKind::TitledName
                | CoreKind::Expression
        )
    }
}

/// One analyzed span: a typed core, glued morphology, and realization hints.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Node {
    /// What the span denotes.
    pub core: Core,
    /// Clitics and affixes glued to the span (analysis).
    pub attachments: Attachments,
    /// Defaultable wording hints (never in the signature).
    pub realization: Realization,
    /// Unknown, non-signature-bearing wire members kept in lenient mode and
    /// serialized back after the schema fields.
    pub extra: Vec<quark::Member>,
}

impl Node {
    /// A node with the given core and nothing else.
    pub fn new(core: Core) -> Self {
        Node {
            core,
            ..Default::default()
        }
    }

    /// The core's discriminant, `None` for an unknown type.
    pub fn kind(&self) -> Option<CoreKind> {
        self.core.kind()
    }

    /// The wire type name.
    pub fn type_name(&self) -> &str {
        self.core.type_name()
    }

    /// Every directly nested node, in schema order.
    pub fn children(&self) -> Vec<&Node> {
        self.core.children()
    }
}

/// The closed set of cores.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Core {
    Quantity(Quantity),
    Identifier(Identifier),
    TemporalName(TemporalName),
    SequencePosition(SequencePosition),
    IndexVector(IndexVector),
    DistributivePair(DistributivePair),
    Interval(Interval),
    Text(Text),
    HeadedNumber(HeadedNumber),
    Address(Address),
    Street(Street),
    Citation(Citation),
    TitledName(TitledName),
    Expression(Expression),
    Sequence(Sequence),
    /// A type name the runtime does not know, carried through untouched.
    /// Nothing about it is silent: verbalizing it is `Unverbalizable`.
    Unknown(quark::Node),
}

impl Default for Core {
    fn default() -> Self {
        Core::Text(Text::default())
    }
}

/// The nested nodes of a [`Core`] with the schema name of the field each
/// fills, in schema order, borrowed by `$iter` and `$as` (`iter` and
/// `as_ref`, or `iter_mut` and `as_mut`): the one list of every type's
/// children.
macro_rules! child_slots {
    ($core:expr, $iter:ident, $as:ident) => {{
        let mut slots = Vec::new();
        macro_rules! one {
            ($slot:literal, $child:expr) => {
                slots.extend($child.$iter().map(|child| ($slot, child.$as())))
            };
        }
        macro_rules! each {
            ($slot:literal, $children:expr) => {
                slots.extend($children.$iter().map(|child| ($slot, child)))
            };
        }
        match $core {
            Core::Quantity(q) => each!("part", q.parts),
            Core::DistributivePair(p) => each!("part", p.parts),
            Core::Interval(i) => {
                slots.push(("from", i.from.$as()));
                slots.push(("to", i.to.$as()));
            }
            Core::HeadedNumber(h) => {
                each!("head", h.heads);
                each!("number", h.numbers);
                each!("coordinator", h.coordinators);
            }
            Core::Address(a) => {
                one!("house_number", a.house_number);
                each!("street", a.streets);
                one!("unit", a.unit);
                each!("locality", a.locality);
                one!("region", a.region);
                one!("postal_code", a.postal_code);
                one!("country", a.country);
            }
            Core::Street(s) => {
                one!("direction", s.direction);
                each!("name", s.name);
                one!("kind", s.kind);
            }
            Core::Citation(c) => {
                one!("volume", c.volume);
                one!("source", c.source);
                one!("book", c.book);
                one!("section_marker", c.section_marker);
                one!("section", c.section);
                one!("locator", c.locator);
            }
            Core::TitledName(t) => {
                slots.push(("title", t.title.$as()));
                slots.push(("name", t.name.$as()));
            }
            Core::Expression(e) => each!("element", e.elements),
            Core::Sequence(s) => each!("item", s.items),
            Core::Identifier(_)
            | Core::TemporalName(_)
            | Core::SequencePosition(_)
            | Core::IndexVector(_)
            | Core::Text(_)
            | Core::Unknown(_) => {}
        }
        slots
    }};
}

impl Core {
    /// The discriminant, `None` for an unknown type.
    pub fn kind(&self) -> Option<CoreKind> {
        Some(match self {
            Core::Quantity(_) => CoreKind::Quantity,
            Core::Identifier(_) => CoreKind::Identifier,
            Core::TemporalName(_) => CoreKind::TemporalName,
            Core::SequencePosition(_) => CoreKind::SequencePosition,
            Core::IndexVector(_) => CoreKind::IndexVector,
            Core::DistributivePair(_) => CoreKind::DistributivePair,
            Core::Interval(_) => CoreKind::Interval,
            Core::Text(_) => CoreKind::Text,
            Core::HeadedNumber(_) => CoreKind::HeadedNumber,
            Core::Address(_) => CoreKind::Address,
            Core::Street(_) => CoreKind::Street,
            Core::Citation(_) => CoreKind::Citation,
            Core::TitledName(_) => CoreKind::TitledName,
            Core::Expression(_) => CoreKind::Expression,
            Core::Sequence(_) => CoreKind::Sequence,
            Core::Unknown(_) => return None,
        })
    }

    /// The wire type name (the unknown node's own name for `Unknown`).
    pub fn type_name(&self) -> &str {
        match self {
            Core::Unknown(node) => &node.type_name,
            other => other.kind().expect("known").type_name(),
        }
    }

    /// Every directly nested node, in schema order.
    pub fn children(&self) -> Vec<&Node> {
        self.child_slots()
            .into_iter()
            .map(|(_, child)| child)
            .collect()
    }

    /// Every directly nested node with the schema name of the field it
    /// fills, in schema order: an Address's region is `("region", node)`.
    pub fn child_slots(&self) -> Vec<(&'static str, &Node)> {
        child_slots!(self, iter, as_ref)
    }

    /// [`Core::child_slots`]' nodes, to change in place.
    pub fn children_mut(&mut self) -> Vec<&mut Node> {
        child_slots!(self, iter_mut, as_mut)
            .into_iter()
            .map(|(_, child)| child)
            .collect()
    }
}

/// An amount on a scale: count, measure, proportion, money, percentage,
/// age, power. A chain ("2h 45m") is `parts` ≥ 2 with no value fields on
/// the outer node.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Quantity {
    /// Absent is unsigned.
    pub sign: Option<Sign>,
    /// "2" in "2 1/2"; `None` in ".75".
    pub integer: Option<Digits>,
    /// "45" in "34.45"; keeps leading zeros.
    pub decimal_tail: Option<Digits>,
    /// Vulgar fraction numerator.
    pub numerator: Option<Digits>,
    /// Vulgar fraction denominator.
    pub denominator: Option<Digits>,
    /// "10²" → power "2".
    pub power: Option<Digits>,
    /// Power of ten of a written magnitude token.
    pub magnitude: Option<PowerOfTen>,
    /// The written magnitude token ("K", "mn", "लाख", "万").
    pub magnitude_written: Option<String>,
    /// Unit, a closed catalogue key naming one unit (`kilometer`,
    /// `curr-usd`).
    pub unit: Option<Unit>,
    /// The amount is in the minor unit of the currency `unit` names (50¢);
    /// absent is the major unit.
    pub denomination: Option<Denomination>,
    /// The denominator units of a rate, in written order: `km/h` is unit
    /// kilometer over `[hour]`, `mcg/kg/min` unit microgram over
    /// `[kilogram, minute]`. Empty when the unit is not a rate. Without a
    /// `unit` it is a count per that unit: `6/day` is integer 6 over
    /// `[day]`.
    pub per_unit: Vec<Unit>,
    /// The unit's written form (`$`, `US$`, `USD` all key `curr-usd`;
    /// `km/h`), or the denominators' when there is no unit (`/day`); a
    /// realization hint outside the signature, `magnitude_written`'s twin.
    pub unit_written: Option<String>,
    /// The written amount on the first `per_unit` (`mg/5 mL` → 5,
    /// `L/100 km` → 100); requires a `per_unit` (N10). In the signature by
    /// presence.
    pub unit_denominator_amount: Option<Digits>,
    /// Approximation operator.
    pub approximation: Option<Approximation>,
    /// The written approximation mark (`≥`, `+`, `~`); a realization hint
    /// outside the signature, `magnitude_written`'s twin.
    pub approximation_written: Option<String>,
    /// Chain links, each a `Quantity` with `integer` and `unit`.
    pub parts: Vec<Node>,
}

impl Quantity {
    /// Whether this is a chain (mixed-radix) quantity.
    pub fn is_chain(&self) -> bool {
        !self.parts.is_empty()
    }

    /// Whether any value field is present (integer, decimal tail, fraction, power).
    pub fn has_value(&self) -> bool {
        self.integer.is_some()
            || self.decimal_tail.is_some()
            || self.numerator.is_some()
            || self.denominator.is_some()
            || self.power.is_some()
    }
}

/// A label that names rather than counts. `segments` and `separators` are
/// parallel: `separators[i]` names what preceded `segments[i]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identifier {
    /// The kind of label; carries the pairs-versus-digits contest.
    pub scheme: IdentifierScheme,
    /// What preceded each segment in the written form.
    pub separators: Vec<IdentifierSeparator>,
    /// Whitespace-free runs, verbatim.
    pub segments: Vec<String>,
    /// Telephone country code.
    pub country_code: Option<Digits>,
    /// Telephone extension.
    pub extension: Option<Digits>,
    /// Postal country (ISO 3166).
    pub postal_country: Option<String>,
    /// Electronic payload kind.
    pub electronic_kind: Option<ElectronicKind>,
    /// "https://", "www.".
    pub protocol: Option<String>,
    /// Email / URL user.
    pub username: Option<String>,
    /// Host labels; dots implied; the last is the top-level domain.
    pub hosts: Vec<String>,
    /// Port.
    pub port: Option<Digits>,
    /// URL path.
    pub path: Option<String>,
    /// URL query.
    pub query: Option<String>,
    /// URL fragment.
    pub fragment: Option<String>,
}

impl Identifier {
    /// An identifier of the given scheme with no segments.
    pub fn new(scheme: IdentifierScheme) -> Self {
        Identifier {
            scheme,
            separators: Vec::new(),
            segments: Vec::new(),
            country_code: None,
            extension: None,
            postal_country: None,
            electronic_kind: None,
            protocol: None,
            username: None,
            hosts: Vec::new(),
            port: None,
            path: None,
            query: None,
            fragment: None,
        }
    }

    /// Builder: append a segment with its separator.
    pub fn segment(mut self, separator: IdentifierSeparator, text: impl Into<String>) -> Self {
        self.separators.push(separator);
        self.segments.push(text.into());
        self
    }
}

/// The proper name of a calendar or clock entity; calendar, clock and
/// fiscal parts flattened.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TemporalName {
    /// Which written field was assigned to which slot.
    pub written_order: Option<WrittenOrder>,
    /// Weekday.
    pub weekday: Option<Weekday>,
    /// Day of month, verbatim ("05").
    pub day: Option<Digits>,
    /// The written ordinal suffix on the day ("st" in "21st"); optional,
    /// outside the signature; N9 ties it to `day` when present.
    pub day_suffix_written: Option<String>,
    /// Month, canonical.
    pub month: Option<Month>,
    /// Year digits, verbatim ("25"); a two-digit year is abbreviated.
    pub year: Option<Digits>,
    /// Era mark, a closed table key.
    pub era: Option<String>,
    /// Japanese era name.
    pub named_era: Option<NamedEra>,
    /// The written era token.
    pub named_era_written: Option<String>,
    /// Decade digits ("1920", "90").
    pub decade: Option<Digits>,
    /// Century.
    pub century: Option<Digits>,
    /// "2023-24": the second year of a season.
    pub season_second_year: Option<Digits>,
    /// How the second year stands to the first ("1476/77": either).
    pub role: Option<YearPairRole>,
    /// Early / mid / late.
    pub part_of_period: Option<PartOfPeriod>,
    /// Clock hour.
    pub hour: Option<Digits>,
    /// Clock minute.
    pub minute: Option<Digits>,
    /// Clock second.
    pub second: Option<Digits>,
    /// AM / PM as written.
    pub meridiem: Option<Meridiem>,
    /// Noon / midnight as written.
    pub named_time: Option<NamedTime>,
    /// Morning / afternoon / evening / night as written.
    pub day_part: Option<DayPart>,
    /// Zone abbreviation, verbatim.
    pub zone: Option<String>,
    /// UTC offset as written ("+2", "-5:30").
    pub utc_offset: Option<String>,
    /// Fiscal quarter or half.
    pub fiscal_period: Option<FiscalPeriod>,
}

impl TemporalName {
    /// Whether any calendar field is present.
    pub fn has_calendar(&self) -> bool {
        self.weekday.is_some()
            || self.day.is_some()
            || self.month.is_some()
            || self.year.is_some()
            || self.decade.is_some()
            || self.century.is_some()
    }

    /// Whether any clock field is present.
    pub fn has_clock(&self) -> bool {
        self.hour.is_some()
            || self.minute.is_some()
            || self.second.is_some()
            || self.meridiem.is_some()
            || self.named_time.is_some()
            || self.day_part.is_some()
            || self.zone.is_some()
            || self.utc_offset.is_some()
    }

    /// Whether the year was written with two digits.
    pub fn year_is_abbreviated(&self) -> bool {
        self.year.as_ref().is_some_and(|year| year.0.len() == 2)
    }
}

/// A position in an ordered series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequencePosition {
    /// The position.
    pub value: Digits,
    /// Plain / regnal / series / numbered name.
    pub construction: PositionConstruction,
    /// How it was written.
    pub written_form: PositionWrittenForm,
    /// The written suffix ("rd", "ª").
    pub suffix_written: Option<String>,
    /// Counter (ja 回目).
    pub counter: Option<String>,
}

/// An ordered vector of independent bounded indexes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexVector {
    /// Scheme.
    pub scheme: IndexScheme,
    /// Written separator.
    pub separator: IndexSeparator,
    /// Components, verbatim (digits, letters or words; kind derived).
    pub components: Vec<String>,
}

/// Two (or three) independent values in a conventional pairing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistributivePair {
    /// The content of the pairing.
    pub role: PairRole,
    /// Components; a shared unit has been distributed into each.
    pub parts: Vec<Node>,
}

/// One stretch between two endpoints of the same kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interval {
    /// Start.
    pub from: Box<Node>,
    /// End, completed if written abbreviated.
    pub to: Box<Node>,
    /// The end was written as a suffix completion of the start.
    pub end_abbreviated: bool,
    /// Written intro word ("between", "from"), a single token.
    pub intro: Option<String>,
    /// Approximation on the interval as a whole.
    pub approximation: Option<Approximation>,
    /// The written approximation mark; outside the signature.
    pub approximation_written: Option<String>,
}

/// A stretch whose content is words. Exactly one variant is present.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Text {
    /// Pass-through words (whitespace-free).
    pub words: Option<String>,
    /// Written abbreviation / symbol.
    pub written: Option<String>,
    /// Its expansion, a closed table key.
    pub expansion: Option<String>,
    /// Expansion class.
    pub expansion_class: Option<ExpansionClass>,
    /// Spelled runs.
    pub spelled: Vec<String>,
    /// An operator or symbol character.
    pub symbol: Option<String>,
    /// Its reading, a closed table key.
    pub reading: Option<String>,
    /// What the classifier decided the mark is in its sentence
    /// ([`crate::envelope::MarkRole`]), which the spoken text reads; never on
    /// the wire, so outside the rendering and the signature.
    pub role: Option<crate::envelope::MarkRole>,
}

/// Which variant of `Text` a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextVariant {
    /// `words`.
    Words,
    /// `written` + `expansion`.
    Expansion,
    /// `spelled`.
    Spelled,
    /// `symbol` (+ `reading`).
    Symbol,
}

impl Text {
    /// A words node.
    pub fn words(words: impl Into<String>) -> Self {
        Text {
            words: Some(words.into()),
            ..Default::default()
        }
    }

    /// A symbol node without a reading.
    pub fn symbol(symbol: impl Into<String>) -> Self {
        Text {
            symbol: Some(symbol.into()),
            ..Default::default()
        }
    }

    /// The variants whose fields are present, in schema order.
    pub fn variants_present(&self) -> Vec<TextVariant> {
        let mut variants = Vec::new();
        if self.words.is_some() {
            variants.push(TextVariant::Words);
        }
        if self.written.is_some() || self.expansion.is_some() || self.expansion_class.is_some() {
            variants.push(TextVariant::Expansion);
        }
        if !self.spelled.is_empty() {
            variants.push(TextVariant::Spelled);
        }
        if self.symbol.is_some() || self.reading.is_some() {
            variants.push(TextVariant::Symbol);
        }
        variants
    }

    /// The variant, when exactly one is present.
    pub fn variant(&self) -> Option<TextVariant> {
        match self.variants_present().as_slice() {
            [variant] => Some(*variant),
            _ => None,
        }
    }
}

/// A head word governing one or more numbers ("Flight 482", "Louis XIV",
/// "Flights 208 and 471").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadedNumber {
    /// Head words (`Text`).
    pub heads: Vec<Node>,
    /// The governed numbers.
    pub numbers: Vec<Node>,
    /// Coordinators between numbers (`Text`).
    pub coordinators: Vec<Node>,
    /// Whether the head precedes or follows.
    pub head_position: HeadPosition,
}

/// A postal address.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Address {
    /// House number (`Identifier`).
    pub house_number: Option<Box<Node>>,
    /// Streets (`Street`).
    pub streets: Vec<Node>,
    /// Unit (`HeadedNumber`).
    pub unit: Option<Box<Node>>,
    /// Locality members, one per whitespace-free word of the city name in
    /// written order.
    pub locality: Vec<Node>,
    /// Region (`Text`).
    pub region: Option<Box<Node>>,
    /// Postal code (`Identifier`).
    pub postal_code: Option<Box<Node>>,
    /// Country (`Text`).
    pub country: Option<Box<Node>>,
}

/// A street.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Street {
    /// Direction (`Text`).
    pub direction: Option<Box<Node>>,
    /// Name, one member per whitespace-free word (`Text`), or an ordinal
    /// (`SequencePosition`): `Gun Barrel Lane` is `Gun`, `Barrel`.
    pub name: Vec<Node>,
    /// Kind (`Text`, usually an expansion).
    pub kind: Option<Box<Node>>,
}

/// A citation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Citation {
    /// Volume (`Quantity`).
    pub volume: Option<Box<Node>>,
    /// Source (`Text`).
    pub source: Option<Box<Node>>,
    /// Book (`Text`).
    pub book: Option<Box<Node>>,
    /// Section marker (`Text`).
    pub section_marker: Option<Box<Node>>,
    /// Section.
    pub section: Option<Box<Node>>,
    /// Locator.
    pub locator: Option<Box<Node>>,
}

/// A title and a name ("Dr. Whitcomb").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitledName {
    /// Title (`Text`).
    pub title: Box<Node>,
    /// Name (`Text`).
    pub name: Box<Node>,
}

/// Operands and operators left to right.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Expression {
    /// Elements.
    pub elements: Vec<Node>,
}

/// The residue of segmentation: a genuinely heterogeneous run over one span.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sequence {
    /// Items in written order.
    pub items: Vec<Node>,
}

/// Glued morphology. `proclitics` and `proclitic_functions` are parallel,
/// as are `enclitics` and `enclitic_functions`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Attachments {
    /// Written clitics glued before the span, in order (Hebrew `ב` in `ב-5`).
    pub proclitics: Vec<String>,
    /// Their functions.
    pub proclitic_functions: Vec<CliticFunction>,
    /// Written clitics glued after the span, in order (Tigrinya `ን` in
    /// `1991ን`).
    pub enclitics: Vec<String>,
    /// Their functions.
    pub enclitic_functions: Vec<CliticFunction>,
    /// Written suffix.
    pub suffix: Option<String>,
    /// Its function.
    pub suffix_function: Option<SuffixFunction>,
}

impl Attachments {
    /// Whether nothing is attached.
    pub fn is_empty(&self) -> bool {
        self.proclitics.is_empty()
            && self.proclitic_functions.is_empty()
            && self.enclitics.is_empty()
            && self.enclitic_functions.is_empty()
            && self.suffix.is_none()
            && self.suffix_function.is_none()
    }
}

/// The realization zone: one hint per declared attribute.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub struct Realization {
    pub grouping: Hint<DigitGrouping>,
    pub zero_word: Hint<ZeroWord>,
    pub gender: Hint<Gender>,
    pub number: Hint<GrammaticalNumber>,
    pub case: Hint<GrammaticalCase>,
    pub definiteness: Hint<Definiteness>,
    pub agreement_provenance: Hint<AgreementProvenance>,
    pub numeral_system: Hint<NumeralSystem>,
    /// BCP-47 tag(s); the one table-valued attribute.
    pub language: Hint<String>,
    pub register: Hint<Register>,
    pub article: Hint<ArticleUse>,
    pub unit_wording: Hint<UnitWording>,
    pub year_reading: Hint<YearReading>,
    pub date_order: Hint<DateOrder>,
    pub day_form: Hint<DayForm>,
    pub clock_style: Hint<ClockStyle>,
    pub connector: Hint<Connector>,
    pub separator_reading: Hint<SeparatorReading>,
    pub minor_unit_style: Hint<MinorUnitStyle>,
    pub magnitude_wording: Hint<MagnitudeWording>,
    pub position_form: Hint<PositionForm>,
    pub letter_pronunciation: Hint<LetterPronunciation>,
    pub unit_once: Hint<UnitOnce>,
    pub prefix_letter: Hint<PrefixLetter>,
    pub letter_separator: Hint<LetterSeparator>,
    pub case_style: Hint<CaseStyle>,
    pub decimal_mark: Hint<DecimalMark>,
}

impl Realization {
    /// Whether every hint is unset.
    pub fn is_empty(&self) -> bool {
        *self == Realization::default()
    }
}

#[cfg(test)]
mod tests;
