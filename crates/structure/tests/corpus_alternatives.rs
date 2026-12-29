//! Edge cases of the distance, the signature and the structural rules,
//! then a walk of the toy corpus (`tests/fixtures/toy/toy_sentences.tsv`):
//! every one-best node passes the structural
//! rules, every listed alternative sits at its recorded distance from the
//! one-best on its span and carries a different signature, and every
//! forbidden reading is unbuildable — rejected by the marshaller or by the
//! constraint checker with the named code.

mod common;

use night_heron_structure::constraints::Rule;
use std::path::PathBuf;

use common::split_quoted;
use night_heron_quark as quark;
use night_heron_structure::constraints::check_in;
use night_heron_structure::constraints::locale::Locale;
use night_heron_structure::{
    AssertionDelta, CoreDifference, DistanceInKind, MarshalError, Node, Strictness,
    assertion_delta, distance_in_kind, from_quark, signature,
};

/// The eras whose years count backward, as the English grammar's tables
/// name them (`linearizer_table` `backward_eras`).
const BACKWARD_ERAS: [&str; 2] = ["bc", "bce"];

fn wire(text: &str) -> quark::Node {
    text.parse()
        .unwrap_or_else(|error| panic!("{text}: {error}"))
}

fn node(text: &str) -> Node {
    from_quark(&wire(text), Strictness::Strict).unwrap_or_else(|error| panic!("{text}: {error}"))
}

fn codes(node: &Node) -> Vec<Rule> {
    match check_in(node, Locale::get("en").unwrap(), &BACKWARD_ERAS) {
        Ok(()) => Vec::new(),
        Err(violations) => violations
            .into_iter()
            .map(|violation| violation.code)
            .collect(),
    }
}

fn codes_of(text: &str) -> Vec<Rule> {
    codes(&node(text))
}

fn assert_code(text: &str, code: Rule) {
    let found = codes_of(text);
    assert!(
        found.contains(&code),
        "{text}: expected {code}, found {found:?}"
    );
}

fn assert_valid(text: &str) {
    let found = codes_of(text);
    assert!(found.is_empty(), "{text}: unexpected {found:?}");
}

fn same(left: &Node, right: &Node) -> DistanceInKind {
    let forward = distance_in_kind(left, right);
    assert_eq!(forward, distance_in_kind(right, left), "symmetry");
    forward
}

// --------------------------------------------------------------- distance

/// A distance in {Identical, Wording} implies equal signatures. `magnitude`
/// is by value, so a magnitude present on one side only (or differing) is
/// a `Value` difference even when the numeric values agree: two candidates
/// with different signatures are never at distance `Identical`.
#[test]
fn magnitude_canonicalization_keeps_distinct_signatures_apart() {
    let written_out = node("<Quantity> @integer 4200000 </>");
    let with_magnitude =
        node("<Quantity> @integer 4 @decimal_tail 2 @magnitude 6 @magnitude_written M </>");
    assert_ne!(signature(&written_out), signature(&with_magnitude));
    let distance = same(&written_out, &with_magnitude);
    assert!(
        !matches!(
            distance,
            DistanceInKind::Identical | DistanceInKind::Wording
        ),
        "distinct signatures but distance {distance:?}"
    );
}

/// `Value` outranks `Unit` when both differ; `Unit` alone when only the
/// unit differs.
#[test]
fn value_outranks_unit() {
    use CoreDifference::*;
    use DistanceInKind::*;
    let meter = node("<Quantity> @integer 400 @unit meter @unit_written meter </>");
    assert_eq!(
        same(
            &meter,
            &node("<Quantity> @integer 400 @unit kilometer @unit_written km </>")
        ),
        SameTypeDifferentCore(Unit)
    );
    assert_eq!(
        same(
            &meter,
            &node("<Quantity> @integer 500 @unit meter @unit_written meter </>")
        ),
        SameTypeDifferentCore(Value)
    );
    assert_eq!(
        same(
            &meter,
            &node("<Quantity> @integer 500 @unit kilometer @unit_written km </>")
        ),
        SameTypeDifferentCore(Value)
    );
}

