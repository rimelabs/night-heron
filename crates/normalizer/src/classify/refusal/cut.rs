//! A lattice searched again without the marks at glued points ([`Cut`]),
//! and what its paths must keep of what the first listing said ([`Said`]).

use super::super::{Listing, Timings};
use super::Refusal;
use super::marks::{between_letter_and_digit, code_hyphen};
use super::words::number_ends;
use crate::backend::{Label, Lattice, Path};
use crate::error::Error;
use crate::normalize::Linearization;
use night_heron_quark as quark;
use night_heron_structure::envelope::CodepointRange;

/// The authority to cut arcs out of a lattice
/// ([`Lattice::without_output_at`]), which only this module holds.
pub struct Cut(());

/// Where every path `listed` reads as a mark a point [`glued_point`] keeps in
/// `text` (the classifier's input, by code point `chars`, with its `words` and
/// `glued` points as [`Shapes::new`] found them), or as a sign a hyphen that
/// joins a code to its number ([`code_hyphen`]), `lattice` without those marks
/// and signs ([`Refusal::GluedMark`]), its paths, and what the first listed
/// path said ([`Said`]), which every search of the cut lattice holds its paths
/// to; `None` where the listing stands, or every path of the cut lattice loses
/// something it said ([`Said::lost`]).
pub(in crate::classify) type CutSearch<'l> = (Box<dyn Lattice + 'l>, Listing, Said);

#[allow(clippy::too_many_arguments)]
pub(in crate::classify) fn search_without_glued_points<'l>(
    lattice: &'l dyn Lattice,
    listed: &[&Path],
    text: &str,
    chars: &[char],
    words: &[CodepointRange],
    glued: &[bool],
    linearization: Linearization<'_>,
    mark: Label,
    sign: Option<Label>,
    symbols: &quark::SymbolTable,
    search: impl FnOnce(&dyn Lattice, &mut Timings) -> Result<Listing, Error>,
    timings: &mut Timings,
) -> Result<Option<CutSearch<'l>>, Error> {
    // The byte offset of each point, as the lattice counts its input.
    let points: Vec<usize> = text
        .char_indices()
        .enumerate()
        .filter(|&(at, _)| glued[at])
        .map(|(_, (byte, _))| byte)
        .collect();
    let hyphens: Vec<usize> = text
        .char_indices()
        .enumerate()
        .filter(|&(at, _)| code_hyphen(at, chars, linearization))
        .map(|(_, (byte, _))| byte)
        .collect();
    let signs = |path: &Path| sign.is_some_and(|sign| path.outputs_at(sign, &hyphens));
    if listed.is_empty()
        || !listed
            .iter()
            .all(|path| path.outputs_at(mark, &points) || signs(path))
    {
        return Ok(None);
    }
    let started = std::time::Instant::now();
    let mut cuts: Vec<(Label, &[usize])> = vec![(mark, &points)];
    cuts.extend(sign.map(|sign| (sign, hyphens.as_slice())));
    let cut = lattice.without_output_at(&cuts, Cut(()))?;
    timings.compose_us += started.elapsed().as_micros() as u64;
    let Some(cut) = cut else {
        return Ok(None);
    };
    let (again, refused) = search(cut.as_ref(), timings)?;
    // A compound mark joining a code's letters to its number ([`glued_in_code`])
    // is said by no reading, so reading it as a mark leaves nothing unsaid.
    let silent: Vec<usize> = text
        .char_indices()
        .enumerate()
        .filter(|&(at, (_, c))| {
            linearization.compound_mark(c.encode_utf8(&mut [0; 4]))
                && between_letter_and_digit(CodepointRange::new(at, at + 1), chars)
        })
        .map(|(_, (byte, _))| byte)
        .collect();
    let bounds = piece_bounds(listed[0], symbols);
    let bytes: Vec<usize> = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .collect();
    let said = Said {
        whole: words
            .iter()
            .copied()
            .filter(|word| {
                !bytes[word.start + 1..word.end]
                    .iter()
                    .any(|at| bounds.contains(at))
            })
            .collect(),
        listed: listed[0].clone(),
        points,
        silent,
        chars: chars.to_vec(),
        bytes,
    };
    let keeps = again.iter().any(|path| said.lost(path, symbols).is_empty());
    Ok(keeps.then_some((cut, (again, refused), said)))
}

