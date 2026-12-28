//! The LL(1) parser, shared by the label stream and the readable form.
//!
//! Both front ends lex into the same [`Lexeme`] sequence (consecutive
//! content bytes merged into one `Text` lexeme), and one explicit-stack
//! parser builds the tree. No recursion, so a hostile input cannot overflow
//! the stack; every malformation is an [`Error`] value.

use crate::symbols::{SymbolKind, parse_version_symbol};
use crate::tree::{ByteRange, Leaf, Member, Node, Stream, Token, Value};
use crate::{BYTE_MAX, Error, Label, SymbolTable};

/// One arc of an FST path as the bindings hand it over: input label, output
/// label. Weights are the pipeline's business, not the parser's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathArc {
    /// Input-side label; `0` consumes nothing, anything else one input byte.
    pub ilabel: Label,
    /// Output-side label: a content byte, a structural token, or `0`.
    pub olabel: Label,
}

/// What the lexer produces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LexemeKind {
    Open(String),
    Close,
    Field(String),
    Attribute(String),
    Word,
    Mark,
    Directive,
    Text(Vec<u8>),
}

/// A lexeme with its position and the input positions it consumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lexeme {
    pub kind: LexemeKind,
    /// Position in the caller's sequence, for error messages.
    pub at: usize,
    /// Input position before the lexeme's first arc.
    pub consumed_start: usize,
    /// Input position after the lexeme's last arc.
    pub consumed_end: usize,
}

/// Parse a bare label sequence (no alignment): the tokens get no spans.
pub fn parse(
    labels: impl IntoIterator<Item = Label>,
    symbols: &SymbolTable,
) -> Result<Stream, Error> {
    let arcs: Vec<PathArc> = labels
        .into_iter()
        .map(|olabel| PathArc { ilabel: 0, olabel })
        .collect();
    let lexemes = lex_labels(&arcs, symbols)?;
    parse_lexemes(&lexemes, None)
}

/// Parse a verbalizer-side (V) stream: exactly one node.
pub fn parse_single(
    labels: impl IntoIterator<Item = Label>,
    symbols: &SymbolTable,
) -> Result<Node, Error> {
    let mut stream = parse(labels, symbols)?;
    match stream.tokens.len() {
        0 => Err(Error::EmptyStream),
        1 => match stream.tokens.pop() {
            Some(Token::Node(node)) => Ok(node),
            _ => Err(Error::RootNotNode),
        },
        _ => Err(Error::MultipleRoots),
    }
}

/// Parse an aligned path: `input` is the byte string the classifier
/// consumed (the path must consume exactly its length), and every token
/// gets its span under the span rule.
pub fn parse_path(arcs: &[PathArc], symbols: &SymbolTable, input: &[u8]) -> Result<Stream, Error> {
    let consumed = arcs.iter().filter(|arc| arc.ilabel != 0).count();
    if consumed != input.len() {
        return Err(Error::AlignmentMismatch {
            consumed,
            input_length: input.len(),
        });
    }
    // The consuming arcs must carry the input's own bytes, in order.
    let mut position = 0usize;
    for (at, arc) in arcs.iter().enumerate() {
        if arc.ilabel == 0 {
            continue;
        }
        if arc.ilabel != Label::from(input[position]) {
            return Err(Error::InputMismatch {
                at,
                expected: input[position],
                found: arc.ilabel,
            });
        }
        position += 1;
    }
    let lexemes = lex_labels(arcs, symbols)?;
    parse_lexemes(&lexemes, Some(input))
}