/// Aligned sequences take the maximum over their items.
#[test]
fn aligned_sequences_take_the_maximum_over_items() {
    let quantity =
        node("<Sequence> @item <Text> @words Flight </> @item <Quantity> @integer 482 </> </>");
    let identifier = node(
        "<Sequence> @item <Text> @words Flight </> @item <Identifier> @scheme unknown @separator none @segment 482 </> </>",
    );
    assert_eq!(same(&quantity, &identifier), DistanceInKind::DifferentType);
    assert_ne!(signature(&quantity), signature(&identifier));
}

/// Two constructions of different kinds are
/// `SameTypeDifferentCore(Construction)`; a `HeadedNumber` whose head
/// position differs likewise.
#[test]
fn construction_kind_and_head_position_are_construction_differences() {
    use CoreDifference::Construction;
    use DistanceInKind::SameTypeDifferentCore;
    let titled = node("<TitledName> @title <Text> @words Dr </> @name <Text> @words W </> </>");
    let headed_before = node(
        "<HeadedNumber> @head_position before @head <Text> @words Room </> @number <Identifier> @scheme room @separator none @segment 12 </> </>",
    );
    let headed_after = node(
        "<HeadedNumber> @head_position after @head <Text> @words Room </> @number <Identifier> @scheme room @separator none @segment 12 </> </>",
    );
    assert_eq!(
        same(&titled, &headed_before),
        SameTypeDifferentCore(Construction)
    );
    assert_eq!(
        same(&headed_before, &headed_after),
        SameTypeDifferentCore(Construction)
    );
    assert_ne!(signature(&headed_before), signature(&headed_after));
}

/// Written forms (signature `none`) are ignored by the distance on every
/// type that has one.
#[test]
fn written_forms_are_ignored_everywhere() {
    use DistanceInKind::Identical;
    assert_eq!(
        same(
            &node(
                "<SequencePosition> @value 3 @construction plain @written_form arabic_suffixed @suffix_written rd </>"
            ),
            &node(
                "<SequencePosition> @value 3 @construction plain @written_form arabic_suffixed @suffix_written th </>"
            )
        ),
        Identical
    );
    assert_eq!(
        same(
            &node("<TemporalName> @named_era reiwa @named_era_written 令和 @year 7 </>"),
            &node("<TemporalName> @named_era reiwa @named_era_written R. @year 7 </>")
        ),
        Identical
    );
    assert_eq!(
        same(
            &node("<Text> @written Dr. @expansion Doctor @expansion_class abbreviation </>"),
            &node("<Text> @written Dr @expansion Doctor @expansion_class abbreviation </>")
        ),
        Identical
    );
}

/// `end_abbreviated` differing on an Interval is `Value`.
#[test]
fn end_abbreviated_is_value() {
    let completed = node(
        "<Interval> @from <Quantity> @integer 112 </> @to <Quantity> @integer 115 </> @end_abbreviated true </>",
    );
    let written =
        node("<Interval> @from <Quantity> @integer 112 </> @to <Quantity> @integer 115 </> </>");
    assert_eq!(
        same(&completed, &written),
        DistanceInKind::SameTypeDifferentCore(CoreDifference::Value)
    );
    assert_ne!(signature(&completed), signature(&written));
}

// -------------------------------------------------------------- signature

/// Single fields are order-insensitive; repeated fields keep their order
/// in the signature (kinds in order).
#[test]
fn emission_order_independent_repeated_order_sensitive() {
    assert_eq!(
        signature(&node(
            "<Quantity> @unit curr-usd @unit_written USD @integer 4 @decimal_tail 20 </>"
        )),
        signature(&node(
            "<Quantity> @decimal_tail 20 @integer 4 @unit curr-usd @unit_written USD </>"
        ))
    );
    let letters_first = node(
        "<Identifier> @scheme product @separator none @segment AB @separator none @segment 12 </>",
    );
    let digits_first = node(
        "<Identifier> @scheme product @separator none @segment 12 @separator none @segment AB </>",
    );
    assert_ne!(signature(&letters_first), signature(&digits_first));
}

