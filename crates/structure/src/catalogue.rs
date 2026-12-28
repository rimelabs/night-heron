//! Catalogue (table) vocabularies the runtime needs to derive fields, and
//! the derivation itself.
//!
//! A grammar ships its catalogues beside its archives as a tables file
//! (`tables.tsv`), UTF-8 text of
//! `table<TAB>key<TAB>class[<TAB>name=value;name=value]` lines under a
//! `# quark TABLES v1` header; the optional fourth column carries
//! per-key attributes (`minor_digits=2`). The one derived field is
//! `Quantity.unit_class`: the catalogue class of `unit`, `none` when there
//! is no unit or the key is not in the catalogue. Attributes feed
//! record-only observations such as [`minor_unit_reading`].

use std::collections::HashMap;

use night_heron_quark as quark;

use crate::vocabulary::{ClosedVocabulary, UnitClass};

/// The header line the grammar toolchain writes; [`Catalogues::parse`]
/// refuses text without it.
pub const TABLES_HEADER: &str = "# quark TABLES v1";

/// The table whose classes become `Quantity.unit_class`.
const UNIT_CATALOGUE: &str = "unit_catalogue";

/// Attribute names the runtime knows how to read; any other name in the
/// fourth column is kept and reported as a load warning (additive format).
/// `minor_digits`: a currency's minor-unit width (`minor_unit_reading`).
/// `dimension`: a measure's dimension class (`length`, `mass`, …), recorded
/// and not validated.
pub const KNOWN_ATTRIBUTES: &[&str] = &["dimension", "minor_digits"];

/// Catalogues by table name: key → class, plus per-key attributes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalogues {
    tables: HashMap<String, HashMap<String, String>>,
    attributes: HashMap<(String, String), Vec<(String, String)>>,
    warnings: Vec<String>,
}

impl Catalogues {
    /// No catalogues: every derived class is `none`.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Parse the tables text. The first line must be [`TABLES_HEADER`], so
    /// TABLES data of another version or none is refused rather than read;
    /// after it, lines starting with `#` and blank lines are skipped. A row
    /// has three or four columns, and a `unit_catalogue` class is empty or a
    /// `unit_class` value. Plain `\t` splitting, no CSV-style quoting: `"`
    /// and `'` are ordinary bytes in keys and attribute values.
    pub fn parse(text: &str) -> Result<Catalogues, String> {
        let mut catalogues = Catalogues::default();
        let mut lines = text.lines();
        let first = lines.next().unwrap_or("").trim_end_matches('\r');
        if first != TABLES_HEADER {
            return Err(format!(
                "line 1: expected {TABLES_HEADER:?}, found {first:?}"
            ));
        }
        for (index, line) in lines.enumerate() {
            let number = index + 1;
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut columns = line.split('\t');
            let (Some(table), Some(key), Some(class)) =
                (columns.next(), columns.next(), columns.next())
            else {
                return Err(format!("line {}: expected table, key, class", number + 1));
            };
            if table == UNIT_CATALOGUE && !class.is_empty() && !UnitClass::VALUES.contains(&class) {
                return Err(format!(
                    "line {}: {table}/{key} class {class:?} is not a unit_class",
                    number + 1
                ));
            }
            catalogues.insert(table, key, class);
            if let Some(pairs) = columns.next().filter(|pairs| !pairs.is_empty()) {
                for pair in pairs.split(';') {
                    let Some((name, value)) = pair.split_once('=') else {
                        return Err(format!(
                            "line {}: attribute {pair:?} is not name=value",
                            number + 1
                        ));
                    };
                    if !KNOWN_ATTRIBUTES.contains(&name) {
                        catalogues.warnings.push(format!(
                            "line {}: unknown attribute {name:?} on {table}/{key} (kept)",
                            number + 1
                        ));
                    }
                    catalogues.insert_attribute(table, key, name, value);
                }
            }
            if columns.next().is_some() {
                return Err(format!(
                    "line {}: expected at most four tab-separated columns",
                    number + 1
                ));
            }
        }
        Ok(catalogues)
    }

    /// Add one per-key attribute.
    pub fn insert_attribute(&mut self, table: &str, key: &str, name: &str, value: &str) {
        self.attributes
            .entry((table.to_string(), key.to_string()))
            .or_default()
            .push((name.to_string(), value.to_string()));
    }

    /// A per-key attribute (`minor_digits`), if the key carries it.
    pub fn attribute(&self, table: &str, key: &str, name: &str) -> Option<&str> {
        self.attributes
            .get(&(table.to_string(), key.to_string()))?
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    }