fn lex_labels(arcs: &[PathArc], symbols: &SymbolTable) -> Result<Vec<Lexeme>, Error> {
    let mut lexemes: Vec<Lexeme> = Vec::new();
    let mut position = 0usize;
    // An open run of content bytes: (bytes, first arc index, consumed start, consumed end).
    let mut text_run: Option<(Vec<u8>, usize, usize, usize)> = None;
    for (at, arc) in arcs.iter().enumerate() {
        let before = position;
        if arc.ilabel != 0 {
            position += 1;
        }
        let after = position;
        let label = arc.olabel;
        if label == 0 {
            // Output epsilon: alignment only. A segment runs through the arc
            // carrying its last output-emitting label (the notation's segment rule, uniform for
            // nodes and single-label tokens), so a deleted byte after it belongs
            // to no segment; one between two content bytes is covered by the
            // later byte's arc.
            continue;
        }
        if label <= BYTE_MAX {
            match text_run.as_mut() {
                Some((bytes, _, _, end)) => {
                    bytes.push(label as u8);
                    *end = after;
                }
                None => text_run = Some((vec![label as u8], at, before, after)),
            }
            continue;
        }
        flush_text_run(&mut text_run, &mut lexemes)?;
        let kind = match symbols.kind(label) {
            Some(SymbolKind::Open(name)) => LexemeKind::Open(name.to_string()),
            Some(SymbolKind::Close) => LexemeKind::Close,
            Some(SymbolKind::Field(name)) => LexemeKind::Field(name.to_string()),
            Some(SymbolKind::Attribute(name)) => LexemeKind::Attribute(name.to_string()),
            Some(SymbolKind::Word) => LexemeKind::Word,
            Some(SymbolKind::Mark) => LexemeKind::Mark,
            Some(SymbolKind::Directive) => LexemeKind::Directive,
            None if symbols
                .name(label)
                .is_some_and(|name| parse_version_symbol(name).is_some()) =>
            {
                return Err(Error::VersionSymbolInStream { at });
            }
            None => return Err(Error::UnknownLabel { label, at }),
        };
        lexemes.push(Lexeme {
            kind,
            at,
            consumed_start: before,
            consumed_end: after,
        });
    }
    flush_text_run(&mut text_run, &mut lexemes)?;
    Ok(lexemes)
}

/// Closes a run of content bytes as one text lexeme: `(bytes, label index
/// of the first byte, consumed start, consumed end)`.
fn flush_text_run(
    text_run: &mut Option<(Vec<u8>, usize, usize, usize)>,
    lexemes: &mut Vec<Lexeme>,
) -> Result<(), Error> {
    if let Some((bytes, first, start, end)) = text_run.take() {
        check_text(&bytes, first)?;
        lexemes.push(Lexeme {
            kind: LexemeKind::Text(bytes),
            at: first,
            consumed_start: start,
            consumed_end: end,
        });
    }
    Ok(())
}

