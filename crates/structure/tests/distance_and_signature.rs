//! The distance table (one pair per distance kind, symmetric, and at
//! `Identical` or `Wording` exactly when the signatures agree), the
//! `assertion_delta` examples, the signature's properties (emission order
//! and hints ignored, derived facts seen), and spot checks of the
//! constraint checker and of the marshalling boundary.

use night_heron_quark as quark;
use night_heron_structure::constraints::Rule;
use night_heron_structure::constraints::check_in;
use night_heron_structure::constraints::locale::Locale;
use night_heron_structure::{
    AssertionDelta, CoreDifference::*, DistanceInKind, DistanceInKind::*, MarshalError, Node,
    Strictness, assertion_delta, distance_in_kind, from_quark, signature,
};

/// The eras whose years count backward, as the English grammar's tables
/// name them (`linearizer_table` `backward_eras`).
const BACKWARD_ERAS: [&str; 2] = ["bc", "bce"];

fn wire(text: &str) -> quark::Node {
    text.parse()
        .unwrap_or_else(|error| panic!("{text}: {error}"))
}

fn node(text: &str) -> Node {
    from_quark(&wire(text), Strictness::Strict).unwrap_or_else(|error| panic!("{text}: {error:?}"))
}

fn marshal(text: &str) -> Result<Node, MarshalError> {
    from_quark(&wire(text), Strictness::Strict)
}

/// Invariant codes the constraint checker reports for a rendering, sorted.
fn codes(text: &str) -> Vec<Rule> {
    match check_in(&node(text), Locale::get("en").unwrap(), &BACKWARD_ERAS) {
        Ok(()) => Vec::new(),
        Err(violations) => {
            let mut codes: Vec<_> = violations.iter().map(|violation| violation.code).collect();
            codes.sort();
            codes.dedup();
            codes
        }
    }
}

// --------------------------------------------------------------- distance

const TABLE: &[(&str, &str, DistanceInKind)] = &[
    (
        "<Quantity> @integer 482 </>",
        "<Quantity> @integer 482 </>",
        Identical,
    ),
    (
        "<Quantity> @unit curr-usd @unit_written USD @integer 1200 </>",
        "<Quantity> @unit curr-usd @unit_written USD @integer 1200 ~grouping hundreds </>",
        Wording,
    ),
    (
        "<Quantity> @integer 482 </>",
        "<Identifier> @scheme unknown @separator none @segment 482 </>",
        DifferentType,
    ),
    (
        "<TemporalName> @written_order md @month 12 @day 4 </>",
        "<TemporalName> @written_order dm @day 12 @month 4 </>",
        SameTypeDifferentCore(FieldAssignment),
    ),
    (
        "<Quantity> @unit curr-usd @unit_written USD @integer 4 @decimal_tail 20 </>",
        "<Quantity> @unit curr-eur @unit_written EUR @integer 4 @decimal_tail 20 </>",
        SameTypeDifferentCore(Unit),
    ),
    (
        "<Quantity> @integer 400 @unit meter @unit_written meter </>",
        "<Quantity> @integer 400 @magnitude 6 @magnitude_written M </>",
        SameTypeDifferentCore(Value),
    ),
    (
        "<Identifier> @scheme telephone @separator none @segment 555 @separator hyphen @segment 0147 </>",
        "<Identifier> @scheme unknown @separator none @segment 555 @separator hyphen @segment 0147 </>",
        SameTypeDifferentCore(SchemeOrRole),
    ),
    (
        "<DistributivePair> @role out_of @part <Quantity> @integer 4 </> @part <Quantity> @integer 20 </> </>",
        "<DistributivePair> @role ratio @part <Quantity> @integer 4 </> @part <Quantity> @integer 20 </> </>",
        SameTypeDifferentCore(SchemeOrRole),
    ),
    (
        "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment 482 </> </>",
        "<Sequence> @item <Text> @words Flight </> @item <Quantity> @integer 482 </> </>",
        DifferentSegmentation,
    ),
    (
        "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment 482 </> </>",
        "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Quantity> @integer 482 </> </>",
        DifferentType,
    ),
    (
        "<Text> @written Dr. @expansion Doctor @expansion_class abbreviation </>",
        "<Text> @written Dr. @expansion Drive @expansion_class abbreviation </>",
        SameTypeDifferentCore(Expansion),
    ),
    (
        "<Quantity> @integer 747 @suffix s @suffix_function plural </>",
        "<Quantity> @integer 747 </>",
        SameTypeDifferentCore(Attachment),
    ),
    (
        "<Quantity> @numerator 4 @denominator 20 </>",
        "<TemporalName> @written_order md @month 4 @day 20 </>",
        DifferentType,
    ),
    (
        "<SequencePosition> @value 14 @construction regnal @written_form roman </>",
        "<SequencePosition> @value 14 @construction series @written_form roman </>",
        SameTypeDifferentCore(Construction),
    ),
];