/// What the first listed path said that a search of the lattice without the
/// glued points ([`search_without_glued_points`]) may lose: every search of
/// the cut lattice holds its paths to it.
pub(in crate::classify) struct Said {
    listed: Path,
    points: Vec<usize>,
    silent: Vec<usize>,
    /// The words it read whole ([`words`]), in code points.
    whole: Vec<CodepointRange>,
    /// The text the lattice reads.
    chars: Vec<char>,
    /// The input position (byte) of each of its code points, then its length.
    bytes: Vec<usize>,
}

/// A path of the cut lattice that loses what the first listing said.
pub(in crate::classify) struct Moved {
    /// Why it is no path of the sentence.
    pub refusal: Refusal,
    /// The input positions where it loses it, each with its refusal: a region
    /// that holds one takes no reading of the path.
    pub lost: Vec<(Refusal, usize)>,
}

impl Said {
    /// The input positions where `path` loses what the first listing said:
    /// the marks it leaves unsaid ([`unsaid_marks`]), and the letters of each
    /// word it cuts that the listing read whole (`münchen.de` read `m`, `ü`
    /// and `nchen.de`), but where a number's structure ends inside it
    /// ([`number_ends`]: `10kmx` read `10km` and `x`).
    fn lost(&self, path: &Path, symbols: &quark::SymbolTable) -> Vec<(Refusal, usize)> {
        let unsaid = unsaid_marks(&self.listed, path, &self.points, &self.silent, symbols);
        let bounds = piece_bounds(path, symbols);
        let codepoint = |byte: usize| self.bytes.binary_search(&byte).ok();
        let nodes: Vec<(&str, CodepointRange)> = node_extents(path, symbols)
            .into_iter()
            .filter_map(|(type_name, start, end)| {
                Some((
                    type_name,
                    CodepointRange::new(codepoint(start)?, codepoint(end)?),
                ))
            })
            .collect();
        let cut = self.whole.iter().filter(|word| {
            (word.start + 1..word.end).any(|at| {
                bounds.contains(&self.bytes[at])
                    && !number_ends(&self.chars, word, at, nodes.iter().copied())
            })
        });
        unsaid
            .into_iter()
            .map(|at| (Refusal::UnsaidMark, at))
            .chain(cut.flat_map(|word| {
                self.bytes[word.start..word.end]
                    .iter()
                    .map(|&at| (Refusal::WordCut, at))
            }))
            .collect()
    }

    /// `paths` with each one that loses what the first listing said
    /// ([`Said::lost`]) moved after the rest, both in their order: the count
    /// of the rest, the sentence's paths; each path's index in the listing as
    /// it came; and each moved path's losses.
    pub(in crate::classify) fn order(
        &self,
        paths: &mut Vec<Path>,
        symbols: &quark::SymbolTable,
    ) -> (usize, Vec<usize>, Vec<Moved>) {
        let (keeping, moved): (Vec<_>, Vec<_>) = std::mem::take(paths)
            .into_iter()
            .enumerate()
            .map(|(index, path)| {
                let lost = self.lost(&path, symbols);
                (index, path, lost)
            })
            .partition(|(_, _, lost)| lost.is_empty());
        let kept = keeping.len();
        let mut listed = Vec::with_capacity(kept + moved.len());
        for (index, path, _) in keeping {
            listed.push(index);
            paths.push(path);
        }
        let moved = moved
            .into_iter()
            .map(|(index, path, lost)| {
                listed.push(index);
                paths.push(path);
                Moved {
                    refusal: lost[0].0,
                    lost,
                }
            })
            .collect();
        (kept, listed, moved)
    }
}

/// The input positions where a piece of `path`, a word, a mark, a directive
/// or an outermost node, starts, and where an outermost node ends.
fn piece_bounds(path: &Path, symbols: &quark::SymbolTable) -> Vec<usize> {
    let (mut at, mut depth) = (0, 0usize);
    let mut out = Vec::new();
    for arc in &path.arcs {
        let read = at + usize::from(arc.ilabel != 0);
        match u32::try_from(arc.olabel)
            .ok()
            .and_then(|label| symbols.kind(label))
        {
            Some(quark::SymbolKind::Open(_)) => {
                if depth == 0 {
                    out.push(at);
                }
                depth += 1;
            }
            Some(quark::SymbolKind::Close) if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.push(read);
                }
            }
            Some(
                quark::SymbolKind::Word | quark::SymbolKind::Mark | quark::SymbolKind::Directive,
            ) if depth == 0 => out.push(at),
            _ => {}
        }
        at = read;
    }
    out
}

