//! A classifier path parsed: its tokens with their code point ranges, the
//! row markers it carries, and the path kept for the caller
//! ([`ClassifiedPath`]) with the readings of the sentence it gives.

use super::refusal::Refusal;
use crate::backend::Path;
use crate::grammar::Grammar;
use ::night_heron_quark as quark;
use night_heron_structure::distance::{DistanceInKind, distance_in_kind};
use night_heron_structure::envelope::*;
use night_heron_structure::marshal::{Strictness, from_quark, to_quark};
use night_heron_structure::node::Node;

/// A parsed token with its code point range.
#[derive(Debug, Clone)]
pub(super) struct ParsedToken {
    pub(super) kind: TokenKind,
    pub(super) range: CodepointRange,
}

#[derive(Debug, Clone)]
pub(super) enum TokenKind {
    Node(quark::Node),
    Word(String),
    Mark(String),
    /// The directive's verbatim text and what it asks for.
    Directive(String, DirectiveKind),
}

#[derive(Debug, Clone)]
pub(super) struct ParsedPath {
    pub(super) rank: u32,
    pub(super) weight: f64,
    pub(super) tokens: Vec<ParsedToken>,
    /// Each row marker of the path ([`path_rows`]), with the code point range
    /// of the token it is read in; none without [`Rows`], and `None` where
    /// the rows classifier does not derive the path.
    pub(super) rows: Option<Vec<(CodepointRange, quark::Label)>>,
}

/// One classifier path, parsed, as [`super::classify`] reads it and keeps it
/// ([`crate::GrammarConfig::keep_paths`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ClassifiedPath {
    /// 0 for the grammar one-best, then the n-best order.
    pub rank: u32,
    /// Total path weight.
    pub weight: f64,
    /// The parsed stream, with byte spans over the classifier's input on
    /// every token: the sentence, or the run of it the path read where its
    /// runs between directives were read apart (`read_between_directives`).
    pub stream: quark::Stream,
    /// Code point span of every top-level token, in the sentence.
    pub spans: Vec<CodepointRange>,
    /// Code point span of every node, nested ones included, in the order the
    /// stream renders them, in the sentence.
    pub nodes: Vec<CodepointRange>,
    /// The rule the path was refused for, where one removed it from the
    /// sentence; a path a shape rule refused there still offers each region
    /// where it reads nothing refused (`refusal::refuse_improved_on`).
    pub refused: Option<Refusal>,
}

/// The sentence as `analysis` chose it, as a stream, with each token's code
/// point range: the sentence layer's words, marks and directives, and in each
/// region the tokens of the kept path its chosen candidate came from, where
/// they read that candidate, else the candidate itself as one node over the
/// region (a region read again alone, whose paths no rank of the sentence
/// names). A region with no chosen candidate keeps its text as written
/// tokens: the one-best path's words and marks there, and each of its nodes'
/// text as words split at whitespace, which no stream value carries.
pub fn chosen_reading(
    analysis: &SentenceAnalysis,
    paths: &[ClassifiedPath],
) -> (quark::Stream, Vec<CodepointRange>) {
    let input = analysis.input.as_str();
    let mut tokens: Vec<(quark::Token, CodepointRange)> = Vec::new();
    let leaf = |text: &str| quark::Leaf::new(text.as_bytes());
    for token in &analysis.tokens {
        match token {
            SentenceToken::Word { range, text, .. } => {
                tokens.push((quark::Token::Word(leaf(text)), *range))
            }
            SentenceToken::Punctuation { range, mark, .. } => {
                tokens.push((mark_token(mark), *range))
            }
            SentenceToken::Directive { range, text, .. } => {
                tokens.push((quark::Token::Directive(leaf(text)), *range))
            }
            SentenceToken::Span {
                range, span_index, ..
            } => {
                let chosen = analysis.spans[*span_index].chosen();
                if chosen.is_some_and(|candidate| candidate.source.tier == CandidateTier::Directive)
                {
                    tokens.push((quark::Token::Directive(leaf(range.slice(input))), *range));
                    continue;
                }
                let path = match chosen {
                    Some(candidate) => paths
                        .iter()
                        .find(|path| path.rank == candidate.source.grammar_rank),
                    None => paths.iter().find(|path| path.refused.is_none()),
                };
                let inside: Vec<(quark::Token, CodepointRange)> = path
                    .into_iter()
                    .flat_map(|path| path.stream.tokens.iter().zip(&path.spans))
                    .filter(|(token, token_range)| {
                        range.start <= token_range.start
                            && token_range.end <= range.end
                            && (!token_range.is_empty() || token.is_node())
                    })
                    .map(|(token, token_range)| (token.clone(), *token_range))
                    .collect();
                match chosen {
                    Some(candidate) if !reads(&inside, &candidate.node) => {
                        tokens.push((quark::Token::Node(to_quark(&candidate.node)), *range))
                    }
                    Some(_) => tokens.extend(inside),
                    None if path.is_none() => tokens.extend(written_words(input, *range)),
                    None => {
                        for (token, token_range) in inside {
                            if token.is_node() {
                                tokens.extend(written_words(input, token_range));
                            } else {
                                tokens.push((token, token_range));
                            }
                        }
                    }
                }
            }
        }
    }
    let ranges = tokens.iter().map(|(_, range)| *range).collect();
    let stream = quark::Stream::new(tokens.into_iter().map(|(token, _)| token).collect());
    (stream, ranges)
}

