use super::*;
use night_heron_structure::marshal::{Strictness, from_quark, to_quark};

fn node(text: &str) -> Node {
    from_quark(&text.parse().unwrap(), Strictness::Strict).unwrap_or_else(|e| panic!("{text}: {e}"))
}

/// The spoken form of `text` by a grammar whose `linearizer_table` has
/// `rows`, each `key\tclass`.
fn spoken_by(rows: &[&str], text: &str) -> String {
    let tables: String = rows
        .iter()
        .map(|row| format!("linearizer_table\t{row}\n"))
        .collect();
    let catalogues = crate::testing::toy_grammar::tables(&tables);
    to_quark(&spoken_form(&node(text), Linearization::of(&catalogues))).to_string()
}

fn spoken_wire(text: &str) -> String {
    spoken_by(&["meridiem_unsaid\tminute:00"], text)
}

#[test]
fn an_abbreviated_end_is_read_as_written() {
    // The grammar emits "1968-69" abbreviated; the marshaller completes it
    // to 1969; the spoken form cuts it back to the written pair.
    assert_eq!(
        spoken_wire(
            "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 69 </> @end_abbreviated true </>"
        ),
        "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 69 </> @end_abbreviated true </>"
    );
    // Pages "112-15": completed 115, read "fifteen".
    assert_eq!(
        spoken_wire(
            "<Interval> @from <Quantity> @integer 112 </> @to <Quantity> @integer 15 </> @end_abbreviated true </>"
        ),
        "<Interval> @from <Quantity> @integer 112 </> @to <Quantity> @integer 15 </> @end_abbreviated true </>"
    );
    // A widened suffix never starts with a zero: "108-9" reads "nine".
    assert_eq!(
        spoken_wire(
            "<Interval> @from <Quantity> @integer 108 </> @to <Quantity> @integer 9 </> @end_abbreviated true </>"
        ),
        "<Interval> @from <Quantity> @integer 108 </> @to <Quantity> @integer 9 </> @end_abbreviated true </>"
    );
    // …except at the four-digit-year site: "(2002-06)" keeps the written
    // zero-led pair (completed 2006, cut back to "06"; the one-digit "6"
    // has no reader).
    assert_eq!(
        spoken_wire(
            "<Interval> @from <TemporalName> @year 2002 </> @to <TemporalName> @year 06 </> @end_abbreviated true </>"
        ),
        "<Interval> @from <TemporalName> @year 2002 </> @to <TemporalName> @year 06 </> @end_abbreviated true </>"
    );
    // "Romans 12:1-2": the shared chapter is dropped from the end.
    assert_eq!(
        spoken_wire(
            "<Interval> @from <IndexVector> @scheme chapter_verse @separator colon @component 12 @component 1 </> @to <IndexVector> @scheme chapter_verse @separator colon @component 2 </> @end_abbreviated true </>"
        ),
        "<Interval> @from <IndexVector> @scheme chapter_verse @separator colon @component 12 @component 1 </> @to <IndexVector> @scheme chapter_verse @separator colon @component 2 </> @end_abbreviated true </>"
    );
    // Without the flag the full end is spoken.
    assert_eq!(
        spoken_wire(
            "<Interval> @from <TemporalName> @year 1914 </> @to <TemporalName> @year 1918 </> </>"
        ),
        "<Interval> @from <TemporalName> @year 1914 </> @to <TemporalName> @year 1918 </> </>"
    );
}

