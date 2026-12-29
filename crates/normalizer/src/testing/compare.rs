//! Comparison helpers for quark nodes and spoken forms:
//! structural equality of quark nodes (single fields
//! order-insensitive, repeated fields order-sensitive, attributes a
//! multiset) and spoken-form normalization.

use std::collections::BTreeMap;

use night_heron_quark as quark;
use night_heron_structure::schema::{self, Cardinality};

/// A node in canonical form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CanonicalNode {
    /// Type name.
    pub type_name: String,
    /// Field name → values in emission order (one for a singular field).
    pub fields: BTreeMap<String, Vec<CanonicalValue>>,
    /// Sorted `(name, value)` pairs.
    pub attributes: Vec<(String, Vec<u8>)>,
}

/// A canonical value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum CanonicalValue {
    /// Text.
    Text(Vec<u8>),
    /// A node.
    Node(CanonicalNode),
}

/// Canonicalize a node: singular fields lose their position, repeated
/// fields keep their relative order, attributes are sorted.
pub fn canonical(node: &quark::Node) -> CanonicalNode {
    let spec = schema::type_spec_by_name(&node.type_name);
    let is_repeated = |name: &str| {
        spec.and_then(|spec| {
            spec.fields
                .iter()
                .chain(schema::ATTACHMENT_FIELDS)
                .find(|field| field.name == name)
                .map(|field| field.cardinality == Cardinality::Repeated)
        })
        .unwrap_or(false)
    };
    let mut fields: BTreeMap<String, Vec<CanonicalValue>> = BTreeMap::new();
    let mut attributes = Vec::new();
    for member in &node.members {
        match member {
            quark::Member::Field { name, value } => {
                let value = match value {
                    quark::Value::Text(text) => CanonicalValue::Text(text.clone()),
                    quark::Value::Node(child) => CanonicalValue::Node(canonical(child)),
                };
                let entry = fields.entry(name.clone()).or_default();
                if is_repeated(name) || entry.is_empty() {
                    entry.push(value);
                } else {
                    // A singular field seen twice: keep both so the mismatch shows.
                    entry.push(value);
                }
            }
            quark::Member::Attribute { name, text } => {
                attributes.push((name.clone(), text.clone()))
            }
        }
    }
    attributes.sort();
    CanonicalNode {
        type_name: node.type_name.clone(),
        fields,
        attributes,
    }
}

/// Structural equality of two nodes.
pub fn structurally_equal(left: &quark::Node, right: &quark::Node) -> bool {
    canonical(left) == canonical(right)
}

/// Structural equality of two streams, token by token.
pub fn streams_structurally_equal(left: &quark::Stream, right: &quark::Stream) -> bool {
    left.tokens.len() == right.tokens.len()
        && left
            .tokens
            .iter()
            .zip(&right.tokens)
            .all(|(a, b)| match (a, b) {
                (quark::Token::Node(a), quark::Token::Node(b)) => structurally_equal(a, b),
                (quark::Token::Word(a), quark::Token::Word(b))
                | (quark::Token::Mark(a), quark::Token::Mark(b))
                | (quark::Token::Directive(a), quark::Token::Directive(b)) => a.text == b.text,
                _ => false,
            })
}

/// Normalize a spoken sentence for comparison: lowercase, hyphens to
/// spaces, punctuation separated from words, whitespace collapsed.
pub fn normalize_spoken(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        // The ASCII hyphen and the U+2010/U+2011/U+2212 glyph family all
        // separate, as the reference `normalize_spoken` does.
        if matches!(c, '-' | '\u{2010}' | '\u{2011}' | '\u{2212}') {
            out.push(' ');
        } else if c.is_alphanumeric() || c.is_whitespace() || c == '\'' {
            out.extend(c.to_lowercase());
        } else {
            out.push(' ');
            out.push(c);
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;
