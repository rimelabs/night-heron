//! The tables the rules read, from the embedded schema JSON export
//! (`data/structures.json`): which
//! node-valued fields accept which types, which fields are digit fields,
//! which fields hold words run together and the electronic kinds whose
//! labels are such words, the conventional chain families, the Identifier
//! separators by role, the fields each written order assigns, the roles
//! that take a third part, the range of a blood pressure in each
//! pressure unit, and what a node or a field value reads that the text does
//! not write. The rules themselves live in `super::program`; the schema
//! declares, the program states.

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

use serde::Deserialize;

use crate::schema;

/// The schema's JSON export.
const STRUCTURES_JSON: &str = include_str!("../../data/structures.json");

/// A written order and the calendar fields it assigns.
///
/// Example: `{order: "md", fields: ["day", "month"], statement:
/// "written_order md assigns exactly day, month"}`.
#[derive(Debug)]
pub struct WrittenOrder {
    /// The written order (`dmy`).
    pub order: String,
    /// The calendar fields it assigns, of day, month and year.
    pub fields: Vec<&'static str>,
    /// The rule it states, reported with a violation (B23).
    pub statement: String,
}

/// The declarations of the schema export.
#[derive(Debug)]
pub struct Schema {
    /// Node-valued fields restricted to some types, with each type they
    /// accept: `(Address, street, Street)`.
    pub accepts: Vec<(&'static str, &'static str, &'static str)>,
    /// The digit fields, by type: `(Quantity, integer)`.
    pub digit_fields: Vec<(&'static str, &'static str)>,
    /// The fields whose values are labels that may be written with their
    /// words run together, by type: `(Identifier, username)`.
    pub word_fields: Vec<(&'static str, &'static str)>,
    /// The Identifier electronic kinds whose labels are words run together,
    /// which the text normalizer splits at their word breaks: `email`.
    pub labels_are_words: Vec<String>,
    /// The conventional chain families CLDR's mixed units lack, each
    /// largest unit first.
    pub chain_families: Vec<Vec<String>>,
    /// The Identifier separators that may stand before the first segment.
    pub leading_separators: Vec<String>,
    /// The Identifier separators that may join a head to the number after
    /// it.
    pub head_separators: Vec<String>,
    /// The DistributivePair roles that take a third part.
    pub three_part_roles: Vec<String>,
    /// The DistributivePair roles that take two parts or more.
    pub open_part_roles: Vec<String>,
    /// Every written order with the fields it assigns.
    pub written_orders: Vec<WrittenOrder>,
    /// The range each part of a blood pressure lies in, by the unit
    /// catalogue key of its pressure unit: `millimeter-ofhg` is (30, 300).
    pub vitals_ranges: BTreeMap<String, (f64, f64)>,
    digit_field_set: HashSet<(&'static str, &'static str)>,
    /// The digit fields a minus may open: `(Quantity, power)`.
    signed_field_set: HashSet<(&'static str, &'static str)>,
}

impl Schema {
    /// The declarations of the embedded schema export.
    pub fn get() -> &'static Schema {
        static SCHEMA: OnceLock<Schema> = OnceLock::new();
        SCHEMA.get_or_init(|| {
            Schema::from_export(STRUCTURES_JSON)
                .unwrap_or_else(|error| panic!("the embedded schema export: {error}"))
        })
    }