/// How an abbreviated end is said is the language's: whole, or by at
/// least as many digits as its tables say.
#[test]
fn an_abbreviated_end_is_said_as_the_tables_say() {
    let written = "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 69 </> @end_abbreviated true </>";
    assert_eq!(
        spoken_by(&["abbreviated_end\twhole"], written),
        "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 1969 </> @end_abbreviated true </>"
    );
    assert_eq!(
        spoken_by(&["abbreviated_end\t3"], written),
        "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 969 </> @end_abbreviated true </>"
    );
    // At least as many digits as the end has is the whole end, never the
    // differing digits alone.
    assert_eq!(
        spoken_by(&["abbreviated_end\t4"], written),
        "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 1969 </> @end_abbreviated true </>"
    );
    assert_eq!(
        spoken_by(
            &["abbreviated_end\t2"],
            "<Interval> @from <Quantity> @integer 12 </> @to <Quantity> @integer 5 </> @end_abbreviated true </>"
        ),
        "<Interval> @from <Quantity> @integer 12 </> @to <Quantity> @integer 15 </> @end_abbreviated true </>"
    );
    // The digits of any script, a widened zero by its value.
    assert_eq!(
        abbreviated_suffix(
            "\u{967}\u{96f}\u{96c}\u{968}",
            "\u{967}\u{96f}\u{96c}\u{96f}",
            2,
            false
        ),
        Some("\u{96c}\u{96f}".to_string())
    );
    assert_eq!(
        abbreviated_suffix("\u{967}\u{966}\u{968}", "\u{967}\u{966}\u{96f}", 2, false),
        Some("\u{96f}".to_string())
    );
    for (class, parsed) in [
        ("whole", Ok(AbbreviatedEnd::Whole)),
        ("2", Ok(AbbreviatedEnd::Digits(2))),
    ] {
        let tables = crate::testing::toy_grammar::tables(&format!(
            "linearizer_table\tabbreviated_end\t{class}\n"
        ));
        assert_eq!(AbbreviatedEnd::parse(&tables), parsed);
    }
    for class in ["0", "two", ""] {
        let tables = crate::testing::toy_grammar::tables(&format!(
            "linearizer_table\tabbreviated_end\t{class}\n"
        ));
        assert!(AbbreviatedEnd::parse(&tables).is_err(), "{class:?}");
    }
}

#[test]
fn a_shared_meridiem_is_said_once() {
    // "5-6 PM": both endpoints carry pm; the spoken form keeps only `to`'s.
    assert_eq!(
        spoken_wire(
            "<Interval> @from <TemporalName> @hour 5 @meridiem pm </> @to <TemporalName> @hour 6 @meridiem pm </> </>"
        ),
        "<Interval> @from <TemporalName> @hour 5 </> @to <TemporalName> @hour 6 @meridiem pm </> </>"
    );
    // "9:00am-10:30am": the whole hour that loses the meridiem reads as the
    // hour alone, its `:00` dropped with it; other minutes stay.
    assert_eq!(
        spoken_wire(
            "<Interval> @from <TemporalName> @hour 9 @minute 00 @meridiem am </> @to <TemporalName> @hour 10 @minute 30 @meridiem am </> </>"
        ),
        "<Interval> @from <TemporalName> @hour 9 </> @to <TemporalName> @hour 10 @minute 30 @meridiem am </> </>"
    );
    assert_eq!(
        spoken_wire(
            "<Interval> @from <TemporalName> @hour 9 @minute 15 @meridiem am </> @to <TemporalName> @hour 10 @meridiem am </> </>"
        ),
        "<Interval> @from <TemporalName> @hour 9 @minute 15 </> @to <TemporalName> @hour 10 @meridiem am </> </>"
    );
    // A whole hour with its seconds keeps its minutes.
    assert_eq!(
        spoken_wire(
            "<Interval> @from <TemporalName> @hour 9 @minute 00 @second 30 @meridiem am </> @to <TemporalName> @hour 10 @meridiem am </> </>"
        ),
        "<Interval> @from <TemporalName> @hour 9 @minute 00 @second 30 </> @to <TemporalName> @hour 10 @meridiem am </> </>"
    );
    // A grammar whose times say their `:00` before a meridiem keeps it.
    let whole_hour = "<Interval> @from <TemporalName> @hour 9 @minute 00 @meridiem am </> @to <TemporalName> @hour 10 @minute 30 @meridiem am </> </>";
    assert_eq!(
        spoken_by(&["word_separator\tspace"], whole_hour),
        "<Interval> @from <TemporalName> @hour 9 @minute 00 </> @to <TemporalName> @hour 10 @minute 30 @meridiem am </> </>"
    );
    // "9 AM-5 PM": differing meridiems are both spoken.
    assert_eq!(
        spoken_wire(
            "<Interval> @from <TemporalName> @hour 9 @meridiem am </> @to <TemporalName> @hour 5 @meridiem pm </> </>"
        ),
        "<Interval> @from <TemporalName> @hour 9 @meridiem am </> @to <TemporalName> @hour 5 @meridiem pm </> </>"
    );
    // `unit_once false` keeps both, like the unit.
    assert_eq!(
        spoken_wire(
            "<Interval> @from <TemporalName> @hour 5 @meridiem pm </> @to <TemporalName> @hour 6 @meridiem pm </> ~unit_once false </>"
        ),
        "<Interval> @from <TemporalName> @hour 5 @meridiem pm </> @to <TemporalName> @hour 6 @meridiem pm </> ~unit_once false </>"
    );
    // A member a lenient read kept does not stop the `:00` leaving with the
    // meridiem, and stays.
    let lenient = from_quark(
    &"<Interval> @from <TemporalName> @hour 9 @minute 00 @meridiem am @kept yes </> @to <TemporalName> @hour 10 @minute 30 @meridiem am </> </>"
      .parse()
      .unwrap(),
    Strictness::Lenient,
  )
  .unwrap();
    let tables =
        crate::testing::toy_grammar::tables("linearizer_table\tmeridiem_unsaid\tminute:00\n");
    assert_eq!(
        to_quark(&spoken_form(&lenient, Linearization::of(&tables))).to_string(),
        "<Interval> @from <TemporalName> @hour 9 @kept yes </> @to <TemporalName> @hour 10 @minute 30 @meridiem am </> </>"
    );
}