/// `path` as a reading of the sentence `analysis` analyzed, as a stream,
/// with each token's code point range: its own tokens, and the sentence
/// layer's marks it does not read, which the classifier read as spaces (a
/// quotation set apart, `"Hello," he said`), each where the sentence writes
/// it, as [`chosen_reading`] writes them.
pub fn path_reading(
    analysis: &SentenceAnalysis,
    path: &ClassifiedPath,
) -> (quark::Stream, Vec<CodepointRange>) {
    let mut tokens: Vec<(quark::Token, CodepointRange)> = path
        .stream
        .tokens
        .iter()
        .cloned()
        .zip(path.spans.iter().copied())
        .collect();
    let unread = analysis.tokens.iter().filter_map(|token| match token {
        SentenceToken::Punctuation { range, mark, .. }
            if !path
                .spans
                .iter()
                .any(|read| read.start < range.end && range.start < read.end) =>
        {
            Some((mark_token(mark), *range))
        }
        _ => None,
    });
    tokens.extend(unread);
    // Stable: a path's tokens of one start (an empty node first) keep their
    // order.
    tokens.sort_by_key(|(_, range)| range.start);
    let ranges = tokens.iter().map(|(_, range)| *range).collect();
    let stream = quark::Stream::new(tokens.into_iter().map(|(token, _)| token).collect());
    (stream, ranges)
}

/// A sentence layer's mark as a stream token.
fn mark_token(mark: &str) -> quark::Token {
    quark::Token::Mark(quark::Leaf::new(mark.as_bytes()))
}

/// Whether `tokens` read `node` (its wording aside).
pub(super) fn reads(tokens: &[(quark::Token, CodepointRange)], node: &Node) -> bool {
    let item = |token: &quark::Token| match token {
        quark::Token::Node(node) => node.clone(),
        quark::Token::Word(leaf) | quark::Token::Directive(leaf) => {
            quark::Node::new("Text").field("words", leaf.text.as_slice())
        }
        quark::Token::Mark(leaf) => quark::Node::new("Text").field("symbol", leaf.text.as_slice()),
    };
    let wire = match tokens {
        [(token, _)] => item(token),
        _ => tokens
            .iter()
            .fold(quark::Node::new("Sequence"), |sequence, (token, _)| {
                sequence.child("item", item(token))
            }),
    };
    from_quark(&wire, Strictness::Lenient).is_ok_and(|read| {
        matches!(
            distance_in_kind(&read, node),
            DistanceInKind::Identical | DistanceInKind::Wording
        )
    })
}

/// The text of `range` as words, split at whitespace.
fn written_words(input: &str, range: CodepointRange) -> Vec<(quark::Token, CodepointRange)> {
    let mut words = Vec::new();
    let mut start = range.start;
    let characters = range.slice(input).chars().chain([' ']);
    for (index, character) in (range.start..).zip(characters) {
        if character.is_whitespace() {
            if start < index {
                let word = CodepointRange::new(start, index);
                let text = quark::Leaf::new(word.slice(input).as_bytes());
                words.push((quark::Token::Word(text), word));
            }
            start = index + 1;
        }
    }
    words
}