    /// The declarations of a schema export.
    pub fn from_export(json: &str) -> Result<Schema, String> {
        let export: Export = serde_json::from_str(json).map_err(|error| error.to_string())?;
        let mut accepts = Vec::new();
        let mut digit_fields = Vec::new();
        let mut word_fields = Vec::new();
        let mut signed_field_set = HashSet::new();
        for (type_name, spec) in &export.quark.types {
            let type_name = static_type_name(type_name)?;
            for (field_name, field) in &spec.fields {
                let field_name = static_field_name(type_name, field_name)?;
                if field.digits {
                    digit_fields.push((type_name, field_name));
                }
                if field.signed {
                    signed_field_set.insert((type_name, field_name));
                }
                if field.words {
                    word_fields.push((type_name, field_name));
                }
                if let Some(accepted) = field
                    .value
                    .strip_prefix("node:")
                    .filter(|names| *names != "any")
                {
                    for accepted in accepted.split('|') {
                        if !export.quark.types.contains_key(accepted) {
                            return Err(format!(
                                "{type_name}.{field_name} accepts {accepted:?}, which the export does not declare"
                            ));
                        }
                        accepts.push((type_name, field_name, static_type_name(accepted)?));
                    }
                }
            }
        }
        let mut written_orders = Vec::new();
        for (order, fields) in &export.quark.written_order_fields {
            let fields = fields
                .iter()
                .map(|field| static_field_name("TemporalName", field))
                .collect::<Result<Vec<_>, _>>()?;
            written_orders.push(WrittenOrder {
                statement: super::program::assigns_exactly(order, &fields),
                order: order.clone(),
                fields,
            });
        }
        Ok(Schema {
            digit_field_set: digit_fields.iter().copied().collect(),
            accepts,
            digit_fields,
            word_fields,
            labels_are_words: export.quark.labels_are_words,
            chain_families: export.quark.chain_families,
            leading_separators: export.quark.identifier_separators.leading,
            head_separators: export.quark.identifier_separators.after_head,
            three_part_roles: export.quark.three_part_roles,
            open_part_roles: export.quark.open_part_roles,
            written_orders,
            vitals_ranges: export
                .quark
                .vitals_ranges
                .into_iter()
                .map(|(unit, range)| (unit, (range.from, range.to)))
                .collect(),
            signed_field_set,
        })
    }

    /// Whether the field of the type is a digit field.
    pub fn is_digit_field(&self, type_name: &str, field: &str) -> bool {
        self.digit_field_set.contains(&(type_name, field))
    }

    /// Whether a minus may open the value of the digit field of the type
    /// (`10−14` is `Quantity.power` `-14`).
    pub fn is_signed_field(&self, type_name: &str, field: &str) -> bool {
        self.signed_field_set.contains(&(type_name, field))
    }
}

/// The schema's name for a type.
fn static_type_name(name: &str) -> Result<&'static str, String> {
    schema::type_spec_by_name(name)
        .map(|spec| spec.kind.type_name())
        .ok_or_else(|| format!("unknown type {name:?}"))
}

/// The schema's name for a field of the type.
fn static_field_name(type_name: &'static str, name: &str) -> Result<&'static str, String> {
    schema::type_spec_by_name(type_name)
        .and_then(|spec| schema::field_spec(spec.kind, name))
        .map(|field| field.name)
        .ok_or_else(|| format!("unknown field {name:?} on {type_name}"))
}

#[derive(Deserialize)]
struct Export {
    quark: Quark,
}

#[derive(Deserialize)]
struct Quark {
    types: BTreeMap<String, TypeJson>,
    chain_families: Vec<Vec<String>>,
    identifier_separators: SeparatorsJson,
    written_order_fields: BTreeMap<String, Vec<String>>,
    three_part_roles: Vec<String>,
    open_part_roles: Vec<String>,
    labels_are_words: Vec<String>,
    vitals_ranges: BTreeMap<String, RangeJson>,
}

#[derive(Deserialize)]
struct RangeJson {
    from: f64,
    to: f64,
}

#[derive(Deserialize)]
struct SeparatorsJson {
    leading: Vec<String>,
    after_head: Vec<String>,
}

#[derive(Deserialize)]
struct TypeJson {
    fields: BTreeMap<String, FieldJson>,
}

#[derive(Deserialize)]
struct FieldJson {
    value: String,
    #[serde(default)]
    digits: bool,
    #[serde(default)]
    words: bool,
    #[serde(default)]
    signed: bool,
}

#[cfg(test)]
mod tests;
