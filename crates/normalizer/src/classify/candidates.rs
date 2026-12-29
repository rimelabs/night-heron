//! The candidates a region draws: each admitted path's reading of it,
//! marshalled, and checked against the structural rules.

use super::paths::{ParsedPath, ParsedToken, TokenKind};
use super::refusal;
use super::refusal::{Readings, Refusal, refuse};
use super::regions::tokens_inside;
use super::search::Judged;
use crate::grammar::Grammar;
use ::night_heron_quark as quark;
use night_heron_structure::InvariantViolation;
use night_heron_structure::envelope::*;
use night_heron_structure::marshal::from_quark;
use night_heron_structure::node::{Core, Node};

/// The paths a region draws from: each path the sentence keeps (`kept`)
/// that the region's own judgement admits (`admitted`), then each admitted
/// one the sentence dropped, all shifted by one offset after the heaviest
/// kept path, so that the gaps between them stay.
pub(super) fn region_paths<'p>(
    kept: &'p [ParsedPath],
    admitted: &[&ParsedPath],
) -> (Vec<&'p ParsedPath>, Vec<ParsedPath>) {
    let is_kept = |path: &ParsedPath| kept.iter().any(|other| other.rank == path.rank);
    let drawn = kept
        .iter()
        .filter(|path| admitted.iter().any(|other| other.rank == path.rank))
        .collect();
    let heaviest = kept
        .iter()
        .map(|path| path.weight)
        .fold(f64::NEG_INFINITY, f64::max);
    let dropped: Vec<&&ParsedPath> = admitted.iter().filter(|path| !is_kept(path)).collect();
    let lightest = dropped
        .iter()
        .map(|path| path.weight)
        .fold(f64::INFINITY, f64::min);
    let shift = (heaviest + 1.0 - lightest).max(0.0);
    let below = dropped
        .into_iter()
        .map(|path| ParsedPath {
            weight: path.weight + shift,
            ..(*path).clone()
        })
        .collect();
    (drawn, below)
}

/// The readings `region` draws: those of the sentence's paths (`judged`)
/// and, ranked after every path the sentence keeps, those of the other
/// paths `listed` that read nothing refused (`read`, by path) and lose
/// nothing the first listing said inside the region; then each reading
/// refused inside the region, named by its refusal alone.
pub(super) fn draw_region(
    grammar: &Grammar,
    region: CodepointRange,
    judged: &Judged,
    listed: &[ParsedPath],
    read: &[refusal::Shape],
    roles: &dyn Fn(usize) -> Option<MarkRole>,
) -> Vec<Drawn> {
    let within = |at: usize| region.start <= at && at < region.end;
    // A path that loses what the first listing said inside the region offers
    // it no reading, and no other reading is judged against it.
    let mut admitted: Readings<&ParsedPath> = listed.iter().collect();
    let mut removed = refuse(&mut admitted, |_, path| {
        let rank = (path.rank as usize).checked_sub(judged.sentence_paths)?;
        let mut lost = judged.lost_at.get(rank)?.iter();
        lost.find(|(_, at)| within(*at))
            .map(|(refusal, _)| *refusal)
    });
    let read_here: Vec<&refusal::Shape> = read
        .iter()
        .zip(listed)
        .filter(|(_, path)| admitted.iter().any(|other| other.rank == path.rank))
        .map(|(shape, _)| shape)
        .collect();
    removed.extend(refusal::refuse_improved_on(
        &mut admitted,
        &read_here,
        within,
    ));
    let (admitted_kept, below) = region_paths(&judged.paths, &admitted);
    let mut drawn = draw(
        grammar,
        region,
        admitted_kept.into_iter().chain(&below),
        roles,
    );
    // A reading refused inside the region is never marshalled or checked.
    for (path, refusal) in &removed {
        if let Some((wire, ..)) = region_candidate(path, region, roles) {
            drawn.push(Drawn {
                weight: path.weight,
                rank: path.rank,
                rendering: wire.to_string(),
                node: Err(Unread::Refused(*refusal)),
                violations: Vec::new(),
                rows: Some(Vec::new()),
            });
        }
    }
    drawn
}