/// A kept path ([`crate::GrammarConfig::keep_paths`]): its stream, its
/// tokens' code point ranges and those of its nodes.
pub(super) fn classified_path(
    path: &ParsedPath,
    stream: quark::Stream,
    byte_to_codepoint: &[Option<usize>],
) -> ClassifiedPath {
    let codepoints = codepoint_ranges(byte_to_codepoint);
    let mut nodes = Vec::new();
    for token in &stream.tokens {
        if let quark::Token::Node(node) = token {
            node_spans(node, &codepoints, &mut nodes);
        }
    }
    ClassifiedPath {
        rank: path.rank,
        weight: path.weight,
        spans: path.tokens.iter().map(|token| token.range).collect(),
        stream,
        nodes,
        refused: None,
    }
}

/// A field's text value as a string (`tsp`, `_`).
pub(super) fn value_text(value: &quark::Value) -> Option<&str> {
    value.text().and_then(|text| std::str::from_utf8(text).ok())
}

/// The span of `node` and of every node inside it, in rendering order.
fn node_spans(
    node: &quark::Node,
    codepoints: &impl Fn(quark::ByteRange) -> CodepointRange,
    out: &mut Vec<CodepointRange>,
) {
    out.push(codepoints(
        node.span.expect("a parsed path's nodes read spans"),
    ));
    for child in node.children() {
        node_spans(child, codepoints, out);
    }
}

/// A backend path's arcs as quark sees them; a negative label is an error,
/// never epsilon.
pub(super) fn path_arcs(raw: &Path) -> Result<Vec<quark::PathArc>, String> {
    let label = |label: crate::backend::Label| {
        u32::try_from(label).map_err(|_| format!("negative label {label}"))
    };
    raw.arcs
        .iter()
        .map(|arc| {
            Ok(quark::PathArc {
                ilabel: label(arc.ilabel)?,
                olabel: label(arc.olabel)?,
            })
        })
        .collect()
}

/// Byte offset → code point index, for every char boundary.
pub(super) fn byte_to_codepoint_map(sentence: &str) -> Vec<Option<usize>> {
    let mut map = vec![None; sentence.len() + 1];
    for (index, (byte, _)) in sentence.char_indices().enumerate() {
        map[byte] = Some(index);
    }
    map[sentence.len()] = Some(sentence.chars().count());
    map
}

/// A byte range's code point range by `byte_to_codepoint`
/// ([`byte_to_codepoint_map`]): the span of a parsed path's node, which
/// `parse_path` has checked reads whole code points ([`spans_read`]).
pub(super) fn codepoint_ranges(
    byte_to_codepoint: &[Option<usize>],
) -> impl Fn(quark::ByteRange) -> CodepointRange + '_ {
    move |span| {
        let at = |byte: usize| {
            byte_to_codepoint
                .get(byte)
                .copied()
                .flatten()
                .expect("a parsed path's spans read whole code points")
        };
        CodepointRange::new(at(span.start), at(span.end))
    }
}

/// The row markers of `marked`, a path with its markers ([`Rows`]), each
/// with the range of the token of `tokens`, the path's tokens, it is read
/// in: the token open where it stands, else the last one begun (the first
/// where none has).
pub(super) fn path_rows(
    marked: &Path,
    tokens: &[ParsedToken],
    symbols: &quark::SymbolTable,
) -> Vec<(CodepointRange, quark::Label)> {
    let mut markers = Vec::new();
    let (mut depth, mut begun) = (0usize, 0usize);
    for arc in &marked.arcs {
        let Ok(label) = quark::Label::try_from(arc.olabel) else {
            continue;
        };
        if label <= quark::BYTE_MAX {
            continue;
        }
        if symbols.row(label).is_some() {
            if let Some(token) = tokens.get(begun.saturating_sub(1)) {
                markers.push((token.range, label));
            }
            continue;
        }
        match symbols.kind(label) {
            Some(quark::SymbolKind::Open(_)) => {
                begun += usize::from(depth == 0);
                depth += 1;
            }
            Some(quark::SymbolKind::Close) => depth = depth.saturating_sub(1),
            Some(_) if depth == 0 => begun += 1,
            _ => {}
        }
    }
    markers
}