/// Attachment functions by value, written proclitics by presence.
#[test]
fn attachment_functions_by_value_written_forms_by_presence() {
    let in_beth = node("<Quantity> @integer 5 @proclitic ב @proclitic_function in </>");
    let in_lamed = node("<Quantity> @integer 5 @proclitic ל @proclitic_function in </>");
    let to_lamed = node("<Quantity> @integer 5 @proclitic ל @proclitic_function to </>");
    assert_eq!(signature(&in_beth), signature(&in_lamed));
    assert_ne!(signature(&in_lamed), signature(&to_lamed));
    assert_eq!(
        same(&in_beth, &node("<Quantity> @integer 5 </>")),
        DistanceInKind::SameTypeDifferentCore(CoreDifference::Attachment)
    );
}

/// `unit_class` is derived from `unit` (already by value) and needs the
/// catalogue, so it never enters the signature; a grammar that emits it is
/// rejected.
#[test]
fn unit_class_is_excluded_and_never_emitted() {
    let money = node("<Quantity> @unit curr-usd @unit_written USD @integer 4 </>");
    assert!(
        !signature(&money).0.contains("unit_class"),
        "{}",
        signature(&money)
    );
    assert!(matches!(
        from_quark(
            &wire("<Quantity> @integer 4 @unit_class currency </>"),
            Strictness::Lenient
        ),
        Err(MarshalError::DerivedFieldEmitted { .. })
    ));
}

// ------------------------------------------------------- structural rules

/// I1: with a `country_code`, `separator[0]` names what separates the code
/// from the first segment and may be anything; without one it is `none`,
/// `paren` or `hash`.
#[test]
fn i1_country_code_licenses_any_first_separator() {
    assert_valid(
        "<Identifier> @scheme telephone @country_code 1 @separator hyphen @segment 412 @separator hyphen @segment 553 @separator hyphen @segment 7833 </>",
    );
    assert_valid(
        "<Identifier> @scheme telephone @country_code 44 @separator space @segment 20 @separator space @segment 7946 @separator space @segment 0958 </>",
    );
    assert_code(
        "<Identifier> @scheme telephone @separator hyphen @segment 412 @separator hyphen @segment 553 </>",
        Rule::I1,
    );
}

/// I1: every segment is non-empty; an empty segment beside a full one is
/// rejected even though the rendering cannot show it.
#[test]
fn i1_rejects_an_empty_segment_among_non_empty_ones() {
    let wire = quark::Node::new("Identifier")
        .field("scheme", "unknown")
        .field("separator", "none")
        .field("segment", "4")
        .field("separator", "hyphen")
        .field("segment", "");
    let node = from_quark(&wire, Strictness::Strict).expect("marshals");
    let found = codes(&node);
    assert!(
        found.contains(&Rule::I1),
        "empty segment accepted: {found:?}"
    );
}

/// T2: the calendar modifiers (`part_of_period`, `season_second_year`)
/// need a calendar field to modify, exactly as `era` needs a `year` (T5).
#[test]
fn t2_calendar_modifiers_need_a_calendar_field() {
    assert_code("<TemporalName> @part_of_period early </>", Rule::T2);
    assert_code("<TemporalName> @season_second_year 24 </>", Rule::T2);
    assert_valid("<TemporalName> @part_of_period early @month 5 </>");
}

/// T3: February 29 needs a leap year; the century rule applies.
#[test]
fn t3_february_twenty_ninth_needs_a_leap_year() {
    assert_valid("<TemporalName> @written_order mdy @month 2 @day 29 @year 2024 </>");
    assert_valid("<TemporalName> @written_order mdy @month 2 @day 29 @year 2000 </>");
    assert_code(
        "<TemporalName> @written_order mdy @month 2 @day 29 @year 2025 </>",
        Rule::T3,
    );
    assert_code(
        "<TemporalName> @written_order mdy @month 2 @day 29 @year 1900 </>",
        Rule::T3,
    );
    // Without a year, February 29 is admitted (the year is unknown).
    assert_valid("<TemporalName> @written_order md @month 2 @day 29 </>");
}

