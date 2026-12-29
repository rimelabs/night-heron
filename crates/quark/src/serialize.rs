//! Tree to labels: the verbalizer's input, and the inverse of [`parse`](crate::parse).

use crate::symbols::SymbolKind;
use crate::tree::{Member, Node, Stream, Token, Value};
use crate::{Error, Label, SymbolTable};

/// Serialize a whole stream. Every name must be in the symbol table;
/// `parse(serialize(stream)) == stream.without_spans()`.
pub fn serialize(stream: &Stream, symbols: &SymbolTable) -> Result<Vec<Label>, Error> {
    let mut out = Vec::new();
    for token in &stream.tokens {
        match token {
            Token::Node(node) => push_node(node, symbols, &mut out)?,
            Token::Word(leaf) => {
                out.push(required(symbols, SymbolKind::Word)?);
                push_text(&leaf.text, &mut out)?;
            }
            Token::Mark(leaf) => {
                out.push(required(symbols, SymbolKind::Mark)?);
                push_text(&leaf.text, &mut out)?;
            }
            Token::Directive(leaf) => {
                out.push(required(symbols, SymbolKind::Directive)?);
                push_text(&leaf.text, &mut out)?;
            }
        }
    }
    Ok(out)
}

/// Serialize one node, `OPEN … CLOSE`.
pub fn serialize_node(node: &Node, symbols: &SymbolTable) -> Result<Vec<Label>, Error> {
    let mut out = Vec::new();
    push_node(node, symbols, &mut out)?;
    Ok(out)
}

fn required(symbols: &SymbolTable, kind: SymbolKind<'_>) -> Result<Label, Error> {
    let name = kind.symbol_name();
    let label = symbols
        .label(&name)
        .ok_or_else(|| Error::UnknownName { name: name.clone() })?;
    // The name must resolve to a label of the kind asked for: a type named
    // `WORD`, `epsilon` or `0x41` resolves to a token, epsilon or byte label.
    if symbols.kind(label) != Some(kind) {
        let expected = match kind {
            SymbolKind::Open(_) => "type",
            SymbolKind::Field(_) => "field",
            SymbolKind::Attribute(_) => "attribute",
            _ => "token",
        };
        return Err(Error::ReservedName { name, expected });
    }
    Ok(label)
}

/// Emits a text value after checking it against the rules the parser
/// applies (no NUL, valid UTF-8, no whitespace), so a hand-built tree that
/// serializes also parses back. `at` in an error is the byte offset within
/// the value for a NUL, and 0 for the whole-value checks.
fn push_text(text: &[u8], out: &mut Vec<Label>) -> Result<(), Error> {
    crate::parse::check_text(text, 0)?;
    out.extend(text.iter().map(|&byte| Label::from(byte)));
    Ok(())
}

/// Iterative pre-order emission with an explicit work stack, so a tree as
/// deep as the parser accepts serializes without recursion.
fn push_node(root: &Node, symbols: &SymbolTable, out: &mut Vec<Label>) -> Result<(), Error> {
    enum Step<'a> {
        Open(&'a Node),
        Member(&'a Member),
        Close,
    }
    let close = required(symbols, SymbolKind::Close)?;
    let mut stack = vec![Step::Open(root)];
    while let Some(step) = stack.pop() {
        match step {
            Step::Open(node) => {
                out.push(required(symbols, SymbolKind::Open(&node.type_name))?);
                stack.push(Step::Close);
                for member in node.members.iter().rev() {
                    stack.push(Step::Member(member));
                }
            }
            Step::Member(Member::Field { name, value }) => {
                out.push(required(symbols, SymbolKind::Field(name))?);
                match value {
                    Value::Text(text) => push_text(text, out)?,
                    Value::Node(child) => stack.push(Step::Open(child)),
                }
            }
            Step::Member(Member::Attribute { name, text }) => {
                out.push(required(symbols, SymbolKind::Attribute(name))?);
                push_text(text, out)?;
            }
            Step::Close => out.push(close),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
