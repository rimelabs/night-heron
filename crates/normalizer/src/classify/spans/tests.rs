use super::*;
use crate::classify::candidates::{Drawn, Unread, mark_roles, marked_items};
use crate::classify::tests::{merged, node};
use crate::classify::*;
use night_heron_structure::catalogue::Catalogues;

/// [`hints_disagree`] over two nodes' hints, under `catalogues`.
fn disagree_under(catalogues: &Catalogues, left: &Node, right: &Node) -> bool {
    hints_disagree(
        &rival_hints(left, catalogues),
        &rival_hints(right, catalogues),
    )
}

/// [`hints_disagree`] over two nodes' hints, with no table.
fn wordings_disagree(left: &Node, right: &Node) -> bool {
    disagree_under(&Catalogues::empty(), left, right)
}

const SCORE_AND: &str = "<DistributivePair> @role score @part <Quantity> @integer 3 </> @part <Quantity> @integer 2 </> ~connector and </>";
const SCORE_TO: &str = "<DistributivePair> @role score @part <Quantity> @integer 3 </> @part <Quantity> @integer 2 </> ~connector to </>";
const SCORE_BARE: &str = "<DistributivePair> @role score @part <Quantity> @integer 3 </> @part <Quantity> @integer 2 </> </>";
const SCORE_FREE: &str = "<DistributivePair> @role score @part <Quantity> @integer 3 </> @part <Quantity> @integer 2 </> ~connector and ~connector to </>";

/// Two marked variants disagreeing on one attribute: the node merged
/// into (the cheaper candidate; `Transducer::n_best` is best-first)
/// keeps its wording; the values are never unioned into a
/// cross-candidate `Free`.
#[test]
fn a_disagreeing_wording_keeps_the_cheaper_variants_value() {
    assert_eq!(merged(SCORE_AND, SCORE_TO), SCORE_AND);
    // Both ways: arrival order decides, which is why the n_best contract
    // (and the grammar's export tie lint for equal weights) matters.
    assert_eq!(merged(SCORE_TO, SCORE_AND), SCORE_TO);
}

/// A merged candidate keeps the roles the classifier gave its marks,
/// which the wire does not carry: `F-16's` keeps its apostrophe a word's.
#[test]
fn a_merged_wording_keeps_its_marks_roles() {
    let possessive = |wording: &str| {
        mark_roles(
            node(&format!(
                "<Sequence> @item <Identifier> @scheme model @separator none @segment F @separator hyphen @segment 16 {wording} </> @item <Text> @symbol ' </> @item <Text> @words s </> </>"
            )),
            &[(1, MarkRole::Apostrophe)],
        )
    };
    let mut into = possessive("~grouping whole_number");
    merge_wording(&mut into, &possessive("~letter_pronunciation spelled")).unwrap();
    assert_eq!(marked_items(&into), [(1, MarkRole::Apostrophe)]);
}

const CODE_EN: &str = "<Identifier> @scheme unknown @separator none @segment A3 ~language en </>";
const CODE_JA: &str = "<Identifier> @scheme unknown @separator none @segment A3 ~language ja </>";

/// Variants giving the `language` hint different values are rivals, not
/// one candidate: `~language en` and `~language ja` read `A3` as
/// `A スリー` and `A さん`. Variants that differ in another hint, or only
/// add one, merge.
#[test]
fn variants_disagreeing_on_the_language_are_rivals() {
    assert!(wordings_disagree(&node(CODE_EN), &node(CODE_JA)));
    assert!(!wordings_disagree(&node(CODE_EN), &node(CODE_EN)));
    assert!(!wordings_disagree(&node(SCORE_AND), &node(SCORE_TO)));
    assert!(!wordings_disagree(&node(SCORE_BARE), &node(SCORE_FREE)));
    // The hint on a node inside a region's Sequence counts the same.
    let in_sequence = |code: &str| {
        node(&format!(
            "<Sequence> @item <Text> @words 型は </> @item {code} </>"
        ))
    };
    assert!(wordings_disagree(
        &in_sequence(CODE_EN),
        &in_sequence(CODE_JA)
    ));
    assert!(!wordings_disagree(
        &in_sequence(SCORE_AND),
        &in_sequence(SCORE_TO)
    ));
}