/// The rows behind `path`'s reading of `region`
/// (`CandidateSource::rows`): those of its markers read in a token inside
/// the region, each with the times its markers add it less the times they
/// take it off, where that is not 0; `None` where the path's rows are not
/// known.
fn region_rows(
    path: &ParsedPath,
    region: CodepointRange,
    symbols: &quark::SymbolTable,
) -> Option<Vec<(String, i32)>> {
    let mut counts: std::collections::BTreeMap<&str, i32> = std::collections::BTreeMap::new();
    for (range, label) in path.rows.as_ref()? {
        if region.start <= range.start
            && range.end <= region.end
            && let Some((row, sign)) = symbols.row(*label)
        {
            *counts.entry(row).or_default() += sign.count();
        }
    }
    Some(
        counts
            .into_iter()
            .filter(|(_, count)| *count != 0)
            .map(|(row, count)| (row.to_string(), count))
            .collect(),
    )
}

/// One path's candidate for a region: its node, or a `Sequence` of its
/// pieces; `None` when the path has no token there. Where one of its tokens
/// crosses the region's edge the pieces it reads there are refused
/// ([`Refusal::CrossesRegion`]): [`split_edge_symbols`] cuts regions by the
/// one-best path alone, and the pieces of a rival inside the cut would read
/// only part of the region's text.
///
/// Also gives each item of the reading that is a mark the classifier
/// decided something of (`roles`, by code point: a stop that may end the
/// sentence, a paired quotation mark, a word's apostrophe), with its
/// [`MarkRole`], which [`mark_roles`] gives it.
type RegionCandidate = (quark::Node, Option<Refusal>, Vec<(usize, MarkRole)>);

pub(super) fn region_candidate(
    path: &ParsedPath,
    region: CodepointRange,
    roles: &dyn Fn(usize) -> Option<MarkRole>,
) -> Option<RegionCandidate> {
    let crossing: Vec<&ParsedToken> = path
        .tokens
        .iter()
        .filter(|token| token.range.overlaps(&region))
        .collect();
    if crossing
        .iter()
        .any(|token| token.range.start < region.start || region.end < token.range.end)
    {
        return Some((
            sequence_of(&crossing),
            Some(Refusal::CrossesRegion),
            Vec::new(),
        ));
    }
    let inside = tokens_inside(path, region);
    let marked = inside
        .iter()
        .enumerate()
        .filter(|(_, token)| matches!(token.kind, TokenKind::Mark(_)))
        .filter_map(|(at, token)| Some((at, roles(token.range.start)?)))
        .collect();
    match inside.as_slice() {
        [] => None,
        // A single-token region never wraps in a Sequence (the region-closure
        // rule; a one-item Sequence would also fail B45): the candidate is the
        // item itself.
        [single] => Some((item_node(single), None, marked)),
        _ => Some((sequence_of(&inside), None, marked)),
    }
}

/// `node`, a reading [`region_candidate`] drew, with the [`MarkRole`] of
/// each of its `marked` items: the classifier's decision, which the
/// verbalizer reads and the rendering never shows.
pub(super) fn mark_roles(mut node: Node, marked: &[(usize, MarkRole)]) -> Node {
    match &mut node.core {
        Core::Sequence(sequence) => {
            for &(at, role) in marked {
                if let Some(Core::Text(text)) =
                    sequence.items.get_mut(at).map(|item| &mut item.core)
                {
                    text.role = Some(role);
                }
            }
        }
        Core::Text(text) => {
            if let [(0, role)] = marked {
                text.role = Some(*role);
            }
        }
        _ => {}
    }
    node
}