/// The positions `again` reads as a mark inside a node `listed` ends at one
/// of `points`: there, reading the point inside a node leaves unsaid what
/// the first listing said (`#INV-88.2041`, whose code `#INV-88` says its
/// number sign, which a decimal `88.2041` leaves a mark). None where the
/// node is read whole or inside a wider node (`T: 206.272.4343`: the count
/// `206` inside the telephone number; `$3.17.9`: `$3.17` read as `$3` and
/// `17.9`; ja `第1.2.3.4項`: `第` a word before the section `1.2.3.4`). A
/// mark at a position of `silent`, said by no reading, leaves nothing
/// unsaid (`DRV-3.0.2`, whose hyphen the code `DRV-3` leaves silent).
pub(in crate::classify) fn unsaid_marks(
    listed: &Path,
    again: &Path,
    points: &[usize],
    silent: &[usize],
    symbols: &quark::SymbolTable,
) -> Vec<usize> {
    // Outermost nodes do not overlap and come in input order, so the one
    // node that may hold a position is the last to start at or before it.
    let extents = node_extents(listed, symbols);
    let sorted = |positions: &[usize]| {
        let mut sorted = positions.to_vec();
        sorted.sort_unstable();
        sorted
    };
    let (points, silent) = (sorted(points), sorted(silent));
    let inside = |at: usize| {
        let holder = extents.partition_point(|&(_, start, _)| start <= at);
        holder.checked_sub(1).is_some_and(|holder| {
            let (_, _, end) = extents[holder];
            at < end && points.binary_search(&end).is_ok()
        })
    };
    let mut marks = mark_positions(again, symbols);
    marks.retain(|&at| silent.binary_search(&at).is_err() && inside(at));
    marks
}

/// The input positions `path` reads as marks, outside every node: each
/// byte after a `<MARK>` that an arc writes as it reads it, up to the first
/// that one does not (a space the path deletes after a mark is no mark).
fn mark_positions(path: &Path, symbols: &quark::SymbolTable) -> Vec<usize> {
    let (mut at, mut depth, mut marking) = (0, 0usize, false);
    let mut out = Vec::new();
    for arc in &path.arcs {
        let kind = u32::try_from(arc.olabel)
            .ok()
            .and_then(|label| symbols.kind(label));
        match kind {
            Some(quark::SymbolKind::Open(_)) => {
                depth += 1;
                marking = false;
            }
            Some(quark::SymbolKind::Close) => depth = depth.saturating_sub(1),
            Some(quark::SymbolKind::Mark) if depth == 0 => marking = true,
            Some(_) if depth == 0 => marking = false,
            _ => {}
        }
        if arc.ilabel != 0 {
            let copied = arc.olabel == arc.ilabel || kind == Some(quark::SymbolKind::Mark);
            marking &= copied;
            if depth == 0 && marking {
                out.push(at);
            }
            at += 1;
        }
    }
    out
}

/// Each outermost node of `path`: its type and the input positions it
/// reads, start to end.
fn node_extents<'s>(path: &Path, symbols: &'s quark::SymbolTable) -> Vec<(&'s str, usize, usize)> {
    let (mut at, mut depth, mut start, mut type_name) = (0, 0usize, 0, "");
    let mut out = Vec::new();
    for arc in &path.arcs {
        match u32::try_from(arc.olabel)
            .ok()
            .and_then(|label| symbols.kind(label))
        {
            Some(quark::SymbolKind::Open(name)) => {
                if depth == 0 {
                    start = at;
                    type_name = name;
                }
                depth += 1;
            }
            Some(quark::SymbolKind::Close) if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.push((type_name, start, at + usize::from(arc.ilabel != 0)));
                }
            }
            _ => {}
        }
        at += usize::from(arc.ilabel != 0);
    }
    out
}
