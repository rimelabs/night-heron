use super::split_edge_symbols;
use crate::classify::candidates::region_candidate;
use crate::classify::paths::TokenKind;
use crate::classify::tests::{best_path, node_kind, parsed, ranges, symbol_kind};
use crate::classify::*;
use night_heron_quark as quark;

// ------------------------------------ the glued-symbol region split

/// A one-best symbol said on its own and glued to one node over a bridged
/// region splits back into two regions, and each region's candidate is then
/// the bare item, never a Sequence.
#[test]
fn a_glued_reading_symbol_splits_off_its_own_region() {
    let best = best_path(vec![
        parsed(TokenKind::Word("Text".into()), 0, 4),
        parsed(symbol_kind("+", "plus"), 5, 6),
        parsed(node_kind("Identifier"), 6, 20),
        parsed(TokenKind::Word("to".into()), 21, 23),
    ]);
    // A rival's `+1` sign node bridged 5-6 and 6-20 into one region.
    let split = split_edge_symbols(&best, ranges(&[(5, 20)]));
    assert_eq!(split, ranges(&[(5, 6), (6, 20)]));
    let symbol = region_candidate(&best, split[0], &|_| None).unwrap().0;
    assert_eq!(symbol.type_name, "Text");
    let node = region_candidate(&best, split[1], &|_| None).unwrap().0;
    assert_eq!(node.type_name, "Identifier");
    // The mirrored orientation (node then glued symbol) splits too.
    let mirrored = best_path(vec![
        parsed(node_kind("Quantity"), 0, 2),
        parsed(symbol_kind("+", "plus"), 2, 3),
    ]);
    assert_eq!(
        split_edge_symbols(&mirrored, ranges(&[(0, 3)])),
        ranges(&[(0, 2), (2, 3)])
    );
}

/// A rival whose node crosses the split edge is refused on either side
/// ([`Refusal::CrossesRegion`]): `+1 480 439` read as one signed count would leave only
/// the year `6115` inside the telephone's region.
#[test]
fn a_rival_across_the_split_offers_no_candidate() {
    let best = best_path(vec![
        parsed(symbol_kind("+", "plus"), 5, 6),
        parsed(node_kind("Identifier"), 6, 20),
    ]);
    let split = split_edge_symbols(&best, ranges(&[(5, 20)]));
    assert_eq!(split, ranges(&[(5, 6), (6, 20)]));
    let rival = best_path(vec![
        parsed(node_kind("Quantity"), 5, 15),
        parsed(node_kind("TemporalName"), 16, 20),
    ]);
    for region in [split[0], split[1]] {
        let refused = region_candidate(&rival, region, &|_| None).and_then(|(_, r, _)| r);
        assert_eq!(refused, Some(Refusal::CrossesRegion));
    }
    // A rival that keeps the edge still offers its own reading.
    let aligned = best_path(vec![
        parsed(symbol_kind("+", "plus"), 5, 6),
        parsed(node_kind("Quantity"), 6, 15),
        parsed(node_kind("TemporalName"), 16, 20),
    ]);
    let candidate = region_candidate(&aligned, split[1], &|_| None).unwrap().0;
    assert_eq!(candidate.type_name, "Sequence");
}

/// The symbol's glued neighbor is a word token, not a node: no split
/// (and a single-token region never wraps, the B45 guard).
#[test]
fn a_word_neighbor_does_not_split() {
    let best = best_path(vec![
        parsed(TokenKind::Word("C".into()), 0, 1),
        parsed(symbol_kind("++", "plus plus"), 1, 3),
    ]);
    assert_eq!(
        split_edge_symbols(&best, ranges(&[(0, 3)])),
        ranges(&[(0, 3)])
    );
    let single = region_candidate(&best, CodepointRange::new(1, 3), &|_| None)
        .unwrap()
        .0;
    assert_eq!(single.type_name, "Text");
}

/// A plain mark glued to a node is not a reading-bearing symbol node:
/// no split.
#[test]
fn a_mark_neighbor_does_not_split() {
    let best = best_path(vec![
        parsed(TokenKind::Mark("(".into()), 0, 1),
        parsed(node_kind("TemporalName"), 1, 5),
    ]);
    assert_eq!(
        split_edge_symbols(&best, ranges(&[(0, 5)])),
        ranges(&[(0, 5)])
    );
}

/// A symbol that opens or closes a region of several glued structures splits
/// off as it does beside one, the structures between in one region; a symbol
/// between two structures splits nothing.
#[test]
fn a_symbol_at_the_edge_of_glued_structures_splits_off() {
    let best = best_path(vec![
        parsed(symbol_kind("<", "less_than"), 0, 1),
        parsed(node_kind("Quantity"), 1, 3),
        parsed(node_kind("Identifier"), 3, 6),
        parsed(symbol_kind("+", "plus"), 6, 7),
    ]);
    let regions = split_edge_symbols(&best, ranges(&[(0, 7)]));
    assert_eq!(regions, ranges(&[(0, 1), (1, 6), (6, 7)]));
    let candidate = region_candidate(&best, regions[1], &|_| None).unwrap().0;
    assert_eq!(candidate.type_name, "Sequence");
    assert_eq!(candidate.fields("item").count(), 2);
    let between = best_path(vec![
        parsed(node_kind("Quantity"), 0, 2),
        parsed(symbol_kind("+", "plus"), 2, 3),
        parsed(node_kind("Quantity"), 3, 5),
    ]);
    assert_eq!(
        split_edge_symbols(&between, ranges(&[(0, 5)])),
        ranges(&[(0, 5)])
    );
}

/// No split where the one-best's pieces leave part of the region uncovered or
/// a gap between them, or where no structure stands beside the symbol.
#[test]
fn the_split_requires_a_symbol_glued_to_a_structure() {
    // The region is wider than the pair (a rival widened it further).
    let widened = best_path(vec![
        parsed(symbol_kind("+", "plus"), 5, 6),
        parsed(node_kind("Identifier"), 6, 20),
    ]);
    assert_eq!(
        split_edge_symbols(&widened, ranges(&[(4, 20)])),
        ranges(&[(4, 20)])
    );
    // Not glued: a gap between the two tokens.
    let gapped = best_path(vec![
        parsed(symbol_kind("+", "plus"), 5, 6),
        parsed(node_kind("Identifier"), 7, 20),
    ]);
    assert_eq!(
        split_edge_symbols(&gapped, ranges(&[(5, 20)])),
        ranges(&[(5, 20)])
    );
    // Two glued symbols, no structure.
    let symbols = best_path(vec![
        parsed(symbol_kind("+", "plus"), 0, 1),
        parsed(symbol_kind("-", "minus"), 1, 2),
    ]);
    assert_eq!(
        split_edge_symbols(&symbols, ranges(&[(0, 2)])),
        ranges(&[(0, 2)])
    );
    // A symbol node without a reading attaches nothing (not the shape).
    let unread = best_path(vec![
        parsed(
            TokenKind::Node(quark::Node::new("Text").field("symbol", "+")),
            5,
            6,
        ),
        parsed(node_kind("Identifier"), 6, 20),
    ]);
    assert_eq!(
        split_edge_symbols(&unread, ranges(&[(5, 20)])),
        ranges(&[(5, 20)])
    );
}