/// T3: thirty-day months.
#[test]
fn t3_day_thirty_one_in_a_thirty_day_month() {
    assert_code(
        "<TemporalName> @written_order md @month 4 @day 31 </>",
        Rule::T3,
    );
    assert_valid("<TemporalName> @written_order md @month 4 @day 30 </>");
    assert_code(
        "<TemporalName> @written_order md @month 4 @day 32 </>",
        Rule::T3,
    );
}

/// T4: a meridiem clock runs 1..12; zero is only a 24-hour hour.
#[test]
fn t4_hour_zero_with_a_meridiem() {
    assert_code("<TemporalName> @hour 0 @meridiem am </>", Rule::T4);
    assert_valid("<TemporalName> @hour 0 @minute 30 </>");
    assert_valid("<TemporalName> @hour 12 @meridiem pm </>");
}

/// T6, T7: two-digit decades; the season's century rollover.
#[test]
fn t6_t7_decade_and_season_rollover() {
    assert_valid("<TemporalName> @decade 90 </>");
    assert_code("<TemporalName> @decade 9 </>", Rule::T6);
    assert_valid("<TemporalName> @year 1999 @season_second_year 00 </>");
    assert_valid("<TemporalName> @year 2023 @season_second_year 2024 </>");
    assert_code(
        "<TemporalName> @year 2023 @season_second_year 2023 </>",
        Rule::T7,
    );
}

/// S4: the teens take `th`; 21 and 111 differ.
#[test]
fn s4_suffix_agreement_on_teens_and_hundreds() {
    assert_valid(
        "<SequencePosition> @value 112 @construction plain @written_form arabic_suffixed @suffix_written th </>",
    );
    assert_valid(
        "<SequencePosition> @value 21 @construction plain @written_form arabic_suffixed @suffix_written st </>",
    );
    assert_code(
        "<SequencePosition> @value 111 @construction plain @written_form arabic_suffixed @suffix_written st </>",
        Rule::S4,
    );
    assert_code(
        "<SequencePosition> @value 12 @construction plain @written_form arabic_suffixed @suffix_written nd </>",
        Rule::S4,
    );
}

/// P3 compares numerically, never lexically ("9" < "10").
#[test]
fn p3_compares_numerically() {
    assert_valid(
        "<DistributivePair> @role out_of @part <Quantity> @integer 9 </> @part <Quantity> @integer 10 </> </>",
    );
    assert_code(
        "<DistributivePair> @role out_of @part <Quantity> @integer 010 </> @part <Quantity> @integer 9 </> </>",
        Rule::P3,
    );
    assert_valid(
        "<DistributivePair> @role attempt_line @part <Quantity> @integer 7 </> @part <Quantity> @integer 7 </> </>",
    );
}

/// R2 orders endpoints by numeric value after magnitude and fraction;
/// equal endpoints are not an interval.
#[test]
fn r2_after_magnitude_and_fraction() {
    assert_valid(
        "<Interval> @from <Quantity> @integer 900 @magnitude 3 @magnitude_written K </> @to <Quantity> @integer 1 @magnitude 6 @magnitude_written M </> @unit curr-usd @unit_written USD </>",
    );
    assert_code(
        "<Interval> @from <Quantity> @integer 1 @magnitude 6 @magnitude_written M </> @to <Quantity> @integer 900 @magnitude 3 @magnitude_written K </> </>",
        Rule::R2,
    );
    assert_code(
        "<Interval> @from <Quantity> @integer 1 @decimal_tail 5 </> @to <Quantity> @integer 1 @numerator 1 @denominator 2 </> </>",
        Rule::R2,
    );
    assert_valid(
        "<Interval> @from <Quantity> @integer 1 @numerator 1 @denominator 2 </> @to <Quantity> @integer 2 </> @unit hour @unit_written hour </>",
    );
}