#[test]
fn distance_pairs_are_symmetric_and_agree_with_the_signature() {
    let mut failures = Vec::new();
    for (index, (left, right, expected)) in TABLE.iter().enumerate() {
        let row = index + 1;
        let (a, b) = (node(left), node(right));
        let forward = distance_in_kind(&a, &b);
        let backward = distance_in_kind(&b, &a);
        if forward != *expected {
            failures.push(format!(
                "pair {row}: expected {expected:?}, got {forward:?}"
            ));
        }
        if backward != forward {
            failures.push(format!("pair {row}: asymmetric {forward:?} / {backward:?}"));
        }
        let same_signature = signature(&a) == signature(&b);
        let close = matches!(expected, Identical | Wording);
        if same_signature != close {
            failures.push(format!(
        "pair {row}: signature equal = {same_signature} but distance {expected:?} ({} / {})",
        signature(&a),
        signature(&b)
      ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn assertion_delta_examples() {
    let meter = node("<Quantity> @integer 400 @unit meter @unit_written meter </>");
    let million = node("<Quantity> @integer 400 @magnitude 6 @magnitude_written M </>");
    let bare = node("<Quantity> @integer 400 </>");
    let usd = node("<Quantity> @unit curr-usd @unit_written USD @integer 4 @decimal_tail 20 </>");
    let eur = node("<Quantity> @unit curr-eur @unit_written EUR @integer 4 @decimal_tail 20 </>");
    let fraction = node("<Quantity> @numerator 4 @denominator 20 </>");
    let date = node("<TemporalName> @written_order md @month 4 @day 20 </>");
    assert_eq!(assertion_delta(&meter, &million), AssertionDelta::Exchanges);
    assert_eq!(assertion_delta(&usd, &eur), AssertionDelta::Exchanges);
    assert_eq!(assertion_delta(&fraction, &date), AssertionDelta::Adds);
    assert_eq!(assertion_delta(&bare, &million), AssertionDelta::Omits);
    assert_eq!(assertion_delta(&million, &bare), AssertionDelta::Adds);
    assert_eq!(assertion_delta(&bare, &bare), AssertionDelta::None);
}

// -------------------------------------------------------------- signature

#[test]
fn signature_ignores_emission_order_and_hints_and_sees_derived_facts() {
    // Emission order.
    assert_eq!(
        signature(&node(
            "<Quantity> @integer 4 @unit curr-usd @unit_written USD @decimal_tail 20 </>"
        )),
        signature(&node(
            "<Quantity> @decimal_tail 20 @unit curr-usd @unit_written USD @integer 4 </>"
        ))
    );
    // Hints never.
    assert_eq!(
        signature(&node(
            "<Quantity> @integer 1200 ~grouping hundreds ~zero_word oh </>"
        )),
        signature(&node("<Quantity> @integer 1200 </>"))
    );
    // Open by presence (482 and 483 share), closed by value (curr-usd and
    // curr-eur differ).
    assert_eq!(
        signature(&node("<Quantity> @integer 482 </>")),
        signature(&node("<Quantity> @integer 483 </>"))
    );
    assert_ne!(
        signature(&node(
            "<Quantity> @integer 1 @unit curr-usd @unit_written USD </>"
        )),
        signature(&node(
            "<Quantity> @integer 1 @unit curr-eur @unit_written EUR </>"
        ))
    );
    // Repeated open fields by count.
    assert_ne!(
        signature(&node(
            "<Identifier> @scheme telephone @separator none @segment 555 @separator hyphen @segment 0147 </>"
        )),
        signature(&node(
            "<Identifier> @scheme telephone @separator none @segment 5550147 </>"
        ))
    );
    // Derived facts: improper fraction, segment kinds, abbreviated year.
    assert_ne!(
        signature(&node("<Quantity> @numerator 12 @denominator 4 </>")),
        signature(&node("<Quantity> @numerator 4 @denominator 20 </>"))
    );
    assert_eq!(
        signature(&node("<Quantity> @numerator 4 @denominator 4 </>")),
        signature(&node("<Quantity> @numerator 12 @denominator 4 </>")),
        "4/4 is improper (numerator >= denominator)"
    );
    assert_ne!(
        signature(&node(
            "<Identifier> @scheme unknown @separator none @segment 482 </>"
        )),
        signature(&node(
            "<Identifier> @scheme unknown @separator none @segment abc </>"
        ))
    );
    assert_ne!(
        signature(&node(
            "<TemporalName> @written_order mdy @month 4 @day 20 @year 26 </>"
        )),
        signature(&node(
            "<TemporalName> @written_order mdy @month 4 @day 20 @year 2026 </>"
        ))
    );
    // Written-form fields excluded.
    assert_eq!(
        signature(&node(
            "<Quantity> @integer 4 @magnitude 6 @magnitude_written M </>"
        )),
        signature(&node(
            "<Quantity> @integer 4 @magnitude 6 @magnitude_written m </>"
        ))
    );
    assert_eq!(
        signature(&node(
            "<Text> @written Dr. @expansion Doctor @expansion_class abbreviation </>"
        )),
        signature(&node(
            "<Text> @written Dr @expansion Doctor @expansion_class abbreviation </>"
        ))
    );
    // Deterministic across calls.
    let headed = node(
        "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment 482 </> </>",
    );
    assert_eq!(signature(&headed), signature(&headed.clone()));
}

// ------------------------------------------------------- structural rules

#[test]
fn n3_zero_denominator() {
    assert_eq!(
        codes("<Quantity> @numerator 4 @denominator 0 </>"),
        [Rule::N3]
    );
    assert_eq!(
        codes("<Quantity> @numerator 4 @denominator 00 </>"),
        [Rule::N3]
    );
    assert_eq!(
        codes("<Quantity> @numerator 4 @denominator 20 </>"),
        [] as [Rule; 0]
    );
}

#[test]
fn number_combinations_and_every_violation_is_reported() {
    assert_eq!(
        codes("<Quantity> @integer 4 @decimal_tail 5 @numerator 1 @denominator 2 </>"),
        [Rule::N2]
    );
    assert_eq!(codes("<Quantity> @integer 4 @magnitude 6 </>"), [Rule::N5]);
    assert_eq!(
        codes("<Quantity> @integer 4 @magnitude_written M </>"),
        [Rule::N5]
    );
    // Two violations at once: both reported (the checker is total).
    assert_eq!(
        codes("<Quantity> @decimal_tail 5 @numerator 1 @denominator 0 </>"),
        [Rule::N2, Rule::N3]
    );
    // The magnitude's closed set is the vocabulary: 13 is not a power the
    // schema names.
    assert!(matches!(
        marshal("<Quantity> @integer 4 @magnitude 13 @magnitude_written B </>"),
        Err(MarshalError::ClosedValueNotInVocabulary { .. })
    ));
}

#[test]
fn i1_identifier_shape_and_licensing() {
    assert_eq!(
        codes("<Identifier> @scheme unknown @separator hyphen @segment 482 </>"),
        [Rule::I1],
        "first separator must be none/paren/hash"
    );
    assert_eq!(
        codes("<Identifier> @scheme unknown @separator none @segment 1 @segment 2 </>"),
        [Rule::I1],
        "separator and segment are parallel"
    );
    assert_eq!(
        codes("<Identifier> @scheme unknown @separator none @segment </>"),
        [Rule::I1],
        "a segment must be non-empty"
    );
    // A bare transit identifier is well-formed; licensing is the grammar's.
    assert_eq!(
        codes("<Identifier> @scheme transit @separator none @segment 482 </>"),
        [] as [Rule; 0]
    );
    // An extension alone needs no segment; a scheme alone does.
    assert_eq!(
        codes("<Identifier> @scheme telephone @extension 2207 </>"),
        [] as [Rule; 0]
    );
    assert_eq!(codes("<Identifier> @scheme telephone </>"), [Rule::I1]);
    // A country code licenses a leading hyphen.
    assert_eq!(
        codes(
            "<Identifier> @scheme telephone @country_code 1 @separator hyphen @segment 412 @separator hyphen @segment 553 @separator hyphen @segment 7833 </>"
        ),
        [] as [Rule; 0]
    );
}

#[test]
fn i2_telephone_digit_groups() {
    assert_eq!(
        codes(
            "<Identifier> @scheme telephone @separator none @segment 2024 @separator hyphen @segment 01 @separator hyphen @segment 15 </>"
        ),
        [] as [Rule; 0],
        "1-4 digit groups are fine"
    );
    assert_eq!(
        codes(
            "<Identifier> @scheme telephone @separator none @segment 20240115 @separator hyphen @segment 1 </>"
        ),
        [Rule::I2],
        "an 8-digit group in a separated number"
    );
}

#[test]
fn t3_calendar_validity() {
    assert_eq!(
        codes("<TemporalName> @written_order md @month 2 @day 30 </>"),
        [Rule::T3]
    );
    assert_eq!(
        codes("<TemporalName> @written_order md @month 4 @day 31 </>"),
        [Rule::T3]
    );
    assert_eq!(
        codes("<TemporalName> @written_order md @month 4 @day 0 </>"),
        [Rule::T3]
    );
    assert_eq!(
        codes("<TemporalName> @written_order md @month 4 @day 32 </>"),
        [Rule::T3]
    );
    assert_eq!(
        codes("<TemporalName> @written_order mdy @month 2 @day 29 @year 2023 </>"),
        [Rule::T3]
    );
    assert_eq!(
        codes("<TemporalName> @written_order mdy @month 2 @day 29 @year 2024 </>"),
        [] as [Rule; 0]
    );
    assert_eq!(
        codes("<TemporalName> @written_order mdy @month 2 @day 29 @year 1900 </>"),
        [Rule::T3],
        "1900 is not a leap year"
    );
    assert_eq!(
        codes("<TemporalName> @written_order md @month 2 @day 29 </>"),
        [] as [Rule; 0],
        "without a year, Feb 29 is possible"
    );
    // Month 20 is not in the closed vocabulary: a marshalling error, not T3.
    assert!(matches!(
        marshal("<TemporalName> @written_order dm @day 4 @month 20 </>"),
        Err(MarshalError::ClosedValueNotInVocabulary { .. })
    ));
    // The dm assignment of 12/4 is accepted; a year has any length.
    assert_eq!(
        codes("<TemporalName> @written_order dm @day 12 @month 4 </>"),
        [] as [Rule; 0]
    );
    assert_eq!(
        codes("<TemporalName> @written_order mdy @month 4 @day 20 @year 12345 </>"),
        [] as [Rule; 0]
    );
}

#[test]
fn t4_clock_ranges() {
    assert_eq!(codes("<TemporalName> @hour 25 </>"), [Rule::T4]);
    // 24:00 stands on the whole hour only.
    assert_eq!(codes("<TemporalName> @hour 24 </>"), [] as [Rule; 0]);
    assert_eq!(codes("<TemporalName> @hour 24 @minute 30 </>"), [Rule::T4]);
    assert_eq!(
        codes("<TemporalName> @hour 13 @meridiem pm </>"),
        [Rule::T4]
    );
    assert_eq!(codes("<TemporalName> @hour 0 @meridiem am </>"), [Rule::T4]);
    assert_eq!(
        codes("<TemporalName> @hour 12 @meridiem pm </>"),
        [] as [Rule; 0]
    );
    assert_eq!(codes("<TemporalName> @hour 4 @minute 60 </>"), [Rule::T4]);
    assert_eq!(
        codes("<TemporalName> @hour 4 @minute 30 @second 59 </>"),
        [] as [Rule; 0]
    );
    assert_eq!(
        codes("<TemporalName> @hour 0 @minute 0 </>"),
        [] as [Rule; 0]
    );
}

#[test]
fn temporal_shape() {
    assert_eq!(
        codes("<TemporalName> @written_order md </>"),
        [Rule::B23, Rule::T1, Rule::T2]
    );
    assert_eq!(codes("<TemporalName> @decade 1985 </>"), [Rule::T6]);
    assert_eq!(codes("<TemporalName> @decade 1980 </>"), [] as [Rule; 0]);
    assert_eq!(
        codes("<TemporalName> @year 2023 @season_second_year 24 </>"),
        [] as [Rule; 0]
    );
    assert_eq!(
        codes("<TemporalName> @year 2023 @season_second_year 25 </>"),
        [Rule::T7]
    );
    // An era without a year: T5, and T2 because an era is a calendar
    // modifier with no calendar field to modify.
    assert_eq!(codes("<TemporalName> @era BC </>"), [Rule::T2, Rule::T5]);
    assert_eq!(
        codes("<TemporalName> @written_order md @month 4 @day 20 @year 2026 </>"),
        [Rule::B23],
        "md with a year"
    );
    assert_eq!(
        codes("<TemporalName> @written_order mdy @month 4 @day 20 </>"),
        [Rule::B23],
        "mdy without a year"
    );
    assert_eq!(
        codes("<TemporalName> @month 4 @day 20 </>"),
        [Rule::B23],
        "two numeric calendar fields without written_order"
    );
}

#[test]
fn sequence_position() {
    let position = |rest: &str| {
        format!("<SequencePosition> @construction plain @written_form arabic_suffixed {rest} </>")
    };
    assert_eq!(codes(&position("@value 0")), [Rule::S1]);
    assert_eq!(codes(&position("@value 1 @suffix_written th")), [Rule::S4]);
    assert_eq!(
        codes(&position("@value 1 @suffix_written st")),
        [] as [Rule; 0]
    );
    assert_eq!(
        codes(&position("@value 11 @suffix_written th")),
        [] as [Rule; 0]
    );
    assert_eq!(codes(&position("@value 11 @suffix_written st")), [Rule::S4]);
    assert_eq!(
        codes(&position("@value 21 @suffix_written st")),
        [] as [Rule; 0]
    );
    assert_eq!(
        codes(&position("@value 112 @suffix_written th")),
        [] as [Rule; 0]
    );
    // `3.` is an ordinal where the locale licenses `.` (Tamil), not in
    // English.
    assert_eq!(codes(&position("@value 3 @suffix_written .")), [Rule::S4]);
    // Roman above 3999; regnal outside HeadedNumber.
    assert_eq!(
        codes("<SequencePosition> @value 4000 @construction plain @written_form roman </>"),
        [Rule::S2]
    );
    assert_eq!(
        codes("<SequencePosition> @value 14 @construction regnal @written_form roman </>"),
        [Rule::S3]
    );
    assert_eq!(
        codes(
            "<HeadedNumber> @head_position after @head <Text> @words Louis </> @number <SequencePosition> @value 14 @construction regnal @written_form roman </> </>"
        ),
        [] as [Rule; 0]
    );
}

#[test]
fn distributive_pairs() {
    let pair = |role: &str, a: &str, b: &str| {
        format!(
            "<DistributivePair> @role {role} @part <Quantity> @integer {a} </> @part <Quantity> @integer {b} </> </>"
        )
    };
    assert_eq!(codes(&pair("out_of", "12", "4")), [Rule::P3]);
    assert_eq!(codes(&pair("out_of", "20", "4")), [Rule::P3]);
    assert_eq!(codes(&pair("out_of", "4", "20")), [] as [Rule; 0]);
    assert_eq!(codes(&pair("out_of", "4", "4")), [] as [Rule; 0]);
    assert_eq!(codes(&pair("attempt_line", "3", "2")), [Rule::P3]);
    assert_eq!(codes(&pair("score", "30", "2")), [] as [Rule; 0]);
    assert_eq!(codes(&pair("vitals", "80", "120")), [Rule::P5]);
    assert_eq!(codes(&pair("split", "101", "0")), [Rule::P4]);
    assert_eq!(codes(&pair("odds", "3", "0")), [Rule::P6]);
    assert_eq!(
        codes("<DistributivePair> @role out_of @part <Quantity> @integer 4 </> </>"),
        [Rule::P1]
    );
    // A series takes any number of parts; a score takes two.
    let parts = "@part <Quantity> @integer 15 </> @part <Quantity> @integer 30 </> @part <Quantity> @integer 45 </> @part <Quantity> @integer 60 </>";
    assert_eq!(
        codes(&format!(
            "<DistributivePair> @role series {parts} @magnitude 3 @magnitude_written k </>"
        )),
        [] as [Rule; 0]
    );
    assert_eq!(
        codes(&format!("<DistributivePair> @role score {parts} </>")),
        [Rule::P1]
    );
    assert_eq!(
        codes(
            "<DistributivePair> @role out_of @part <Quantity> @integer 4 </> @part <TemporalName> @month 3 @day 4 @written_order md </> </>"
        ),
        [Rule::X1],
        "never a TemporalName in an amount slot"
    );
}

#[test]
fn intervals() {
    assert_eq!(
        codes(
            "<Interval> @from <Interval> @from <Quantity> @integer 1 </> @to <Quantity> @integer 2 </> </> @to <Quantity> @integer 3 </> </>"
        ),
        [Rule::R1, Rule::R5]
    );
    assert_eq!(
        codes("<Interval> @from <Quantity> @integer 5 </> @to <Quantity> @integer 2 </> </>"),
        [Rule::R2]
    );
    assert_eq!(
        codes("<Interval> @from <Quantity> @integer 2 </> @to <TemporalName> @hour 5 </> </>"),
        [Rule::R1]
    );
    assert_eq!(
        codes(
            "<Interval> @from <Quantity> @integer 2 @unit meter @unit_written meter </> @to <Quantity> @integer 5 @unit kilogram @unit_written kilogram </> </>"
        ),
        [Rule::R1],
        "endpoints measure different quantities"
    );
    // Endpoints in two units of one quantity are a range, their values not
    // compared: 500 m to 2 km.
    assert_eq!(
        codes(
            "<Interval> @from <Quantity> @integer 500 @unit meter @unit_written m </> @to <Quantity> @integer 2 @unit kilometer @unit_written km </> </>"
        ),
        Vec::<Rule>::new(),
    );
    // A unit on the Interval distributes into both endpoints.
    let distributed = node(
        "<Interval> @from <Quantity> @integer 2 </> @to <Quantity> @integer 5 </> @unit hour @unit_written hour </>",
    );
    assert_eq!(
        check_in(&distributed, Locale::get("en").unwrap(), &BACKWARD_ERAS),
        Ok(())
    );
    assert!(matches!(
        marshal(
            "<Interval> @from <Quantity> @integer 2 @unit minute @unit_written minute </> @to <Quantity> @integer 5 </> @unit hour @unit_written hour </>"
        ),
        Err(MarshalError::UnitDistributionConflict { .. })
    ));
}

#[test]
fn constructions_and_sequences() {
    assert_eq!(
        codes(
            "<HeadedNumber> @head_position before @head <Text> @words Flights </> @number <Identifier> @scheme transit @separator none @segment 482 </> @number <Identifier> @scheme transit @separator none @segment 483 </> </>"
        ),
        [Rule::C3],
        "two numbers need one coordinator"
    );
    assert_eq!(
        codes(
            "<HeadedNumber> @head_position before @head <Text> @words Flights </> @number <Identifier> @scheme transit @separator none @segment 482 </> @coordinator <Text> @words and </> @number <Identifier> @scheme room @separator none @segment 483 </> </>"
        ),
        [Rule::C3],
        "every number has the same scheme"
    );
    assert_eq!(
        codes("<Sequence> @item <Text> @words Flight </> </>"),
        [Rule::B45]
    );
    assert_eq!(
        codes(
            "<Sequence> @item <Text> @words a </> @item <Sequence> @item <Text> @words b </> @item <Text> @words c </> </> </>"
        ),
        [Rule::B45]
    );
}

// ------------------------------------------------------------ marshalling

#[test]
fn marshalling_boundary() {
    // A singular field twice.
    assert!(matches!(
        marshal("<Quantity> @integer 4 @integer 5 </>"),
        Err(MarshalError::RepeatedSingular { .. })
    ));
    // Text where a node is required, node where text is required.
    assert!(matches!(
        marshal("<Interval> @from 4 @to <Quantity> @integer 5 </> </>"),
        Err(MarshalError::WrongValueKind { .. })
    ));
    assert!(matches!(
        marshal("<Quantity> @integer <Quantity> @integer 4 </> </>"),
        Err(MarshalError::WrongValueKind { .. })
    ));
    // An unknown signature-bearing field is an error in every mode.
    assert!(matches!(
        from_quark(
            &wire("<Quantity> @integer 4 @scheme x </>"),
            Strictness::Lenient
        ),
        Err(MarshalError::UnknownField { .. })
    ));
    // An unknown non-signature field lands in `extra` when lenient.
    match from_quark(
        &wire("<Quantity> @integer 4 @nonesuch x </>"),
        Strictness::Lenient,
    ) {
        Ok(node) => assert_eq!(node.extra.len(), 1),
        Err(error) => {
            panic!("lenient should keep an unknown open field: {error:?}")
        }
    }
    // An unknown type is carried.
    let unknown =
        from_quark(&wire("<Nonesuch> @integer 4 </>"), Strictness::Lenient).expect("carried");
    assert_eq!(unknown.type_name(), "Nonesuch");
    // An attribute not declared for the type.
    assert!(matches!(
        marshal("<Identifier> @scheme unknown @separator none @segment 4 ~year_reading pairs </>"),
        Err(MarshalError::AttributeNotDeclaredForType { .. })
            | Err(MarshalError::UnknownAttribute { .. })
    ));
    // Whitespace in a hand-built wire value.
    let mut spaced = wire("<Quantity> @integer 4 </>");
    spaced.members.push(quark::Member::Field {
        name: "unit".into(),
        value: quark::Value::Text(b"US D".to_vec()),
    });
    assert!(matches!(
        from_quark(&spaced, Strictness::Strict),
        Err(MarshalError::WhitespaceInValue { .. })
    ));
}
