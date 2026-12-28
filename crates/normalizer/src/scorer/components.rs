//! The span scorer's label encoding: a candidate's quark rendering
//! decomposed into (position, component) tokens. The encoding is the
//! model's input contract (`label_components.json` names it
//! `hss_components v1`), so this walk must reproduce the exporter's
//! encoding bit for bit.
//!
//! Rules, driven by the schema tables of [`night_heron_structure::schema`]:
//! - every node contributes `class:{type}` at its preorder index
//!   (clipped at [`MAXIMUM_NODE_INDEX`]);
//! - a node-valued field contributes `field:{type}.{name}` at the
//!   parent's index and recurses, whatever the field's signature class;
//! - a by-value field enters by value (`field:{type}.{name}:{value}`), a
//!   by-presence field by presence (`field:{type}.{name}`), a field that
//!   is never in the signature not at all (wording twins are one label);
//! - attributes always enter by value (`attr:{name}:{value}`);
//! - undeclared names are label-bearing by presence and counted, never
//!   silently dropped. The encoding looks up per-type fields only, never
//!   [`schema::ATTACHMENT_FIELDS`]: the global attachment fields
//!   (`clitic`, `suffix`, ...) are therefore encoded as undeclared
//!   presence fields, as the exporter encodes them.
//!
//! The `canonical` string is the signature that deduplicates labels: two
//! candidates with equal canonicals are the same label.

use night_heron_quark::{Member, Node, Value};
use night_heron_structure::schema;

/// Preorder node indices clip here.
pub const MAXIMUM_NODE_INDEX: u32 = 24;

/// One candidate's label encoding plus its canonical signature.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EncodedLabel {
    /// The model-facing encoding: (preorder node index, component), for
    /// example `(0, "class:Quantity")`, `(0, "field:Quantity.sign:negative")`.
    pub components: Vec<(u32, String)>,
    /// The deduplication key: equal canonicals are the same label, for
    /// example `<Quantity> @sign negative @integer _ </>`.
    pub canonical: String,
    /// Type names the schema does not declare.
    pub unknown_types: Vec<String>,
    /// Field names (`Type.field`) the schema does not declare for the type.
    pub unknown_fields: Vec<String>,
    /// Attribute names the schema does not declare.
    pub unknown_attributes: Vec<String>,
}

/// The rendering carries a value the encoding cannot represent (a
/// non-UTF-8 by-value field or attribute). The span is not scored: the
/// grammar's choice stands.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("non-UTF-8 value in {0}")]
pub struct EncodeError(pub String);

/// Decompose one candidate's quark rendering (`to_quark(node)`).
pub fn encode(wire: &Node) -> Result<EncodedLabel, EncodeError> {
    let mut encoded = EncodedLabel::default();
    let mut counter: u32 = 0;
    encoded.canonical = walk(wire, &mut encoded, &mut counter)?;
    Ok(encoded)
}

fn text(name: &str, bytes: &[u8]) -> Result<String, EncodeError> {
    std::str::from_utf8(bytes)
        .map(str::to_string)
        .map_err(|_| EncodeError(name.to_string()))
}

fn walk(node: &Node, encoded: &mut EncodedLabel, counter: &mut u32) -> Result<String, EncodeError> {
    let index = (*counter).min(MAXIMUM_NODE_INDEX);
    *counter += 1;
    let type_spec = schema::type_spec_by_name(&node.type_name);
    if type_spec.is_none() {
        encoded.unknown_types.push(node.type_name.clone());
    }
    encoded
        .components
        .push((index, format!("class:{}", node.type_name)));
    let mut canonical_parts = vec![format!("<{}>", node.type_name)];
    // All fields first, then all attributes, each in emission order.
    for member in &node.members {
        let Member::Field { name, value } = member else {
            continue;
        };
        // Per-type fields only: see the module documentation.
        let spec = type_spec.and_then(|spec| spec.fields.iter().find(|field| field.name == *name));
        if spec.is_none() {
            encoded
                .unknown_fields
                .push(format!("{}.{}", node.type_name, name));
        }
        if let Value::Node(child) = value {
            encoded
                .components
                .push((index, format!("field:{}.{}", node.type_name, name)));
            let child_canonical = walk(child, encoded, counter)?;
            canonical_parts.push(format!("@{name} {child_canonical}"));
            continue;
        }
        let signature = spec
            .map(|spec| spec.signature)
            .unwrap_or(schema::SignatureClass::ByPresence);
        match signature {
            // Wording, never in the signature.
            schema::SignatureClass::Never => {}
            schema::SignatureClass::ByValue => {
                let value = text(name, value.text().unwrap_or_default())?;
                encoded.components.push((
                    index,
                    format!("field:{}.{}:{}", node.type_name, name, value),
                ));
                canonical_parts.push(format!("@{name} {value}"));
            }
            // By presence: the value is span text. A recursive field with a
            // text value (a schema-declared node field carrying text) keys on
            // its presence the same way.
            schema::SignatureClass::ByPresence | schema::SignatureClass::Recursive => {
                encoded
                    .components
                    .push((index, format!("field:{}.{}", node.type_name, name)));
                canonical_parts.push(format!("@{name} _"));
            }
        }
    }
    for member in &node.members {
        let Member::Attribute { name, text: bytes } = member else {
            continue;
        };
        if schema::attribute_spec(name).is_none() {
            encoded.unknown_attributes.push(name.clone());
        }
        let value = text(name, bytes)?;
        encoded
            .components
            .push((index, format!("attr:{name}:{value}")));
        canonical_parts.push(format!("~{name} {value}"));
    }
    canonical_parts.push("</>".to_string());
    Ok(canonical_parts.join(" "))
}

#[cfg(test)]
mod tests;