    /// Load-time warnings (unknown attribute names), never errors.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Add one entry.
    pub fn insert(&mut self, table: &str, key: &str, class: &str) {
        self.tables
            .entry(table.to_string())
            .or_default()
            .insert(key.to_string(), class.to_string());
    }

    /// The class of a key in a table.
    pub fn class_of(&self, table: &str, key: &str) -> Option<&str> {
        self.tables.get(table)?.get(key).map(String::as_str)
    }

    /// Every `(key, class)` of a table, in no order.
    pub fn entries(&self, table: &str) -> impl Iterator<Item = (&str, &str)> {
        self.tables
            .get(table)
            .into_iter()
            .flatten()
            .map(|(key, class)| (key.as_str(), class.as_str()))
    }

    /// Whether a table has any entries.
    pub fn has_table(&self, table: &str) -> bool {
        self.tables
            .get(table)
            .is_some_and(|entries| !entries.is_empty())
    }
}

/// A `unit` anywhere in `node` that the unit catalogue has no key for, of a
/// type whose `unit_class` is derived from it: the class cannot be told, so
/// the node cannot be said by one.
pub fn unknown_unit(node: &quark::Node, catalogues: &Catalogues) -> Option<String> {
    let classed = crate::schema::type_spec_by_name(&node.type_name)
        .is_some_and(|spec| spec.fields.iter().any(|f| f.name == "unit_class"));
    node.fields("unit")
        .next()
        .filter(|_| classed)
        .and_then(quark::Value::text)
        .map(|unit| String::from_utf8_lossy(unit).into_owned())
        .filter(|unit| catalogues.class_of(UNIT_CATALOGUE, unit).is_none())
        .or_else(|| {
            node.children()
                .find_map(|child| unknown_unit(child, catalogues))
        })
}

/// The derived fields of a wire node, `(name, value)`, computed exactly as
/// the grammar toolchain computes them: `unit_class` is the unit catalogue's
/// class for the node's `unit`, `none` for a node without a unit or a key
/// without a class. [`unknown_unit`] finds a unit that is no key.
pub fn derived_fields(node: &quark::Node, catalogues: &Catalogues) -> Vec<(&'static str, String)> {
    let Some(spec) = crate::schema::type_spec_by_name(&node.type_name) else {
        return Vec::new();
    };
    spec.fields
        .iter()
        .filter(|field| field.derived)
        .map(|field| {
            let value = match field.name {
                "unit_class" => node
                    .fields("unit")
                    .next()
                    .and_then(quark::Value::text)
                    .and_then(|unit| {
                        catalogues.class_of(UNIT_CATALOGUE, &String::from_utf8_lossy(unit))
                    })
                    .filter(|class| !class.is_empty())
                    .unwrap_or("none")
                    .to_string(),
                other => unreachable!("no derivation rule for {other}"),
            };
            (field.name, value)
        })
        .collect()
}

/// How a currency amount's decimal tail reads, recorded from the
/// `minor_digits` attribute of the unit's catalogue entry; the reader
/// decides the wording, this only observes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinorUnitReading {
    /// The tail is at most `minor_digits` wide: "four dollars and twenty cents".
    MinorUnit,
    /// The tail is wider than `minor_digits`: a decimal amount, "three point four five six dollars".
    DecimalAmount,
    /// The currency has no `minor_digits`: no minor unit, the tail is a decimal amount.
    NoMinorUnit,
}

/// The minor-unit observation for a wire `Quantity` whose unit is a
/// currency and that has a `decimal_tail`; `None` otherwise. Record only,
/// never a rejection.
pub fn minor_unit_reading(node: &quark::Node, catalogues: &Catalogues) -> Option<MinorUnitReading> {
    if node.type_name != "Quantity" {
        return None;
    }
    let unit = node.fields("unit").next().and_then(quark::Value::text)?;
    let unit = String::from_utf8_lossy(unit);
    if catalogues.class_of(UNIT_CATALOGUE, &unit) != Some(UnitClass::Currency.as_str()) {
        return None;
    }
    let tail = node
        .fields("decimal_tail")
        .next()
        .and_then(quark::Value::text)?;
    let Some(minor_digits) = catalogues.attribute(UNIT_CATALOGUE, &unit, "minor_digits") else {
        return Some(MinorUnitReading::NoMinorUnit);
    };
    let minor_digits: usize = minor_digits.parse().ok()?;
    Some(if tail.len() <= minor_digits {
        MinorUnitReading::MinorUnit
    } else {
        MinorUnitReading::DecimalAmount
    })
}

#[cfg(test)]
mod tests;
