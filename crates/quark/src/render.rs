//! The human-readable rendering: `Display` and `FromStr`.
//!
//! `<Quantity> @integer 4 @decimal_tail 20 @unit curr-usd </> # is % .` —
//! tokens separated by one space; `OPEN(t)` as `<t>`, `CLOSE` as `</>`,
//! `FIELD(f)` as `@f`, `ATTR(a)` as `~a`, `WORD` as `#`, `MARK` as `%`,
//! `DIRECTIVE` as `!`. Text is printed as UTF-8 with the sigils
//! `< @ ~ # % !`, the backslash and whitespace escaped *in the rendering
//! only*; bytes that are not valid UTF-8 print as `\xNN`. An empty text
//! prints as nothing, so `@integer </>` is a field with an empty value.

use std::fmt;
use std::str::FromStr;

use crate::parse::{Lexeme, LexemeKind, parse_lexemes};
use crate::tree::{Leaf, Member, Node, Stream, Token, Value};
use crate::{Error, classify_symbol};

/// A readable-form lexing failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenderError {
    /// A backslash at the end of the text, or `\x` without two hex digits.
    #[error("incomplete escape at character {at}")]
    IncompleteEscape {
        /// Character offset.
        at: usize,
    },
    /// `<…` that is not a well-formed `<Type>` or `</>`.
    #[error("malformed structural item {item:?} at character {at}")]
    MalformedItem {
        /// The offending item.
        item: String,
        /// Character offset.
        at: usize,
    },
}

const SIGILS: &[u8] = b"<@~#%!\\";

/// Escape text for the readable form: the sigils and the backslash get a
/// backslash; whitespace, control characters (below U+0021 and U+007F) and
/// every byte of a value that is not valid UTF-8 become `\xNN` (lowercase hex).
/// Rendering stays injective on malformed values; only well-formed ones parse
/// back.
pub fn escape_text(text: &[u8]) -> String {
    let mut out = String::new();
    let Ok(valid) = std::str::from_utf8(text) else {
        for byte in text {
            out.push_str(&format!("\\x{byte:02x}"));
        }
        return out;
    };
    for c in valid.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '<' | '@' | '~' | '#' | '%' | '!' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_whitespace() || (c as u32) < 0x21 || c == '\u{7f}' => {
                let mut buffer = [0u8; 4];
                for byte in c.encode_utf8(&mut buffer).bytes() {
                    out.push_str(&format!("\\x{byte:02x}"));
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn render_items(stream: &Stream) -> Vec<String> {
    let mut items = Vec::new();
    for token in &stream.tokens {
        render_token(token, &mut items);
    }
    items
}

fn render_token(token: &Token, items: &mut Vec<String>) {
    match token {
        Token::Node(node) => render_node(node, items),
        Token::Word(leaf) => render_leaf("#", leaf, items),
        Token::Mark(leaf) => render_leaf("%", leaf, items),
        Token::Directive(leaf) => render_leaf("!", leaf, items),
    }
}

fn render_leaf(marker: &str, leaf: &Leaf, items: &mut Vec<String>) {
    items.push(marker.to_string());
    if !leaf.text.is_empty() {
        items.push(escape_text(&leaf.text));
    }
}

fn render_node(root: &Node, items: &mut Vec<String>) {
    enum Step<'a> {
        Open(&'a Node),
        Member(&'a Member),
        Close,
    }
    let mut stack = vec![Step::Open(root)];
    while let Some(step) = stack.pop() {
        match step {
            Step::Open(node) => {
                items.push(format!("<{}>", node.type_name));
                stack.push(Step::Close);
                for member in node.members.iter().rev() {
                    stack.push(Step::Member(member));
                }
            }
            Step::Member(Member::Field { name, value }) => {
                items.push(format!("@{name}"));
                match value {
                    Value::Text(text) if !text.is_empty() => items.push(escape_text(text)),
                    Value::Text(_) => {}
                    Value::Node(child) => stack.push(Step::Open(child)),
                }
            }
            Step::Member(Member::Attribute { name, text }) => {
                items.push(format!("~{name}"));
                if !text.is_empty() {
                    items.push(escape_text(text));
                }
            }
            Step::Close => items.push("</>".to_string()),
        }
    }
}

impl fmt::Display for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&render_items(self).join(" "))
    }
}

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut items = Vec::new();
        render_node(self, &mut items);
        f.write_str(&items.join(" "))
    }
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut items = Vec::new();
        render_token(self, &mut items);
        f.write_str(&items.join(" "))
    }
}