/// The tokens of a path, its stream too when `keep`, and why it reads a
/// directive the runtime refuses as its written word (a pause longer than
/// it can hold, the writer's bad markup). A path whose node splits a code
/// point, or that reads a directive other than the grammar's
/// `<milliseconds>` pause, is the error: no parse.
type ParsedStream = (Vec<ParsedToken>, Option<quark::Stream>, Vec<String>);

pub(super) fn parse_path(
    raw: &Path,
    grammar: &Grammar,
    bytes: &[u8],
    byte_to_codepoint: &[Option<usize>],
    keep: bool,
) -> Result<ParsedStream, String> {
    let arcs = path_arcs(raw)?;
    let stream = quark::parse_path(&arcs, &grammar.classifier_symbols, bytes)
        .map_err(|error| error.to_string())?;
    let kept = keep.then(|| stream.clone());
    let mut tokens = Vec::with_capacity(stream.tokens.len());
    let mut refused = Vec::new();
    for token in stream.tokens {
        let byte_range = token.span().ok_or("no span")?;
        let (Some(start), Some(end)) = (
            byte_to_codepoint.get(byte_range.start).copied().flatten(),
            byte_to_codepoint.get(byte_range.end).copied().flatten(),
        ) else {
            return Err(format!("span {byte_range:?} splits a code point"));
        };
        let range = CodepointRange::new(start, end);
        let text = |leaf: &quark::Leaf| String::from_utf8_lossy(&leaf.text).into_owned();
        let kind = match token {
            quark::Token::Node(node) => {
                spans_read(&node, byte_to_codepoint)?;
                TokenKind::Node(node)
            }
            quark::Token::Word(leaf) => TokenKind::Word(text(&leaf)),
            quark::Token::Mark(leaf) => TokenKind::Mark(text(&leaf)),
            quark::Token::Directive(leaf) => {
                // Invariant (v): a directive is a verbatim copy of its input.
                let consumed = &bytes[byte_range.start..byte_range.end];
                if consumed != leaf.text.as_slice() {
                    return Err(format!(
                        "directive {:?} is not a verbatim copy of {:?}",
                        text(&leaf),
                        String::from_utf8_lossy(consumed)
                    ));
                }
                let text = text(&leaf);
                match directive_kind(&text)? {
                    Some(kind) => TokenKind::Directive(text, kind),
                    None => {
                        refused.push(format!(
                            "directive at {range:?} asks for a pause too long to hold; \
               read as written"
                        ));
                        TokenKind::Word(text)
                    }
                }
            }
        };
        tokens.push(ParsedToken { kind, range });
    }
    Ok((tokens, kept, refused))
}

/// `Ok` where `node` and every node inside it read a span of whole code
/// points, which the code point ranges of a parsed path rely on
/// ([`codepoint_ranges`]).
pub(super) fn spans_read(
    node: &quark::Node,
    byte_to_codepoint: &[Option<usize>],
) -> Result<(), String> {
    let span = node
        .span
        .ok_or_else(|| format!("node {} reads no span", node.type_name))?;
    let whole = |byte: usize| byte_to_codepoint.get(byte).copied().flatten();
    if whole(span.start).is_none() || whole(span.end).is_none() {
        return Err(format!(
            "node {} span {span:?} splits a code point",
            node.type_name
        ));
    }
    node.children()
        .try_for_each(|child| spans_read(child, byte_to_codepoint))
}

/// What a directive the classifier reads asks for: the grammar's only
/// directive, a pause of `<milliseconds>`; `None` for a pause too long for
/// the runtime to hold, which the writer asked for; an error for any other
/// text, which the grammar does not read as a directive.
pub(super) fn directive_kind(text: &str) -> Result<Option<DirectiveKind>, String> {
    let digits = text
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or_else(|| format!("directive {text:?} is no pause"))?;
    Ok(digits
        .parse::<u32>()
        .ok()
        .map(|milliseconds| DirectiveKind::Pause { milliseconds }))
}

#[cfg(test)]
mod tests;