const WATTS: &str = "<Quantity> @integer 60 @unit watt @unit_written W </>";
const WATT: &str = "<Quantity> @integer 60 @unit watt @unit_written W ~number singular ~agreement_provenance context </>";

/// A unit said in the singular before a noun and the plain unit merge,
/// but stay rivals where [`RIVAL_ATTRIBUTE_TABLE`] lists `number`;
/// the attributes it does not list still merge.
#[test]
fn variants_disagreeing_on_a_rival_attribute_are_rivals() {
    assert!(!wordings_disagree(&node(WATTS), &node(WATT)));
    let mut tables = Catalogues::empty();
    tables.insert(RIVAL_ATTRIBUTE_TABLE, "number", "attribute");
    assert!(disagree_under(&tables, &node(WATTS), &node(WATT)));
    assert!(disagree_under(&tables, &node(WATT), &node(WATTS)));
    assert!(!disagree_under(&tables, &node(WATT), &node(WATT)));
    assert!(!disagree_under(&tables, &node(SCORE_AND), &node(SCORE_TO)));
}

/// A name the winner lacks is imported whole: a grammar-emitted repeated
/// ATTR (`Free`, the schema's own encoding) survives the merge intact,
/// and a single value comes across as `Prefer`.
#[test]
fn a_missing_name_is_imported_with_its_shape_intact() {
    assert_eq!(merged(SCORE_BARE, SCORE_FREE), SCORE_FREE);
    assert_eq!(merged(SCORE_BARE, SCORE_TO), SCORE_TO);
    // And a winner's own deliberate Free is never clobbered.
    assert_eq!(merged(SCORE_FREE, SCORE_AND), SCORE_FREE);
}

/// Distinct names union (the toy corpus's grouping-hint merge).
#[test]
fn distinct_attribute_names_union() {
    assert_eq!(
        merged(
            "<Quantity> @integer 1500 @unit curr-usd @unit_written $ ~grouping hundreds </>",
            "<Quantity> @integer 1500 @unit curr-usd @unit_written $ ~zero_word oh </>"
        ),
        "<Quantity> @integer 1500 @unit curr-usd @unit_written $ ~grouping hundreds ~zero_word oh </>"
    );
}

/// Under `strict_candidates` only a grammar defect fails the sentence: a
/// candidate a runtime rule refuses ([`Refusal::CrossesRegion`]) is removed
/// with a diagnostic, as it is at runtime, and a candidate that does not marshal
/// still fails.
#[test]
fn strict_candidates_fails_only_on_a_grammar_defect() {
    let mut grammar = crate::testing::toy_grammar::fake_grammar();
    grammar.config.strict_candidates = true;
    let inches = "<Quantity> @integer 47 @unit inch @unit_written \" </>";
    let drawn = |node: Result<Node, Unread>| Drawn {
        weight: 0.0,
        rank: 2,
        rendering: inches.to_string(),
        node,
        violations: Vec::new(),
        rows: Some(Vec::new()),
    };
    let refusal = Refusal::CrossesRegion;
    let (candidates, diagnostics) =
        span_candidates(&grammar, vec![drawn(Err(Unread::Refused(refusal)))])
            .unwrap_or_else(|error| panic!("{}: {error}", refusal.name()));
    assert!(candidates.is_empty());
    assert!(matches!(
      diagnostics.as_slice(),
      [SpanDiagnostic::Refused { refusal: refused, .. }]
        if *refused == refusal
    ));
    assert!(matches!(
        span_candidates(&grammar, vec![drawn(Err(Unread::Schema("no type".into())))]),
        Err(Error::InvalidCandidate { .. })
    ));
}