/// Q1: a chain part is never itself a chain, and two families never mix.
#[test]
fn q1_nested_chain_and_foreign_unit_family() {
    assert_code(
        "<Quantity> @part <Quantity> @part <Quantity> @integer 1 @unit hour @unit_written hour </> @part <Quantity> @integer 2 @unit minute @unit_written minute </> </> @part <Quantity> @integer 3 @unit second @unit_written second </> </>",
        Rule::Q1,
    );
    assert_code(
        "<Quantity> @part <Quantity> @integer 5 @unit hour @unit_written hour </> @part <Quantity> @integer 4 @unit inch @unit_written inch </> </>",
        Rule::Q1,
    );
    assert_valid(
        "<Quantity> @part <Quantity> @integer 5 @unit foot @unit_written foot </> @part <Quantity> @integer 4 @unit inch @unit_written inch </> </>",
    );
}

/// Q3: a period denominator is fine, a currency one is not.
#[test]
fn q3_period_denominator_is_allowed_currency_is_not() {
    assert_valid(
        "<Quantity> @integer 5 @unit curr-usd @per_unit month @unit_written USD/month </>",
    );
    assert_valid(
        "<Quantity> @integer 42 @decimal_tail 0 @unit curr-usd @denomination minor @per_unit kilowatt-hour @unit_written ¢/kWh </>",
    );
    assert_code(
        "<Quantity> @integer 5 @unit curr-eur @per_unit curr-usd @unit_written EUR/USD </>",
        Rule::Q3,
    );
}

/// The power of ten is a closed set; 13, 14 and 1 are not in it.
#[test]
fn magnitude_power_is_closed() {
    for power in ["13", "14", "1"] {
        let text = format!("<Quantity> @integer 4 @magnitude {power} @magnitude_written X </>");
        assert!(
            matches!(
                from_quark(&wire(&text), Strictness::Strict),
                Err(MarshalError::ClosedValueNotInVocabulary { .. })
            ),
            "{text}"
        );
    }
    assert_valid("<Quantity> @integer 4 @magnitude 15 @magnitude_written quadrillion </>");
    assert_valid("<Quantity> @integer 4 @magnitude 18 @magnitude_written trillón </>");
}

/// The checker reports every violation, not the first.
#[test]
fn the_checker_reports_every_violation() {
    let found = codes_of("<Quantity> @integer 2 @decimal_tail 5 @numerator 1 @denominator 0 </>");
    assert!(found.contains(&Rule::N2), "{found:?}");
    assert!(found.contains(&Rule::N3), "{found:?}");
}

/// V3: a network address has four *digit* components.
#[test]
fn v3_network_address_rejects_a_letter_component() {
    assert_code(
        "<IndexVector> @scheme network_address @separator dot @component a @component 1 @component 1 @component 1 </>",
        Rule::V3,
    );
}

/// B37: a `symbol` without a `reading` is a punctuation mark carried into
/// a `Sequence` for its pause; a `reading` without its `symbol` is an
/// error.
#[test]
fn b37_a_mark_is_a_symbol_without_a_reading() {
    assert_valid("<Text> @symbol , </>");
    assert_valid("<Text> @symbol + @reading plus </>");
    assert_code("<Text> @reading plus </>", Rule::B37);
    assert_ne!(
        signature(&node("<Text> @symbol + </>")),
        signature(&node("<Text> @symbol + @reading plus </>"))
    );
}

// -------------------------------------------------------- assertion delta

/// Across types only the asserted fields count.
#[test]
fn assertion_delta_across_types() {
    let count = node("<Quantity> @integer 482 </>");
    let label = node("<Identifier> @scheme unknown @separator none @segment 482 </>");
    assert_eq!(assertion_delta(&count, &label), AssertionDelta::None);
    let money = node("<Quantity> @unit curr-usd @unit_written USD @integer 482 </>");
    assert_eq!(assertion_delta(&money, &label), AssertionDelta::Adds);
    assert_eq!(assertion_delta(&label, &money), AssertionDelta::Omits);
}

