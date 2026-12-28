//! Unit distribution end
//! to end through the fake grammar's verbalizer: the grammar-style wire
//! (shared unit/magnitude on the node, an abbreviated end as written, a
//! consumed intro, meridiem on both endpoints) is marshalled, transformed
//! to its spoken form (`night_heron_normalizer::distribution`), factored by
//! `to_quark`, ordered by the `ORDER` table and spoken by the fake
//! verbalizer FST, the same path the real FARs take.

use night_heron_normalizer::structure::marshal::{Strictness, from_quark, to_quark};
use night_heron_normalizer::structure::node::Node;
use night_heron_normalizer::testing::toy_grammar::fake_grammar;
use night_heron_normalizer::verbalizer::speak::verbalize;

fn node(text: &str) -> Node {
    from_quark(&text.parse().unwrap(), Strictness::Strict).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn spoken(text: &str) -> String {
    let grammar = fake_grammar();
    verbalize(grammar.verbalizer(), &node(text)).unwrap_or_else(|e| panic!("{text}: {e:?}"))
}

#[test]
fn a_shared_unit_is_distributed_and_said_once() {
    // "50-75 km": the grammar emits the unit once on the node.
    assert_eq!(
        spoken(
            "<Interval> @from <Quantity> @integer 50 </> @to <Quantity> @integer 75 </> @unit kilometer @unit_written km </>"
        ),
        "fifty to seventy-five kilometers"
    );
    // "$50-$75": the grammar emits the currency on both endpoints;
    // factoring says it once.
    assert_eq!(
        spoken(
            "<Interval> @from <Quantity> @integer 50 @unit curr-usd @unit_written $ </> @to <Quantity> @integer 75 @unit curr-usd @unit_written $ </> </>"
        ),
        "fifty to seventy-five dollars"
    );
    // `unit_once false` keeps the unit on both ends.
    assert_eq!(
        spoken(
            "<Interval> @from <Quantity> @integer 50 @unit curr-usd @unit_written $ </> @to <Quantity> @integer 75 @unit curr-usd @unit_written $ </> ~unit_once false </>"
        ),
        "fifty dollars to seventy-five dollars"
    );
    // "$50-60M": currency and magnitude distributed, each said once.
    assert_eq!(
        spoken(
            "<Interval> @from <Quantity> @integer 50 </> @to <Quantity> @integer 60 </> @unit curr-usd @unit_written $ @magnitude 6 @magnitude_written M </>"
        ),
        "fifty to sixty million dollars"
    );
}

#[test]
fn an_intro_is_consumed_and_selects_the_wording() {
    // "between 14-34": intro consumed, connector "and".
    assert_eq!(
        spoken(
            "<Interval> @from <Quantity> @integer 14 </> @to <Quantity> @integer 34 </> @intro between </>"
        ),
        "between fourteen and thirty-four"
    );
    // "from 13-50 m/s": intro consumed, connector "to", unit once.
    assert_eq!(
        spoken(
            "<Interval> @from <Quantity> @integer 13 </> @to <Quantity> @integer 50 </> @intro from @unit meter @per_unit second @unit_written m/s </>"
        ),
        "from thirteen to fifty meters per second"
    );
}

#[test]
fn an_abbreviated_end_reads_as_written() {
    // "1968-69": the structure stores the completed 1969 (the wire
    // rendering keeps it), the spoken form reads the written pair.
    let wire = "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 69 </> @end_abbreviated true </>";
    assert_eq!(
        to_quark(&node(wire)).to_string(),
        "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 1969 </> @end_abbreviated true </>"
    );
    assert_eq!(spoken(wire), "nineteen sixty-eight to sixty-nine");
    // "(2002-06)": the four-digit-year site admits the zero-led widened
    // pair; the structure stores the completed 2006, the spoken form reads
    // the written "oh six" (never the readerless one-digit "6").
    let tenure = "<Interval> @from <TemporalName> @year 2002 </> @to <TemporalName> @year 06 </> @end_abbreviated true </>";
    assert_eq!(
        to_quark(&node(tenure)).to_string(),
        "<Interval> @from <TemporalName> @year 2002 </> @to <TemporalName> @year 2006 </> @end_abbreviated true </>"
    );
    assert_eq!(spoken(tenure), "twenty oh two to oh six");
    // The Quantity site still refuses zero-widening: pages "108-9" read
    // "nine", never "oh nine".
    assert_eq!(
        spoken(
            "<Interval> @from <Quantity> @integer 108 </> @to <Quantity> @integer 9 </> @end_abbreviated true </>"
        ),
        "one hundred eight to nine"
    );
    // "1914-1918", written in full: no flag, both years in full.
    assert_eq!(
        spoken(
            "<Interval> @from <TemporalName> @year 1914 </> @to <TemporalName> @year 1918 </> </>"
        ),
        "nineteen fourteen to nineteen eighteen"
    );
}

#[test]
fn a_shared_meridiem_is_said_once() {
    // "5-6 PM": meridiem on both endpoints, spoken once.
    assert_eq!(
        spoken(
            "<Interval> @from <TemporalName> @hour 5 @meridiem pm </> @to <TemporalName> @hour 6 @meridiem pm </> </>"
        ),
        "five to six P-M"
    );
    // "9 AM-5 PM": differing meridiems are both spoken.
    assert_eq!(
        spoken(
            "<Interval> @from <TemporalName> @hour 9 @meridiem am </> @to <TemporalName> @hour 5 @meridiem pm </> </>"
        ),
        "nine A-M to five P-M"
    );
}

#[test]
fn a_pair_unit_is_distributed_and_said_once() {
    // "20x30 ft": the shared unit distributes into both parts and is
    // said once at the end.
    assert_eq!(
        spoken(
            "<DistributivePair> @role dimensions @part <Quantity> @integer 20 </> @part <Quantity> @integer 30 </> @unit foot @unit_written ft </>"
        ),
        "twenty by thirty feet"
    );
}

#[test]
fn a_lone_denominator_has_no_reading_rather_than_a_bare_number() {
    // "6/day" and "6-8/day": the fake verbalizer has no reader for a count
    // per a unit, so it must fail rather than say "six" and drop "per day".
    let grammar = fake_grammar();
    for text in [
        "<Quantity> @integer 6 @per_unit day @unit_written /day </>",
        "<Interval> @from <Quantity> @integer 6 </> @to <Quantity> @integer 8 </> @per_unit day @unit_written /day </>",
    ] {
        assert!(
            verbalize(grammar.verbalizer(), &node(text)).is_err(),
            "{text}"
        );
    }
}