/// Well-formedness beyond the grammar: a text value is valid UTF-8 and
/// carries no `White_Space` code point.
pub(crate) fn check_text(bytes: &[u8], at: usize) -> Result<(), Error> {
    if let Some(offset) = bytes.iter().position(|byte| *byte == 0) {
        // Label 0 is epsilon: the wire cannot carry a NUL, so no value may.
        return Err(Error::InvalidContentByte {
            byte: 0,
            at: at + offset,
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Error::InvalidUtf8 { at })?;
    if text.chars().any(char::is_whitespace) {
        return Err(Error::WhitespaceInValue { at });
    }
    Ok(())
}

/// A node under construction.
struct OpenNode {
    node: Node,
    opened_at: usize,
    consumed_start: usize,
    /// A `FIELD` still waiting for its value.
    pending_field: Option<String>,
    /// An `ATTR` still waiting for its text.
    pending_attribute: Option<String>,
}

impl OpenNode {
    fn flush_pending(&mut self) {
        if let Some(name) = self.pending_field.take() {
            self.node.members.push(Member::Field {
                name,
                value: Value::Text(Vec::new()),
            });
        }
        if let Some(name) = self.pending_attribute.take() {
            self.node.members.push(Member::Attribute {
                name,
                text: Vec::new(),
            });
        }
    }
}

/// A single-label token under construction.
struct OpenLeaf {
    make: fn(Leaf) -> Token,
    consumed_start: usize,
    consumed_end: usize,
    text: Option<Vec<u8>>,
}

pub(crate) fn parse_lexemes(lexemes: &[Lexeme], input: Option<&[u8]>) -> Result<Stream, Error> {
    let mut stream = Stream::default();
    let mut stack: Vec<OpenNode> = Vec::new();
    let mut open_leaf: Option<OpenLeaf> = None;

    let span = |start: usize, end: usize| -> Option<ByteRange> {
        input.map(|input| trim_whitespace(input, ByteRange { start, end }))
    };
    // Emits the single-label token under construction, if any.
    let flush_leaf = |open_leaf: &mut Option<OpenLeaf>, stream: &mut Stream| {
        if let Some(leaf) = open_leaf.take() {
            let token = (leaf.make)(Leaf {
                text: leaf.text.unwrap_or_default(),
                span: span(leaf.consumed_start, leaf.consumed_end),
            });
            stream.tokens.push(token);
        }
    };

    for lexeme in lexemes {
        let at = lexeme.at;
        match &lexeme.kind {
            LexemeKind::Open(type_name) => {
                flush_leaf(&mut open_leaf, &mut stream);
                if let Some(parent) = stack.last_mut() {
                    if parent.pending_attribute.is_some() {
                        return Err(Error::NodeInAttr { at });
                    }
                    if parent.pending_field.is_none() {
                        // A node where a member was expected.
                        return Err(Error::BytesOutsideValue { at });
                    }
                }
                if stack.len() >= crate::MAX_DEPTH {
                    return Err(Error::NestingTooDeep {
                        at,
                        limit: crate::MAX_DEPTH,
                    });
                }
                stack.push(OpenNode {
                    node: Node::new(type_name.clone()),
                    opened_at: at,
                    consumed_start: lexeme.consumed_start,
                    pending_field: None,
                    pending_attribute: None,
                });
            }
            LexemeKind::Close => {
                let Some(mut closing) = stack.pop() else {
                    return Err(Error::UnbalancedClose { at });
                };
                closing.flush_pending();
                let mut node = closing.node;
                node.span = span(closing.consumed_start, lexeme.consumed_end);
                match stack.last_mut() {
                    Some(parent) => {
                        let name = parent
                            .pending_field
                            .take()
                            .expect("a nested OPEN is only pushed after a pending FIELD");
                        parent.node.members.push(Member::Field {
                            name,
                            value: Value::Node(node),
                        });
                    }
                    None => stream.tokens.push(Token::Node(node)),
                }
            }
            LexemeKind::Field(name) | LexemeKind::Attribute(name) => {
                let Some(current) = stack.last_mut() else {
                    return Err(Error::MemberOutsideNode { at });
                };
                current.flush_pending();
                if matches!(lexeme.kind, LexemeKind::Field(_)) {
                    current.pending_field = Some(name.clone());
                } else {
                    current.pending_attribute = Some(name.clone());
                }
            }
            LexemeKind::Word | LexemeKind::Mark | LexemeKind::Directive => {
                if !stack.is_empty() {
                    return Err(Error::TokenInsideNode { at });
                }
                flush_leaf(&mut open_leaf, &mut stream);
                let make: fn(Leaf) -> Token = match lexeme.kind {
                    LexemeKind::Word => Token::Word,
                    LexemeKind::Mark => Token::Mark,
                    _ => Token::Directive,
                };
                open_leaf = Some(OpenLeaf {
                    make,
                    consumed_start: lexeme.consumed_start,
                    consumed_end: lexeme.consumed_end,
                    text: None,
                });
            }
            LexemeKind::Text(bytes) => match stack.last_mut() {
                Some(current) => {
                    if let Some(name) = current.pending_field.take() {
                        current.node.members.push(Member::Field {
                            name,
                            value: Value::Text(bytes.clone()),
                        });
                    } else if let Some(name) = current.pending_attribute.take() {
                        current.node.members.push(Member::Attribute {
                            name,
                            text: bytes.clone(),
                        });
                    } else {
                        return Err(Error::BytesOutsideValue { at });
                    }
                }
                None => match open_leaf.as_mut() {
                    Some(leaf) if leaf.text.is_none() => {
                        leaf.text = Some(bytes.clone());
                        leaf.consumed_end = lexeme.consumed_end;
                    }
                    _ => return Err(Error::BytesOutsideValue { at }),
                },
            },
        }
    }
    if let Some(unterminated) = stack.first() {
        return Err(Error::UnterminatedNode {
            opened_at: unterminated.opened_at,
        });
    }
    flush_leaf(&mut open_leaf, &mut stream);
    Ok(stream)
}

/// Trim leading and trailing Unicode `White_Space` code points from a range
/// of `input`. When the slice is not valid UTF-8 only ASCII whitespace is
/// trimmed, so a malformed input still yields a span.
pub(crate) fn trim_whitespace(input: &[u8], range: ByteRange) -> ByteRange {
    let end = range.end.min(input.len());
    let start = range.start.min(end);
    let slice = &input[start..end];
    match std::str::from_utf8(slice) {
        Ok(text) => {
            let trimmed_start = text.trim_start_matches(char::is_whitespace);
            let leading = text.len() - trimmed_start.len();
            let trimmed = trimmed_start.trim_end_matches(char::is_whitespace);
            ByteRange {
                start: start + leading,
                end: start + leading + trimmed.len(),
            }
        }
        Err(_) => {
            let leading = slice.iter().take_while(|b| b.is_ascii_whitespace()).count();
            let trailing = slice[leading..]
                .iter()
                .rev()
                .take_while(|b| b.is_ascii_whitespace())
                .count();
            ByteRange {
                start: start + leading,
                end: end - trailing,
            }
        }
    }
}

#[cfg(test)]
mod tests;