// ----------------------------------------------------------------- corpus

/// The synthetic toy corpus checked into the workspace fixtures.
fn corpus_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/toy/toy_sentences.tsv")
}

fn parse_distance(text: &str) -> DistanceInKind {
    use CoreDifference::*;
    use DistanceInKind::*;
    match text.trim() {
        "Identical" => Identical,
        "Wording" => Wording,
        "DifferentType" => DifferentType,
        "DifferentSegmentation" => DifferentSegmentation,
        "SameTypeDifferentCore(Value)" => SameTypeDifferentCore(Value),
        "SameTypeDifferentCore(Unit)" => SameTypeDifferentCore(Unit),
        "SameTypeDifferentCore(FieldAssignment)" => SameTypeDifferentCore(FieldAssignment),
        "SameTypeDifferentCore(SchemeOrRole)" => SameTypeDifferentCore(SchemeOrRole),
        "SameTypeDifferentCore(Construction)" => SameTypeDifferentCore(Construction),
        "SameTypeDifferentCore(Expansion)" => SameTypeDifferentCore(Expansion),
        "SameTypeDifferentCore(Attachment)" => SameTypeDifferentCore(Attachment),
        other => panic!("unknown distance {other:?}"),
    }
}

/// One corpus row, by header column name.
struct Row<'a> {
    id: &'a str,
    one_best: &'a str,
    alternatives: &'a str,
    distances: &'a str,
    forbidden: &'a str,
    spans: &'a str,
}

fn rows(text: &str) -> Vec<Row<'_>> {
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("header").split('\t').collect();
    let column = |name: &str| {
        header
            .iter()
            .position(|column| *column == name)
            .unwrap_or_else(|| panic!("corpus has no column {name}"))
    };
    let (id, one_best, alternatives, distances, forbidden, spans) = (
        column("id"),
        column("expected_one_best_structure"),
        column("other_candidates"),
        column("distance_of_alternatives"),
        column("forbidden"),
        column("expected_spans"),
    );
    lines
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            let cell = |index: usize| cells.get(index).copied().unwrap_or("");
            Row {
                id: cell(id),
                one_best: cell(one_best),
                alternatives: cell(alternatives),
                distances: cell(distances),
                forbidden: cell(forbidden),
                spans: cell(spans),
            }
        })
        .collect()
}

/// Whether a forbidden reading is unbuildable for its recorded reason: it
/// breaks the invariant `code` names, or its closed value (a month 20) is
/// outside the vocabulary so it never marshals. Any other marshalling
/// error is a malformed fixture, not a refusal.
fn refused(rendering: &str, code: Rule) -> Result<(), String> {
    match from_quark(&wire(rendering), Strictness::Strict) {
        Err(MarshalError::ClosedValueNotInVocabulary { .. }) => Ok(()),
        Err(error) => Err(format!("{rendering} is malformed: {error}")),
        Ok(node) => {
            let found = codes(&node);
            if found.contains(&code) {
                Ok(())
            } else {
                Err(format!("{rendering} built without {code}: {found:?}"))
            }
        }
    }
}

#[test]
fn a_forbidden_reading_is_refused_for_its_reason() {
    // Outside the month vocabulary, and breaking P3.
    assert_eq!(
        refused(
            "<TemporalName> @written_order dm @day 4 @month 20 </>",
            Rule::T3
        ),
        Ok(())
    );
    assert_eq!(
        refused(
            "<DistributivePair> @role out_of @part <Quantity> @integer 12 </> @part <Quantity> @integer 4 </> </>",
            Rule::P3
        ),
        Ok(())
    );
    // A misspelled field, a missing required field and a reading that
    // breaks another invariant are not refusals.
    assert!(
        refused(
            "<TemporalName> @written_order dm @dya 4 @month 20 </>",
            Rule::T3
        )
        .is_err()
    );
    assert!(
        refused(
            "<DistributivePair> @part <Quantity> @integer 12 </> </>",
            Rule::P3
        )
        .is_err()
    );
    assert!(refused(
    "<DistributivePair> @role out_of @part <Quantity> @integer 4 </> @part <Quantity> @integer 12 </> </>",
    Rule::P3
  )
  .is_err());
}

