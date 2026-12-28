use super::*;
use crate::marshal::{Strictness, from_quark};
use crate::node::{Core, Digits, Quantity};

/// The eras whose years count backward, as the English grammar's tables
/// name them (`linearizer_table` `backward_eras`).
const BACKWARD_ERAS: [&str; 2] = ["bc", "bce"];

fn node(text: &str) -> Node {
    from_quark(&text.parse().unwrap(), Strictness::Strict).unwrap()
}

fn codes(text: &str) -> Vec<Rule> {
    codes_of(&node(text))
}

fn codes_of(node: &Node) -> Vec<Rule> {
    let mut codes: Vec<Rule> = match check_in(node, Locale::get("en").unwrap(), &BACKWARD_ERAS) {
        Ok(()) => Vec::new(),
        Err(violations) => violations.into_iter().map(|v| v.code).collect(),
    };
    codes.sort();
    codes.dedup();
    codes
}

#[test]
fn a_rule_reads_as_its_statement() {
    assert_eq!(codes("<Quantity> @integer 4 @magnitude 6 </>"), [Rule::N5]);
    assert_eq!(
        codes("<Quantity> @integer 5 @unit curr-usd @per_unit curr-eur @unit_written USD/EUR </>"),
        [Rule::Q3]
    );
    assert_eq!(
        codes("<Quantity> @integer 5 @unit meter @denomination minor @unit_written m </>"),
        [Rule::N12]
    );
    assert_eq!(codes("<Text> @written Dr. </>"), [Rule::B37]);
    assert_eq!(codes("<Quantity> @integer 48 </>"), Vec::<Rule>::new());
}

#[test]
fn a_written_form_is_judged_by_the_locale_s_forms() {
    let codes_in = |text: &str, tag: &str| -> Vec<Rule> {
        match check_in(&node(text), Locale::get(tag).unwrap(), &BACKWARD_ERAS) {
            Ok(()) => Vec::new(),
            Err(violations) => violations.into_iter().map(|v| v.code).collect(),
        }
    };
    let euro_as_dollar = "<Quantity> @integer 5 @unit curr-eur @unit_written $ </>";
    assert_eq!(codes_in(euro_as_dollar, "en"), [Rule::U2]);
    assert_eq!(codes_in(euro_as_dollar, "fr"), [Rule::U2]);
    // kr writes the krone in Norwegian, never the euro.
    let krone = "<Quantity> @integer 5 @unit curr-nok @unit_written kr </>";
    assert_eq!(codes_in(krone, "nb"), Vec::<Rule>::new());
    assert_eq!(
        codes_in(
            "<Quantity> @integer 5 @unit curr-eur @unit_written kr </>",
            "nb"
        ),
        [Rule::U2]
    );
    // English reads no lone `P`, CLDR's pula: there it writes any unit.
    let pence = "<Quantity> @integer 5 @unit curr-gbp @unit_written P </>";
    assert!(codes_in(pence, "en").is_empty());
}

#[test]
fn a_written_form_with_a_space_is_judged_as_the_table_lists_it() {
    // The notation cannot write `sq ft`; a hand-built node can, and the
    // form is the table's `sq ft` all the same.
    let mut node = node("<Quantity> @integer 5 @unit meter @unit_written x </>");
    if let Core::Quantity(quantity) = &mut node.core {
        quantity.unit_written = Some("sq ft".into());
    }
    assert!(codes_of(&node).contains(&Rule::U2), "{:?}", codes_of(&node));
}

#[test]
fn the_unit_group_distributes_before_its_rules_apply() {
    // The interval writes the group once; each endpoint then has a unit
    // and its written form.
    assert_eq!(
        codes(
            "<Interval> @from <Quantity> @integer 12 </> @to <Quantity> @integer 15 </> @unit minute @unit_written minute </>"
        ),
        Vec::<Rule>::new()
    );
    // A chain link's unit completed from the family needs no written form;
    // the same unit on a lone quantity does.
    assert_eq!(
        codes(
            "<Quantity> @part <Quantity> @integer 5 @unit foot @unit_written ' </> @part <Quantity> @integer 4 @unit inch </> </>"
        ),
        Vec::<Rule>::new()
    );
    assert_eq!(codes("<Quantity> @integer 4 @unit inch </>"), [Rule::N8]);
}

#[test]
fn whitespace_in_a_value_is_e9() {
    // The notation cannot write a value with whitespace; a hand-built node
    // can.
    let mut node = node("<Text> @words a </>");
    if let Core::Text(text) = &mut node.core {
        text.words = Some("a b".into());
    }
    assert_eq!(codes_of(&node), [Rule::E9]);
}

#[test]
fn a_hand_built_child_of_a_type_the_field_does_not_accept_is_schema() {
    // The marshaller refuses the child's type; a hand-built node never went
    // through it.
    let mut node = node("<TitledName> @title <Text> @words Dr </> @name <Text> @words W </> </>");
    if let Core::TitledName(titled) = &mut node.core {
        *titled.title = Node::new(Core::Quantity(Quantity {
            integer: Some(Digits::new("1")),
            ..Default::default()
        }));
    }
    assert!(
        codes_of(&node).contains(&Rule::SCHEMA),
        "{:?}",
        codes_of(&node)
    );
}

#[test]
fn a_house_number_range_runs_from_the_lower_number() {
    let house = |segments: &str, reading: &str| {
        codes(&format!(
            "<Address> @house_number <Identifier> @scheme unknown @separator none {segments}{reading} </> @street <Street> @name <Text> @words Main </> @kind <Text> @written St @expansion street @expansion_class abbreviation </> </> </>"
        ))
    };
    let spoken = " ~separator_reading spoken";
    assert!(house("@segment 22 @separator hyphen @segment 30", spoken).is_empty());
    assert!(house("@segment 98 @separator hyphen @segment 102", spoken).is_empty());
    assert_eq!(
        house("@segment 40 @separator hyphen @segment 11", spoken),
        [Rule::AD4]
    );
    assert_eq!(
        house("@segment 30 @separator hyphen @segment 30", spoken),
        [Rule::AD4]
    );
    assert_eq!(
        house("@segment 100 @separator hyphen @segment 02", spoken),
        [Rule::AD4]
    );
    // The lower number's leading zeros add nothing to its value.
    for low in ["08", "008"] {
        let segments = format!("@segment {low} @separator hyphen @segment 9");
        assert!(house(&segments, spoken).is_empty(), "{low}-9");
    }
    assert_eq!(
        house("@segment 08 @separator hyphen @segment 7", spoken),
        [Rule::AD4]
    );
    // Said with a pause, any two numbers are a house number.
    assert!(house("@segment 40 @separator hyphen @segment 11", "").is_empty());
    // A said slash is no range word.
    assert!(house("@segment 40 @separator slash @segment 11", spoken).is_empty());
    // The digits of any script are compared by value: Arabic-Indic `١٨-١٢`
    // and full-width `４０-１１` run down, `١٢-١٨` up.
    for (low, high) in [
        ("\u{661}\u{668}", "\u{661}\u{662}"),
        ("\u{ff14}\u{ff10}", "\u{ff11}\u{ff11}"),
    ] {
        let segments = format!("@segment {low} @separator hyphen @segment {high}");
        assert_eq!(house(&segments, spoken), [Rule::AD4], "{low}-{high}");
    }
    assert!(
        house(
            "@segment \u{661}\u{662} @separator hyphen @segment \u{661}\u{668}",
            spoken
        )
        .is_empty()
    );
}
