//! The regions of a sentence: the spans of every path's nodes merged by
//! overlap and closed over the words and marks they cut, then a symbol
//! said on its own split off a region's edge.

use super::paths::{ParsedPath, ParsedToken, TokenKind};
use night_heron_structure::envelope::*;

/// Merge overlapping ranges.
fn merge_ranges(mut ranges: Vec<CodepointRange>) -> Vec<CodepointRange> {
    ranges.sort();
    let mut merged: Vec<CodepointRange> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if last.overlaps(&range) => *last = last.union(&range),
            _ => merged.push(range),
        }
    }
    merged
}

/// Regions: node spans merged by overlap, then widened over any word or
/// mark of any path that overlaps them, until stable. A directive, whether
/// a path's own or one `bypassed` the classifier (its characters masked to
/// spaces), never overlaps a region.
pub(super) fn close_regions(
    paths: &[ParsedPath],
    bypassed: &[CodepointRange],
) -> Result<Vec<CodepointRange>, String> {
    let node_ranges: Vec<CodepointRange> = paths
        .iter()
        .flat_map(|path| &path.tokens)
        .filter(|token| matches!(token.kind, TokenKind::Node(_)) && !token.range.is_empty())
        .map(|token| token.range)
        .collect();
    let mut regions = merge_ranges(node_ranges);
    loop {
        let mut changed = false;
        let mut widened = regions.clone();
        for token in paths.iter().flat_map(|path| &path.tokens) {
            if token.range.is_empty() {
                continue;
            }
            for region in widened.iter_mut() {
                if region.overlaps(&token.range)
                    && !(region.start <= token.range.start && token.range.end <= region.end)
                {
                    if matches!(token.kind, TokenKind::Directive(..)) {
                        return Err(format!(
                            "a directive at {:?} overlaps an analyzed region",
                            token.range
                        ));
                    }
                    *region = region.union(&token.range);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
        regions = merge_ranges(widened);
    }
    // A directive never lies inside a region either.
    for token in paths.iter().flat_map(|path| &path.tokens) {
        if matches!(token.kind, TokenKind::Directive(..))
            && regions.iter().any(|region| region.overlaps(&token.range))
        {
            return Err(format!(
                "a directive at {:?} lies inside an analyzed region",
                token.range
            ));
        }
    }
    if let Some(range) = bypassed
        .iter()
        .find(|range| regions.iter().any(|region| region.overlaps(range)))
    {
        return Err(format!(
            "a directive at {range:?} lies inside an analyzed region"
        ));
    }
    Ok(regions)
}

/// A reading-bearing symbol node: `Text{symbol, reading}`, a written mark
/// the grammar chose to read (`+` "plus", `++` "plus plus").
fn is_reading_symbol(token: &ParsedToken) -> bool {
    match &token.kind {
        TokenKind::Node(node) => {
            node.type_name == "Text"
                && node.fields("symbol").next().is_some()
                && node.fields("reading").next().is_some()
        }
        _ => false,
    }
}

/// `regions`, each whose one-best structures stand glued to one another from
/// end to end cut behind a symbol said on its own that opens it and before
/// one that closes it (`+1 202-555-0134`, `<40`, `100+`): such a symbol
/// attaches to the structure beside it as a mark does, in a region of its
/// own. A region of symbols alone stays whole. A rival whose structure
/// crosses the cut (`+1` one signed count) offers neither side its reading
/// ([`region_candidate`]).
pub(super) fn split_edge_symbols(
    best: &ParsedPath,
    regions: Vec<CodepointRange>,
) -> Vec<CodepointRange> {
    let mut split = Vec::with_capacity(regions.len());
    for region in regions {
        let inside = tokens_inside(best, region);
        let mut at = region.start;
        let tiled = inside.iter().all(|token| {
            let glued = token.range.start == at;
            at = token.range.end;
            glued && matches!(token.kind, TokenKind::Node(_))
        });
        let structure = |token: &&ParsedToken| !token.range.is_empty() && !is_reading_symbol(token);
        let structures = inside.iter().any(structure);
        if !(tiled && at == region.end && structures) {
            split.push(region);
            continue;
        }
        let edge = |token: Option<&&ParsedToken>| {
            token
                .filter(|token| is_reading_symbol(token))
                .map(|token| token.range)
        };
        let (opening, closing) = (edge(inside.first()), edge(inside.last()));
        let start = opening.map_or(region.start, |symbol| symbol.end);
        let end = closing.map_or(region.end, |symbol| symbol.start);
        split.extend(opening);
        split.push(CodepointRange::new(start, end));
        split.extend(closing);
    }
    split
}

/// The tokens of `path` inside `region`, but the empty ones that read no
/// node.
pub(super) fn tokens_inside(path: &ParsedPath, region: CodepointRange) -> Vec<&ParsedToken> {
    path.tokens
        .iter()
        .filter(|token| region.start <= token.range.start && token.range.end <= region.end)
        .filter(|token| !token.range.is_empty() || matches!(token.kind, TokenKind::Node(_)))
        .collect()
}

#[cfg(test)]
mod tests;