#[test]
fn corpus_alternatives_and_forbidden_readings() {
    let path = corpus_path();
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let mut checked_alternatives = 0;
    let mut checked_forbidden = 0;
    for row in rows(&text) {
        let id = row.id;
        let stream: quark::Stream = row
            .one_best
            .parse()
            .unwrap_or_else(|error| panic!("{id}: one-best does not parse: {error}"));
        let chosen: Vec<Node> = stream
            .tokens
            .iter()
            .filter_map(|token| match token {
                quark::Token::Node(node) => Some(node),
                _ => None,
            })
            .map(|node| {
                from_quark(node, Strictness::Strict).unwrap_or_else(|error| panic!("{id}: {error}"))
            })
            .collect();
        let span_texts: Vec<String> = row
            .spans
            .split(';')
            .filter(|span| !span.is_empty())
            .map(|span| span.split_once(' ').expect("start-end text").1.to_string())
            .collect();
        assert_eq!(chosen.len(), span_texts.len(), "{id}: one node per span");
        for (index, node) in chosen.iter().enumerate() {
            assert_eq!(
                codes(node),
                Vec::<Rule>::new(),
                "{id}: one-best span {index}"
            );
        }

        // Alternatives are listed in span order; a span text that repeats is
        // matched from the last position on.
        let mut cursor = 0;
        let span_index = |text: &str, cursor: &mut usize| -> usize {
            let found = span_texts[*cursor..]
                .iter()
                .position(|span| span == text)
                .map(|position| position + *cursor)
                .or_else(|| span_texts.iter().position(|span| span == text))
                .unwrap_or_else(|| panic!("{id}: no span {text:?}"));
            *cursor = found;
            found
        };
        if !row.alternatives.is_empty() {
            let listed: Vec<DistanceInKind> =
                row.distances.split(';').map(parse_distance).collect();
            assert_eq!(
                row.alternatives.split(';').count(),
                listed.len(),
                "{id}: one distance per alternative"
            );
            for (entry, expected) in row.alternatives.split(';').zip(listed) {
                let (span_text, rendering) = split_quoted(entry);
                let index = span_index(&span_text, &mut cursor);
                let alternative = node(&rendering);
                assert_eq!(
                    codes(&alternative),
                    Vec::<Rule>::new(),
                    "{id}: alternative {rendering}"
                );
                assert_eq!(
                    same(&chosen[index], &alternative),
                    expected,
                    "{id}: {rendering}"
                );
                assert_ne!(
                    signature(&chosen[index]),
                    signature(&alternative),
                    "{id}: an alternative never shares the chosen signature"
                );
                checked_alternatives += 1;
            }
        }
        // A forbidden entry is `"span" <node> (CODE reason)`.
        if !row.forbidden.is_empty() {
            for entry in row.forbidden.split(';') {
                let (_, rest) = split_quoted(entry);
                let open = rest.rfind(" (").expect("(reason)");
                let rendering = &rest[..open];
                let code = rest[open + 2..]
                    .trim_end_matches(')')
                    .split_whitespace()
                    .next()
                    .expect("code")
                    .parse()
                    .unwrap_or_else(|error| panic!("{id}: {error}"));
                refused(rendering, code)
                    .unwrap_or_else(|reason| panic!("{id}: forbidden {reason}"));
                checked_forbidden += 1;
            }
        }
    }
    eprintln!(
        "corpus: {checked_alternatives} alternatives, {checked_forbidden} forbidden readings checked"
    );
    assert!(
        checked_alternatives >= 25,
        "{checked_alternatives} alternatives"
    );
    assert!(checked_forbidden >= 8, "{checked_forbidden} forbidden");
}