/// An abbreviated IndexVector end with no components is left as it is.
#[test]
fn an_abbreviated_end_without_components_is_left_as_it_is() {
    use night_heron_structure::node::IndexVector;
    let mut node = node(
        "<Interval> @from <IndexVector> @scheme chapter_verse @separator colon @component 12 </> @to <IndexVector> @scheme chapter_verse @separator colon @component 2 </> @end_abbreviated true </>",
    );
    let Core::Interval(interval) = &mut node.core else {
        unreachable!()
    };
    for end in [&mut interval.from, &mut interval.to] {
        if let Core::IndexVector(IndexVector { components, .. }) = &mut end.core {
            components.clear();
        }
    }
    let tables = crate::testing::toy_grammar::tables("");
    assert_eq!(spoken_form(&node, Linearization::of(&tables)), node);
}

#[test]
fn a_shared_meridiem_said_first_is_said_on_the_start() {
    // ja "9:00am-11:00am" "ごぜんくじからじゅういちじ": the start keeps it,
    // and its `:00`.
    let spoken = |text: &str| spoken_by(&["meridiem_once\tfirst"], text);
    assert_eq!(
        spoken(
            "<Interval> @from <TemporalName> @hour 9 @minute 00 @meridiem am </> @to <TemporalName> @hour 11 @minute 00 @meridiem am </> </>"
        ),
        "<Interval> @from <TemporalName> @hour 9 @minute 00 @meridiem am </> @to <TemporalName> @hour 11 @minute 00 </> </>"
    );
    // A meridiem the start does not share stays where it is written.
    assert_eq!(
        spoken(
            "<Interval> @from <TemporalName> @hour 9 </> @to <TemporalName> @hour 11 @meridiem am </> </>"
        ),
        "<Interval> @from <TemporalName> @hour 9 </> @to <TemporalName> @hour 11 @meridiem am </> </>"
    );
}

#[test]
fn the_transformation_reaches_nested_intervals() {
    let wire = "<Sequence> @item <Text> @words open </> @item <Interval> @from <TemporalName> @hour 5 @meridiem pm </> @to <TemporalName> @hour 6 @meridiem pm </> </> </>";
    assert_eq!(
        spoken_wire(wire),
        "<Sequence> @item <Text> @words open </> @item <Interval> @from <TemporalName> @hour 5 </> @to <TemporalName> @hour 6 @meridiem pm </> </> </>"
    );
}