/// Lex the readable form into the parser's lexemes.
fn lex_readable(text: &str) -> Result<Vec<Lexeme>, Error> {
    // An item is a maximal run of characters not separated by unescaped
    // whitespace. `escaped` marks whether the first character was escaped
    // (so `\#` is text, not a marker).
    struct Item {
        bytes: Vec<u8>,
        first_escaped: bool,
        at: usize,
    }
    let chars: Vec<char> = text.chars().collect();
    let mut items: Vec<Item> = Vec::new();
    let mut current: Option<Item> = None;
    let mut index = 0usize;
    let hex = |c: char| c.to_digit(16);
    while index < chars.len() {
        let c = chars[index];
        if c.is_whitespace() {
            if let Some(item) = current.take() {
                items.push(item);
            }
            index += 1;
            continue;
        }
        let item = current.get_or_insert_with(|| Item {
            bytes: Vec::new(),
            first_escaped: false,
            at: index,
        });
        if c == '\\' {
            let Some(&next) = chars.get(index + 1) else {
                return Err(RenderError::IncompleteEscape { at: index }.into());
            };
            let first = item.bytes.is_empty();
            match next {
                'n' => item.bytes.push(b'\n'),
                't' => item.bytes.push(b'\t'),
                'r' => item.bytes.push(b'\r'),
                'x' => {
                    let (Some(high), Some(low)) = (
                        chars.get(index + 2).copied().and_then(hex),
                        chars.get(index + 3).copied().and_then(hex),
                    ) else {
                        return Err(RenderError::IncompleteEscape { at: index }.into());
                    };
                    item.bytes.push((high * 16 + low) as u8);
                    index += 2;
                }
                other => {
                    let mut buffer = [0u8; 4];
                    item.bytes
                        .extend_from_slice(other.encode_utf8(&mut buffer).as_bytes());
                }
            }
            if first {
                item.first_escaped = true;
            }
            index += 2;
            continue;
        }
        let mut buffer = [0u8; 4];
        item.bytes
            .extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
        index += 1;
    }
    if let Some(item) = current.take() {
        items.push(item);
    }

    let mut lexemes = Vec::new();
    for item in items {
        let at = item.at;
        let lexeme = |kind| Lexeme {
            kind,
            at,
            consumed_start: 0,
            consumed_end: 0,
        };
        if item.first_escaped {
            crate::parse::check_text(&item.bytes, at)?;
            lexemes.push(lexeme(LexemeKind::Text(item.bytes)));
            continue;
        }
        let first = item.bytes[0];
        if !SIGILS.contains(&first) {
            crate::parse::check_text(&item.bytes, at)?;
            lexemes.push(lexeme(LexemeKind::Text(item.bytes)));
            continue;
        }
        let marker = match first {
            b'#' => Some(LexemeKind::Word),
            b'%' => Some(LexemeKind::Mark),
            b'!' => Some(LexemeKind::Directive),
            _ => None,
        };
        if let Some(marker) = marker {
            lexemes.push(lexeme(marker));
            if item.bytes.len() > 1 {
                crate::parse::check_text(&item.bytes[1..], at + 1)?;
                lexemes.push(Lexeme {
                    kind: LexemeKind::Text(item.bytes[1..].to_vec()),
                    at: at + 1,
                    consumed_start: 0,
                    consumed_end: 0,
                });
            }
            continue;
        }
        let text = String::from_utf8_lossy(&item.bytes).into_owned();
        let kind = match classify_symbol(&text) {
            Some(crate::SymbolKind::Open(name)) => LexemeKind::Open(name.to_string()),
            Some(crate::SymbolKind::Close) => LexemeKind::Close,
            Some(crate::SymbolKind::Field(name)) => LexemeKind::Field(name.to_string()),
            Some(crate::SymbolKind::Attribute(name)) => LexemeKind::Attribute(name.to_string()),
            Some(crate::SymbolKind::Word) => LexemeKind::Word,
            Some(crate::SymbolKind::Mark) => LexemeKind::Mark,
            Some(crate::SymbolKind::Directive) => LexemeKind::Directive,
            None => return Err(RenderError::MalformedItem { item: text, at }.into()),
        };
        lexemes.push(lexeme(kind));
    }
    Ok(lexemes)
}

impl FromStr for Stream {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let lexemes = lex_readable(text)?;
        parse_lexemes(&lexemes, None)
    }
}

impl FromStr for Node {
    type Err = Error;

    /// Parses exactly one node (V mode): [`Error::EmptyStream`],
    /// [`Error::MultipleRoots`] or [`Error::RootNotNode`] otherwise.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut stream: Stream = text.parse()?;
        match stream.tokens.len() {
            0 => Err(Error::EmptyStream),
            1 => match stream.tokens.pop() {
                Some(Token::Node(node)) => Ok(node),
                _ => Err(Error::RootNotNode),
            },
            _ => Err(Error::MultipleRoots),
        }
    }
}

#[cfg(test)]
mod tests;
