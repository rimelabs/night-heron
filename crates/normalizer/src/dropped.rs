//! The letters, numbers and symbols of a written sentence that its spoken
//! sentence drops: a reading that leaves something written unsaid.

use night_heron_structure::envelope::{
    CodepointRange, SentenceAnalysis, SentenceToken, written_order_children,
};
use night_heron_structure::node::{Core, Node};

use crate::tables::LocaleTables;

/// A letter, number or symbol of the written sentence that nothing spoken
/// keeps ([`dropped`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dropped {
    /// Its code point index.
    pub at: usize,
    /// The character.
    pub character: char,
    /// The code points of the token that held it: its region, mark or word.
    pub token: CodepointRange,
}

/// Every letter, number or symbol of the written sentence
/// (`letter_number_or_symbol`) that no spoken piece of `analysis`, its
/// outcomes filled in and joined as `tables` say, says or keeps: a region that speaks nothing (`$$`), a mark said as nothing
/// (`5|6`), and one a region's chosen structure holds as a symbol it says
/// as nothing (a `Text{symbol}` with no reading, `silenced_symbols`:
/// `C♯`'s `♯`). Only marks and spaces may go unsaid.
pub fn dropped(analysis: &SentenceAnalysis, tables: &LocaleTables) -> Vec<Dropped> {
    let pieces = crate::normalize::pieces(analysis, tables);
    let said = |at: usize| {
        pieces.iter().any(|piece| {
            !piece.text.trim().is_empty()
                && piece.range.is_some_and(|r| r.start <= at && at < r.end)
        })
    };
    let token = |at: usize| {
        analysis
            .tokens
            .iter()
            .map(SentenceToken::range)
            .find(|range| range.start <= at && at < range.end)
            .unwrap_or(CodepointRange::new(at, at + 1))
    };
    let silenced = silenced_symbols(analysis);
    analysis
        .input
        .chars()
        .enumerate()
        .filter(|(at, c)| letter_number_or_symbol(*c) && (!said(*at) || silenced.contains(at)))
        .map(|(at, character)| Dropped {
            at,
            character,
            token: token(at),
        })
        .collect()
}

/// The code points of every symbol a spoken region's chosen structure says
/// as nothing (a `Text{symbol}` with no reading), every symbol it holds, said
/// or not, found in the region's text in written order (`+1 +`
/// whose first `+` is said "plus" and second is silent); whitespace never.
fn silenced_symbols(analysis: &SentenceAnalysis) -> Vec<usize> {
    /// Each symbol of `node` in order, and whether it is said as nothing.
    fn collect<'a>(node: &'a Node, out: &mut Vec<(&'a str, bool)>) {
        if let Core::Text(text) = &node.core
            && let Some(symbol) = &text.symbol
        {
            out.push((symbol, text.reading.is_none()));
        }
        for child in written_order_children(node) {
            collect(child, out);
        }
    }
    let mut out = Vec::new();
    // A region that is not spoken keeps its written text, every symbol in it.
    for span in &analysis.spans {
        let Some(chosen) = span.spoken_choice() else {
            continue;
        };
        let mut symbols = Vec::new();
        collect(&chosen.node, &mut symbols);
        let region: Vec<char> = span.text(&analysis.input).chars().collect();
        let mut from = 0;
        for (symbol, silent) in symbols {
            let written: Vec<char> = symbol.chars().collect();
            let Some(found) = (from..=region.len().saturating_sub(written.len()))
                .find(|&at| region[at..].starts_with(&written))
            else {
                continue;
            };
            if silent {
                out.extend(
                    (found..found + written.len())
                        .filter(|&at| !region[at].is_whitespace())
                        .map(|at| span.range.start + at),
                );
            }
            from = found + written.len();
        }
    }
    out
}

/// Whether `c` is a letter, a number or a symbol (Unicode L, N, S): what the
/// runtime never drops, unlike a mark or a space (P, Z).
fn letter_number_or_symbol(c: char) -> bool {
    static CLASS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[\p{L}\p{N}\p{S}]$").expect("a valid class")
    });
    CLASS.is_match(c.encode_utf8(&mut [0; 4]))
}
