//! The verbalizer's `ORDER` table: per type (and key) the spoken field
//! order. Shipped inside the verbalizer FAR as the entry `ORDER`, a byte
//! acceptor of this text (one entry per line, tab-separated):
//!
//! ```text
//! # quark ORDER v1
//! Quantity<TAB>-<TAB>integer numerator denominator magnitude magnitude_written unit decimal_tail
//! TemporalName<TAB>written_order=md<TAB>month day
//! Identifier<TAB>scheme=telephone<TAB>separator+segment
//! ```
//!
//! The key is `-` (the type's default), `field=value` (selected when the
//! node's closed field has that value; the field is emitted first, right
//! after `OPEN`) or `field` (selected when the node carries the field). A
//! slot is one field name or several joined by `+` (emitted interleaved in
//! the node's own emission order). Fields no slot names are appended in
//! schema order; attributes follow every field in the type's declared
//! order; then `CLOSE`. Lookup: a matching value key wins, then a matching
//! presence key, then the default; no entry is `NoReader`.

use night_heron_quark as quark;
use night_heron_structure::schema;

/// The header line the grammar toolchain writes.
pub const HEADER: &str = "# quark ORDER v1";

/// What selects an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderKey {
    /// The type's default entry.
    Default,
    /// Selected when the named closed field has this value.
    Value {
        /// Field.
        field: String,
        /// Value.
        value: String,
    },
    /// Selected when the named field is present.
    Presence {
        /// Field.
        field: String,
    },
}

/// One entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderEntry {
    /// The type.
    pub type_name: String,
    /// The key.
    pub key: OrderKey,
    /// Slots, each a group of field names.
    pub slots: Vec<Vec<String>>,
}

/// The table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OrderTable {
    /// Entries in file order.
    pub entries: Vec<OrderEntry>,
}

/// A node shape the table has no entry for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoReader {
    /// The type.
    pub type_name: String,
    /// The node's field names, space-separated.
    pub shape: String,
}

impl OrderTable {
    /// Parse the text form. The first line must be [`HEADER`], so ORDER data
    /// of another version or none is refused rather than read; after it,
    /// lines starting with `#` and blank lines are skipped.
    pub fn parse(text: &str) -> Result<OrderTable, String> {
        let mut entries = Vec::new();
        let mut lines = text.lines();
        let first = lines.next().unwrap_or("").trim_end_matches('\r');
        if first != HEADER {
            return Err(format!("line 1: expected {HEADER:?}, found {first:?}"));
        }
        for (number, line) in lines.enumerate() {
            let number = number + 1;
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut columns = line.split('\t');
            let (Some(type_name), Some(key), Some(slots)) =
                (columns.next(), columns.next(), columns.next())
            else {
                return Err(format!(
                    "line {}: expected three tab-separated columns",
                    number + 1
                ));
            };
            if columns.next().is_some() {
                return Err(format!(
                    "line {}: expected three tab-separated columns",
                    number + 1
                ));
            }
            if type_name.is_empty() {
                return Err(format!("line {}: empty type name", number + 1));
            }
            let key = if key == "-" {
                OrderKey::Default
            } else if let Some((field, value)) = key.split_once('=') {
                OrderKey::Value {
                    field: field.to_string(),
                    value: value.to_string(),
                }
            } else {
                OrderKey::Presence {
                    field: key.to_string(),
                }
            };
            let slots = slots
                .split(' ')
                .filter(|slot| !slot.is_empty())
                .map(|slot| slot.split('+').map(str::to_string).collect())
                .collect();
            entries.push(OrderEntry {
                type_name: type_name.to_string(),
                key,
                slots,
            });
        }
        Ok(OrderTable { entries })
    }

    /// The text form.
    pub fn to_text(&self) -> String {
        let mut out = String::from(HEADER);
        out.push('\n');
        for entry in &self.entries {
            let key = match &entry.key {
                OrderKey::Default => "-".to_string(),
                OrderKey::Value { field, value } => format!("{field}={value}"),
                OrderKey::Presence { field } => field.clone(),
            };
            let slots: Vec<String> = entry.slots.iter().map(|slot| slot.join("+")).collect();
            out.push_str(&format!(
                "{}\t{key}\t{}\n",
                entry.type_name,
                slots.join(" ")
            ));
        }
        out
    }

