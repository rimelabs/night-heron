//! The sentence layer: the one-best path's tokens, each region collapsed
//! to its span.

use super::paths::{ParsedPath, TokenKind};
use night_heron_structure::envelope::*;

/// The pause a mark asks for, by its Unicode properties: a sentence's end
/// (Sentence_Terminal: `.`, `？`, `؟`, `।`) a long one, a dash a medium one,
/// other punctuation that ends a clause (Terminal_Punctuation: `,`, `;`,
/// `、`, `،`) a short one.
pub(super) fn pause_for(mark: &str) -> PauseHint {
    static PAUSES: std::sync::LazyLock<[(regex::Regex, PauseHint); 3]> =
        std::sync::LazyLock::new(|| {
            let class =
                |class: &str| regex::Regex::new(&format!("^{class}$")).expect("a valid class");
            [
                (class(r"\p{Sentence_Terminal}"), PauseHint::Long),
                (class(r"\p{Pd}"), PauseHint::Medium),
                (class(r"\p{Terminal_Punctuation}"), PauseHint::Short),
            ]
        });
    PAUSES
        .iter()
        .find(|(class, _)| class.is_match(mark))
        .map_or(PauseHint::None, |(_, pause)| *pause)
}

/// The sentence layer: the one-best path's tokens, regions collapsed.
pub(super) fn sentence_tokens(
    best: &ParsedPath,
    regions: &[CodepointRange],
    stops: &[(usize, char)],
    quote: impl Fn(usize) -> Option<MarkRole>,
) -> Vec<SentenceToken> {
    let mut tokens: Vec<SentenceToken> = Vec::new();
    let mut emitted_regions = vec![false; regions.len()];
    for token in &best.tokens {
        // An empty-span node at a region's edge is the region's; a mark whose
        // span is empty, one read from whitespace alone (a line break said as a
        // full stop), stays outside it.
        let region = regions.iter().position(|region| {
            region.overlaps(&token.range)
                || (token.range.is_empty()
                    && matches!(token.kind, TokenKind::Node(_))
                    && region.start <= token.range.start
                    && token.range.start <= region.end)
        });
        if let Some(index) = region {
            if !emitted_regions[index] {
                emitted_regions[index] = true;
                tokens.push(SentenceToken::Span {
                    range: regions[index],
                    span_index: index,
                    space_after: false,
                });
            }
            continue;
        }
        let previous_end = tokens.last().map(|token| token.range().end);
        match &token.kind {
            TokenKind::Node(_) => {
                // An empty-span node outside every region: nothing to say.
                continue;
            }
            TokenKind::Word(text) => tokens.push(SentenceToken::Word {
                range: token.range,
                text: text.clone(),
                space_after: false,
            }),
            TokenKind::Mark(mark) => tokens.push(SentenceToken::Punctuation {
                range: token.range,
                mark: mark.clone(),
                attached_to_previous: previous_end == Some(token.range.start),
                pause: pause_for(mark),
                space_after: false,
                role: quote(token.range.start),
            }),
            TokenKind::Directive(text, kind) => tokens.push(SentenceToken::Directive {
                range: token.range,
                kind: kind.clone(),
                text: text.clone(),
                space_after: false,
            }),
        }
    }
    // A region no token of the one-best path touches is a DIRECTIVE region: the
    // classifier saw spaces there, so nothing collapsed into it above. Splice
    // those in by position, which is also what keeps `span_index` (an index into
    // `analysis.spans`, itself in sentence order) pointing at the right span.
    for (index, done) in emitted_regions.iter().enumerate() {
        if *done {
            continue;
        }
        let at = tokens
            .iter()
            .position(|token| token.range().start >= regions[index].end)
            .unwrap_or(tokens.len());
        tokens.insert(
            at,
            SentenceToken::Span {
                range: regions[index],
                span_index: index,
                space_after: false,
            },
        );
    }
    // A mark the classifier read as a space is put back where it is written,
    // unless a region reads across it: a dot an email's end was cut at
    // (`email_ends`), the sentence's full stop (`a@example.com.Then`), and a
    // quotation mark ([`crate::quotation::Quotations::take_paired`]).
    for &(cut, mark) in stops {
        if regions
            .iter()
            .any(|region| region.start <= cut && cut < region.end)
        {
            continue;
        }
        let at = tokens
            .iter()
            .position(|token| token.range().start > cut)
            .unwrap_or(tokens.len());
        let attached = at > 0 && tokens[at - 1].range().end == cut;
        tokens.insert(
            at,
            SentenceToken::Punctuation {
                range: CodepointRange::new(cut, cut + 1),
                mark: mark.to_string(),
                attached_to_previous: attached,
                pause: pause_for(&mark.to_string()),
                space_after: false,
                role: quote(cut),
            },
        );
    }
    set_space_after(&mut tokens);
    tokens
}

/// `space_after`: a gap before the next token.
pub(super) fn set_space_after(tokens: &mut [SentenceToken]) {
    let ranges: Vec<CodepointRange> = tokens.iter().map(SentenceToken::range).collect();
    for (index, token) in tokens.iter_mut().enumerate() {
        let gap = ranges
            .get(index + 1)
            .is_some_and(|next| next.start > ranges[index].end);
        match token {
            SentenceToken::Word { space_after, .. }
            | SentenceToken::Punctuation { space_after, .. }
            | SentenceToken::Span { space_after, .. }
            | SentenceToken::Directive { space_after, .. } => *space_after = gap,
        }
    }
}

#[cfg(test)]
mod tests;