/// The [`MarkRole`] of each item of `node` that has one, as [`mark_roles`]
/// gives them.
pub(super) fn marked_items(node: &Node) -> Vec<(usize, MarkRole)> {
    let role = |node: &Node| match &node.core {
        Core::Text(text) => text.role,
        _ => None,
    };
    match &node.core {
        Core::Sequence(sequence) => sequence
            .items
            .iter()
            .enumerate()
            .filter_map(|(at, item)| Some((at, role(item)?)))
            .collect(),
        _ => role(node).map(|role| (0, role)).into_iter().collect(),
    }
}

/// One token as a candidate node.
fn item_node(token: &ParsedToken) -> quark::Node {
    match &token.kind {
        TokenKind::Node(node) => node.clone(),
        TokenKind::Word(text) | TokenKind::Directive(text, _) => {
            quark::Node::new("Text").field("words", text.as_bytes())
        }
        TokenKind::Mark(text) => quark::Node::new("Text").field("symbol", text.as_bytes()),
    }
}

fn sequence_of(tokens: &[&ParsedToken]) -> quark::Node {
    let mut sequence = quark::Node::new("Sequence");
    for token in tokens {
        sequence = sequence.child("item", item_node(token));
    }
    sequence
}

/// One path's candidate for a region, marshalled, with the rules it breaks.
pub(super) struct Drawn {
    /// The path's total weight.
    pub(super) weight: f64,
    /// The path's sentence-level n-best rank.
    pub(super) rank: u32,
    /// The candidate's wire rendering.
    pub(super) rendering: String,
    /// The typed candidate, or why it has none.
    pub(super) node: Result<Node, Unread>,
    /// The structural rules it breaks, once checked.
    pub(super) violations: Vec<InvariantViolation>,
    /// The rows behind it ([`region_rows`]).
    pub(super) rows: Option<Vec<(String, i32)>>,
}

/// Why a drawn candidate has no typed structure.
#[derive(Debug)]
pub(super) enum Unread {
    /// A rule refuses it before it is marshalled ([`Refusal::CrossesRegion`]).
    Refused(Refusal),
    /// It does not marshal, for this reason.
    Schema(String),
}

/// Every path's candidate for a region, in path order, marshalled unless a
/// rule refuses it first.
fn draw<'a>(
    grammar: &Grammar,
    region: CodepointRange,
    paths: impl Iterator<Item = &'a ParsedPath>,
    roles: &dyn Fn(usize) -> Option<MarkRole>,
) -> Vec<Drawn> {
    paths
        .filter_map(|path| {
            let (wire, refused, marked) = region_candidate(path, region, roles)?;
            Some(Drawn {
                weight: path.weight,
                rank: path.rank,
                rendering: wire.to_string(),
                node: match refused {
                    Some(refusal) => Err(Unread::Refused(refusal)),
                    None => from_quark(&wire, grammar.config.strictness)
                        .map(|node| mark_roles(node, &marked))
                        .map_err(|error| Unread::Schema(error.to_string())),
                },
                violations: Vec::new(),
                rows: match &grammar.rows {
                    Some(rows) => region_rows(path, region, &rows.symbols),
                    None => Some(Vec::new()),
                },
            })
        })
        .collect()
}

/// A structure the structural rules checked, with the rules it breaks
/// (none when it is admitted).
pub(super) type Checked = (Node, Vec<InvariantViolation>);