    /// The entry for a node: value key, then presence key, then default.
    /// `derived` carries the node's derived fields (`unit_class`), which are
    /// not on the wire but may key an entry.
    pub fn lookup(&self, node: &quark::Node, derived: &[(&str, String)]) -> Option<&OrderEntry> {
        let mut text_fields: Vec<(&str, &[u8])> = node
            .members
            .iter()
            .filter_map(|member| match member {
                quark::Member::Field {
                    name,
                    value: quark::Value::Text(text),
                } => Some((name.as_str(), text.as_slice())),
                _ => None,
            })
            .collect();
        text_fields.extend(
            derived
                .iter()
                .map(|(name, value)| (*name, value.as_bytes())),
        );
        let candidates = || {
            self.entries
                .iter()
                .filter(|entry| entry.type_name == node.type_name)
        };
        candidates()
            .find(|entry| match &entry.key {
                OrderKey::Value { field, value } => text_fields
                    .iter()
                    .any(|(name, text)| name == field && *text == value.as_bytes()),
                _ => false,
            })
            .or_else(|| {
                candidates().find(|entry| match &entry.key {
                    OrderKey::Presence { field } => node.fields(field).next().is_some(),
                    _ => false,
                })
            })
            .or_else(|| candidates().find(|entry| entry.key == OrderKey::Default))
    }

    /// Reorder a node's members (recursively) into the spoken order.
    /// `derive` computes a node's derived fields for the lookup; a key on a
    /// derived field selects the entry without being emitted.
    pub fn apply(
        &self,
        node: &mut quark::Node,
        derive: &dyn Fn(&quark::Node) -> Vec<(&'static str, String)>,
    ) -> Result<(), NoReader> {
        let derived = derive(node);
        let entry = self.lookup(node, &derived).ok_or_else(|| NoReader {
            type_name: node.type_name.clone(),
            shape: node
                .members
                .iter()
                .filter(|member| matches!(member, quark::Member::Field { .. }))
                .map(quark::Member::name)
                .collect::<Vec<_>>()
                .join(" "),
        })?;
        let spec = schema::type_spec_by_name(&node.type_name);
        let members = std::mem::take(&mut node.members);
        let (mut fields, mut attributes): (Vec<quark::Member>, Vec<quark::Member>) = members
            .into_iter()
            .partition(|member| matches!(member, quark::Member::Field { .. }));
        let mut ordered: Vec<quark::Member> = Vec::with_capacity(fields.len() + attributes.len());
        let mut consumed = vec![false; fields.len()];
        if let OrderKey::Value { field, .. } = &entry.key
            && let Some(index) = fields.iter().position(|member| member.name() == field)
        {
            consumed[index] = true;
            ordered.push(fields[index].clone());
        }
        for slot in &entry.slots {
            for (index, member) in fields.iter().enumerate() {
                if !consumed[index] && slot.iter().any(|name| name == member.name()) {
                    consumed[index] = true;
                    ordered.push(member.clone());
                }
            }
        }
        let schema_index = |name: &str| -> usize {
            spec.and_then(|spec| {
                spec.fields
                    .iter()
                    .chain(schema::ATTACHMENT_FIELDS)
                    .position(|field| field.name == name)
            })
            .unwrap_or(usize::MAX)
        };
        let mut leftovers: Vec<(usize, usize)> = fields
            .iter()
            .enumerate()
            .filter(|(index, _)| !consumed[*index])
            .map(|(index, member)| (schema_index(member.name()), index))
            .collect();
        leftovers.sort();
        for (_, index) in leftovers {
            ordered.push(std::mem::replace(
                &mut fields[index],
                quark::Member::Attribute {
                    name: String::new(),
                    text: Vec::new(),
                },
            ));
        }
        let attribute_index = |name: &str| -> usize {
            spec.and_then(|spec| {
                spec.attributes
                    .iter()
                    .position(|attribute| *attribute == name)
            })
            .unwrap_or(usize::MAX)
        };
        attributes.sort_by_key(|member| attribute_index(member.name()));
        ordered.extend(attributes);
        for member in ordered.iter_mut() {
            if let quark::Member::Field {
                value: quark::Value::Node(child),
                ..
            } = member
            {
                self.apply(child, derive)?;
            }
        }
        node.members = ordered;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
