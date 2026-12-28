//! The signature: the model's label as a pure function of the structure.
//!
//! Closed text fields enter by value (`name:value`), open text fields by
//! presence (`name`, once per occurrence so repeated fields carry their
//! count), node-valued fields recursively (`name=Child{…}`), derived closed
//! facts by value (`improper`, `segment:digits`, `component:word`,
//! `year:abbreviated`), attachments after the fields, realization never,
//! written-form fields (signature `none`) never. Fields come in the schema's declared order, so two
//! nodes built in different orders agree. A `Sequence` is its items
//! positionally, `+`-joined, inside `Sequence{…}`. Unit factoring on an
//! Interval is a realization choice and is undone before signing.

use std::fmt;

use night_heron_quark as quark;

use crate::marshal::{Factoring, to_quark_with};
use crate::node::{CoreKind, Node};
use crate::schema::{self, SignatureClass};

/// A canonical string; equal strings are one label.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Signature(pub String);

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The signature of a node.
pub fn signature(node: &Node) -> Signature {
    let wire = to_quark_with(node, Factoring::Never);
    let mut out = String::new();
    write_node(&wire, node.kind(), &mut out);
    Signature(out)
}

fn write_node(wire: &quark::Node, kind: Option<CoreKind>, out: &mut String) {
    let Some(kind) = kind else {
        // Unknown type: name, then every field by presence.
        out.push('?');
        out.push_str(&wire.type_name);
        out.push('{');
        let mut first = true;
        for member in &wire.members {
            if let quark::Member::Field { name, value } = member {
                separate(&mut first, out);
                out.push_str(name);
                if let quark::Value::Node(child) = value {
                    out.push('=');
                    write_node(
                        child,
                        schema::type_spec_by_name(&child.type_name).map(|s| s.kind),
                        out,
                    );
                }
            }
        }
        out.push('}');
        return;
    };
    out.push_str(kind.type_name());
    out.push('{');
    let mut first = true;
    if kind == CoreKind::Sequence {
        for member in &wire.members {
            if let quark::Member::Field {
                name,
                value: quark::Value::Node(item),
            } = member
            {
                // A lenient unknown member is never an item.
                if name != "item" {
                    continue;
                }
                if !first {
                    out.push('+');
                }
                first = false;
                write_node(
                    item,
                    schema::type_spec_by_name(&item.type_name).map(|s| s.kind),
                    out,
                );
            }
        }
        out.push('}');
        return;
    }
    for member in &wire.members {
        let quark::Member::Field { name, value } = member else {
            continue;
        };
        let Some(spec) = schema::field_spec(kind, name) else {
            continue;
        };
        match (spec.signature, value) {
            (SignatureClass::Never, _) => {}
            (SignatureClass::ByValue, quark::Value::Text(text)) => {
                separate(&mut first, out);
                out.push_str(name);
                out.push(':');
                out.push_str(&String::from_utf8_lossy(text));
            }
            (SignatureClass::ByPresence, quark::Value::Text(text)) => {
                separate(&mut first, out);
                out.push_str(name);
                if let Some(derived) = derived_fact(kind, name, text, wire) {
                    out.push(':');
                    out.push_str(derived);
                }
            }
            (SignatureClass::Recursive, quark::Value::Node(child)) => {
                separate(&mut first, out);
                out.push_str(name);
                out.push('=');
                write_node(
                    child,
                    schema::type_spec_by_name(&child.type_name).map(|s| s.kind),
                    out,
                );
            }
            // A value of the wrong kind cannot come out of the typed node.
            _ => {}
        }
    }
    out.push('}');
}

fn separate(first: &mut bool, out: &mut String) {
    if !*first {
        out.push(',');
    }
    *first = false;
}

/// Closed facts derived from open values: they enter by value.
fn derived_fact(
    kind: CoreKind,
    field: &str,
    text: &[u8],
    wire: &quark::Node,
) -> Option<&'static str> {
    let all_digits = !text.is_empty() && text.iter().all(u8::is_ascii_digit);
    match (kind, field) {
        (CoreKind::Quantity, "numerator") => {
            let denominator = wire.fields("denominator").next()?.text()?;
            (compare_digit_strings(text, denominator) != std::cmp::Ordering::Less)
                .then_some("improper")
        }
        (CoreKind::Identifier, "segment") => {
            // The kind of the label as written: word breaks are wording.
            let written = crate::label::as_written(&String::from_utf8_lossy(text)).into_bytes();
            let text = written.as_slice();
            let all_digits = !text.is_empty() && text.iter().all(u8::is_ascii_digit);
            Some(if all_digits {
                "digits"
            } else if text.iter().all(|b| b.is_ascii_alphabetic())
                || !text.iter().any(u8::is_ascii_digit)
            {
                "letters"
            } else {
                "mixed"
            })
        }
        (CoreKind::IndexVector, "component") => Some(if all_digits {
            "digits"
        } else if String::from_utf8_lossy(text).chars().count() == 1 {
            "letter"
        } else {
            "word"
        }),
        (CoreKind::TemporalName, "year") => (text.len() == 2).then_some("abbreviated"),
        _ => None,
    }
}

/// Compare two digit strings numerically (leading zeros ignored).
pub(crate) fn compare_digit_strings(left: &[u8], right: &[u8]) -> std::cmp::Ordering {
    use crate::digits::significant;
    let (left, right) = (significant(left), significant(right));
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}

#[cfg(test)]
mod tests;