/// Drop every path that reads a structure the structural rules refuse,
/// where another reads none, and say how many read one, dropped or not (a
/// wider search may find a path that reads none): a refused reading neither
/// takes a region's place among its candidates nor stretches the region
/// (`'50/50'`, where `50/50'` is no falling interval of feet). Also gives
/// every structure the paths read with its verdict, which `check_drawn`
/// reuses, a structure `known` holds taking its verdict there, and the
/// paths dropped.
pub(super) fn drop_refused(
    grammar: &Grammar,
    paths: &mut Readings<ParsedPath>,
    known: &[Checked],
) -> (usize, Vec<Checked>, Vec<(ParsedPath, Refusal)>) {
    let mut distinct: Vec<&quark::Node> = Vec::new();
    let mut marshalled = Vec::new();
    let mut at: Vec<Vec<usize>> = Vec::new();
    for path in paths.iter() {
        let mut nodes = Vec::new();
        for token in &path.tokens {
            let TokenKind::Node(node) = &token.kind else {
                continue;
            };
            let index = match distinct.iter().position(|other| *other == node) {
                Some(index) => index,
                None => {
                    distinct.push(node);
                    marshalled.push(from_quark(node, grammar.config.strictness).ok());
                    distinct.len() - 1
                }
            };
            nodes.push(index);
        }
        at.push(nodes);
    }
    let verdict_of = |index: usize| {
        let node = marshalled[index].as_ref()?;
        known
            .iter()
            .find(|(other, _)| other == node)
            .map(|(_, violations)| violations.clone())
    };
    let reused: Vec<Option<Vec<InvariantViolation>>> =
        (0..marshalled.len()).map(verdict_of).collect();
    let checked: Vec<usize> = (0..marshalled.len())
        .filter(|&index| marshalled[index].is_some() && reused[index].is_none())
        .collect();
    let results = night_heron_structure::constraints::check_all_in(
        checked
            .iter()
            .filter_map(|&index| marshalled[index].as_ref()),
        grammar.locale,
        &grammar.backward_eras,
    );
    let mut refused = vec![false; marshalled.len()];
    let mut verdicts = Vec::with_capacity(marshalled.len());
    let fresh = checked.into_iter().zip(
        results
            .into_iter()
            .map(|result| result.err().unwrap_or_default()),
    );
    let known_verdicts = reused
        .into_iter()
        .enumerate()
        .filter_map(|(index, violations)| Some((index, violations?)));
    for (index, violations) in known_verdicts.chain(fresh) {
        refused[index] = !violations.is_empty();
        if let Some(node) = marshalled[index].take() {
            verdicts.push((node, violations));
        }
    }
    let reads_refused: Vec<Option<Refusal>> = at
        .iter()
        .map(|nodes| {
            nodes
                .iter()
                .any(|&index| refused[index])
                .then_some(Refusal::StructuralRule)
        })
        .collect();
    let dropped = reads_refused.iter().flatten().count();
    if dropped == reads_refused.len() {
        return (dropped, verdicts, Vec::new());
    }
    let removed = refuse(paths, |index, _| reads_refused[index]);
    (dropped, verdicts, removed)
}

/// Give every marshalled candidate of the sentence its verdict under the
/// grammar's locale: a candidate `checked` holds takes its verdict there,
/// and the others are checked in one run of the constraint checker, their
/// verdicts added to `checked`.
pub(super) fn check_drawn(
    grammar: &Grammar,
    regions: &mut [Vec<Drawn>],
    checked: &mut Vec<Checked>,
) {
    let mut unchecked = Vec::new();
    // A candidate refused before the check is never checked.
    for drawn in regions.iter_mut().flatten() {
        let Ok(node) = &drawn.node else {
            continue;
        };
        match checked.iter().find(|(known, _)| known == node) {
            Some((_, violations)) => drawn.violations.clone_from(violations),
            None => unchecked.push(drawn),
        }
    }
    let results = night_heron_structure::constraints::check_all_in(
        unchecked
            .iter()
            .filter_map(|drawn| drawn.node.as_ref().ok()),
        grammar.locale,
        &grammar.backward_eras,
    );
    for (drawn, result) in unchecked.into_iter().zip(results) {
        drawn.violations = result.err().unwrap_or_default();
        if let Ok(node) = &drawn.node
            && !checked.iter().any(|(known, _)| known == node)
        {
            checked.push((node.clone(), drawn.violations.clone()));
        }
    }
}

#[cfg(test)]
mod tests;
