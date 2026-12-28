use super::*;
use crate::marshal::{Strictness, from_quark};
use crate::signature::signature;

fn node(text: &str) -> Node {
    from_quark(&text.parse().unwrap(), Strictness::Strict).unwrap()
}

/// One pair per distance kind, checked in both directions.
#[test]
fn decision_table() {
    use CoreDifference::*;
    use DistanceInKind::*;
    let flight_head = "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment 482 </> </>";
    let rows = [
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
        // Where a label's words break is wording; the label is the core.
        (
            "<Identifier> @scheme electronic @electronic_kind domain @host nytimes @host com </>",
            "<Identifier> @scheme electronic @electronic_kind domain @host n,y,times @host com </>",
            Wording,
        ),
        (
            "<Identifier> @scheme electronic @electronic_kind email @username peter,the,bunny @host example @host com </>",
            "<Identifier> @scheme electronic @electronic_kind email @username peterthe,bunny @host example @host com </>",
            Wording,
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
        // The rate-denominator amount lives in the unit slot: an
        // amount-presence contest ("per five milliliters" vs "per
        // milliliter") is a Unit-kind difference, not Value.
        (
            "<Quantity> @integer 250 @unit milligram @per_unit milliliter @unit_written mg/mL @unit_denominator_amount 5 </>",
            "<Quantity> @integer 250 @unit milligram @per_unit milliliter @unit_written mg/mL </>",
            SameTypeDifferentCore(Unit),
        ),
        // A different denominator is a different unit: per hour vs per day,
        // and a denominator present vs absent.
        (
            "<Quantity> @integer 5 @unit curr-usd @per_unit hour @unit_written $/hr </>",
            "<Quantity> @integer 5 @unit curr-usd @per_unit day @unit_written $/hr </>",
            SameTypeDifferentCore(Unit),
        ),
        (
            "<Quantity> @integer 5 @unit curr-usd @per_unit hour @unit_written $/hr </>",
            "<Quantity> @integer 5 @unit curr-usd @unit_written $/hr </>",
            SameTypeDifferentCore(Unit),
        ),
        (
            "<Quantity> @integer 5 @unit microgram @per_unit kilogram @per_unit minute @unit_written mcg/kg/min </>",
            "<Quantity> @integer 5 @unit microgram @per_unit minute @per_unit kilogram @unit_written mcg/kg/min </>",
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
            flight_head,
            "<Sequence> @item <Text> @words Flight </> @item <Quantity> @integer 482 </> </>",
            DifferentSegmentation,
        ),
        (
            flight_head,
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
    for (index, (left, right, expected)) in rows.iter().enumerate() {
        let (a, b) = (node(left), node(right));
        assert_eq!(distance_in_kind(&a, &b), *expected, "row {}", index + 1);
        assert_eq!(
            distance_in_kind(&b, &a),
            *expected,
            "row {} reversed",
            index + 1
        );
        let equal_signatures = signature(&a) == signature(&b);
        let near = matches!(expected, Identical | Wording);
        assert_eq!(
            equal_signatures,
            near,
            "row {} signature property",
            index + 1
        );
    }
}

#[test]
fn clarifications() {
    use CoreDifference::*;
    use DistanceInKind::*;
    // Another label is another value, split or not.
    assert_eq!(
        distance_in_kind(
            &node(
                "<Identifier> @scheme electronic @electronic_kind domain @host n,y,times @host com </>"
            ),
            &node(
                "<Identifier> @scheme electronic @electronic_kind domain @host la,times @host com </>"
            ),
        ),
        SameTypeDifferentCore(Value)
    );
    // A word break never hides an attachment.
    assert_eq!(
        distance_in_kind(
            &node(
                "<Identifier> @scheme electronic @electronic_kind domain @host n,y,times @host com </>"
            ),
            &node(
                "<Identifier> @scheme electronic @electronic_kind domain @host nytimes @host com @suffix 's @suffix_function possessive </>"
            ),
        ),
        SameTypeDifferentCore(Attachment)
    );
    // A child's word break never hides the wrapper's attachment.
    assert_eq!(
        distance_in_kind(
            &node(
                "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment u,a </> </>"
            ),
            &node(
                "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment ua </> @suffix 's @suffix_function possessive </>"
            ),
        ),
        SameTypeDifferentCore(Attachment)
    );
    assert_eq!(
        distance_in_kind(
            &node(
                "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment u,a </> </>"
            ),
            &node(
                "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment ua </> </>"
            ),
        ),
        Wording
    );
    // Separators and country code presence are Value.
    assert_eq!(
        distance_in_kind(
            &node(
                "<Identifier> @scheme telephone @separator none @segment 555 @separator hyphen @segment 0147 </>"
            ),
            &node(
                "<Identifier> @scheme telephone @separator none @segment 555 @separator dot @segment 0147 </>"
            )
        ),
        SameTypeDifferentCore(Value)
    );
    // Written-form fields are ignored.
    assert_eq!(
        distance_in_kind(
            &node("<Quantity> @integer 4 @magnitude 6 @magnitude_written M </>"),
            &node("<Quantity> @integer 4 @magnitude 6 @magnitude_written mn </>")
        ),
        Identical
    );
    // The magnitude is by value in the signature, so a written-out value
    // and a magnitude form are two cores, not one.
    assert_eq!(
        distance_in_kind(
            &node("<Quantity> @integer 4 @decimal_tail 2 @magnitude 6 @magnitude_written M </>"),
            &node("<Quantity> @integer 4200000 </>")
        ),
        SameTypeDifferentCore(Value)
    );
    // approximation_written is a written form like magnitude_written.
    let at_least_plus =
        node("<Quantity> @integer 5 @approximation at_least @approximation_written + </>");
    let at_least_sign =
        node("<Quantity> @integer 5 @approximation at_least @approximation_written ≥ </>");
    assert_eq!(distance_in_kind(&at_least_plus, &at_least_sign), Identical);
    assert_eq!(signature(&at_least_plus), signature(&at_least_sign));
    assert_eq!(
        signature(&at_least_plus).0,
        "Quantity{integer,approximation:at_least}"
    );
    // Chains align positionally; arity mismatch is Value.
    let chain = "<Quantity> @part <Quantity> @integer 2 @unit hour @unit_written hour </> @part <Quantity> @integer 45 @unit minute @unit_written minute </> </>";
    assert_eq!(distance_in_kind(&node(chain), &node(chain)), Identical);
    assert_eq!(
        distance_in_kind(
            &node(chain),
            &node(
                "<Quantity> @part <Quantity> @integer 2 @unit hour @unit_written hour </> @part <Quantity> @integer 45 @unit minute @unit_written minute </> @part <Quantity> @integer 3 @unit second @unit_written second </> </>"
            )
        ),
        SameTypeDifferentCore(Value)
    );
    // Sequences of different arity.
    assert_eq!(
        distance_in_kind(
            &node("<Sequence> @item <Text> @words a </> @item <Quantity> @integer 1 </> </>"),
            &node(
                "<Sequence> @item <Text> @words a </> @item <Quantity> @integer 1 </> @item <Text> @words b </> </>"
            )
        ),
        DifferentSegmentation
    );
}

#[test]
fn a_written_day_suffix_is_not_a_difference() {
    let with_suffix =
        node("<TemporalName> @written_order md @month 4 @day 21 @day_suffix_written st </>");
    let without = node("<TemporalName> @written_order md @month 4 @day 21 </>");
    assert_eq!(
        distance_in_kind(&with_suffix, &without),
        DistanceInKind::Identical
    );
    assert_eq!(signature(&with_suffix), signature(&without));
}

#[test]
fn a_child_in_another_field_is_a_field_assignment() {
    // The same Text as a region and as a country: two signatures, so never
    // Identical.
    let region =
        node("<Address> @locality <Text> @words Portland </> @region <Text> @words Oregon </> </>");
    let country = node(
        "<Address> @locality <Text> @words Portland </> @country <Text> @words Oregon </> </>",
    );
    assert_ne!(signature(&region), signature(&country));
    assert_eq!(
        distance_in_kind(&region, &country),
        DistanceInKind::SameTypeDifferentCore(CoreDifference::FieldAssignment)
    );
    assert_eq!(
        distance_in_kind(&region, &region),
        DistanceInKind::Identical
    );
}

#[test]
fn assertion_deltas_see_through_intervals_and_pairs() {
    // Marshalling moves the shared unit into the endpoints.
    let meters = node(
        "<Interval> @from <Quantity> @integer 5 </> @to <Quantity> @integer 10 </> @unit meter @unit_written m </>",
    );
    let bare =
        node("<Interval> @from <Quantity> @integer 5 </> @to <Quantity> @integer 10 </> </>");
    assert_eq!(assertion_delta(&meters, &bare), AssertionDelta::Adds);
    assert_eq!(assertion_delta(&bare, &meters), AssertionDelta::Omits);
    let feet = node(
        "<Interval> @from <Quantity> @integer 5 </> @to <Quantity> @integer 10 </> @unit foot @unit_written ft </>",
    );
    assert_eq!(assertion_delta(&meters, &feet), AssertionDelta::Exchanges);
    let pair = |unit: &str| {
        node(&format!(
            "<DistributivePair> @role dimensions @part <Quantity> @integer 2 </> @part <Quantity> @integer 4 </> {unit}</>"
        ))
    };
    assert_eq!(
        assertion_delta(&pair("@unit meter @unit_written m "), &pair("")),
        AssertionDelta::Adds
    );
}

#[test]
fn assertion_deltas() {
    let meter = node("<Quantity> @integer 400 @unit meter @unit_written meter </>");
    let magnitude = node("<Quantity> @integer 400 @magnitude 6 @magnitude_written M </>");
    let bare = node("<Quantity> @integer 400 </>");
    assert_eq!(
        assertion_delta(&meter, &magnitude),
        AssertionDelta::Exchanges
    );
    assert_eq!(
        assertion_delta(
            &node("<Quantity> @unit curr-usd @unit_written USD @integer 4 </>"),
            &node("<Quantity> @unit curr-eur @unit_written EUR @integer 4 </>")
        ),
        AssertionDelta::Exchanges
    );
    assert_eq!(
        assertion_delta(
            &node("<Quantity> @numerator 4 @denominator 20 </>"),
            &node("<TemporalName> @written_order md @month 4 @day 20 </>")
        ),
        AssertionDelta::Adds
    );
    assert_eq!(assertion_delta(&bare, &magnitude), AssertionDelta::Omits);
    assert_eq!(assertion_delta(&bare, &bare), AssertionDelta::None);
    // A denominator alone is a unit assertion: 6/day is a count per day.
    let per_day = node("<Quantity> @integer 400 @per_unit day @unit_written /day </>");
    assert_eq!(assertion_delta(&per_day, &bare), AssertionDelta::Adds);
    assert_eq!(assertion_delta(&per_day, &meter), AssertionDelta::Exchanges);
    assert_eq!(
        assertion_delta(
            &node("<TemporalName> @hour 3 @meridiem pm </>"),
            &node("<TemporalName> @hour 3 </>")
        ),
        AssertionDelta::Adds
    );
}
