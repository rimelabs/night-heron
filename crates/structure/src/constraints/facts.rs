//! A structure as facts: every node with its type, every text value and
//! child with the field and position it fills, and the facts about values
//! the rules read (the factors and single units of a unit key, what a unit
//! group measures, a value read as a numeral, a quantity's exact numeric
//! value). A numeral
//! is read in whatever system writes it; which systems the locale licenses
//! is the program's to decide.
//!
//! The facts come from the typed structure's wire form with every shared
//! unit distributed (`Factoring::Never`), so the rules see one canonical
//! tree whatever factoring the input was written in.

use std::collections::HashMap;
use std::rc::Rc;

use night_heron_quark as quark;

use super::declarations::Schema;
use super::locale::Parameters;
use super::number::Number;
use super::numeral::Numerals;
use super::units::{BaseUnit, UnitFacts};
use crate::marshal::{Factoring, Strictness, from_quark, to_quark_with};
use crate::node::{Core, Node};
use crate::schema::{self, ValueKind, Vocabulary};
use crate::unit::{Unit, UnitFactor};

/// A text value.
pub type Value = Rc<str>;

/// A node, by preorder position over every structure checked together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub usize);

/// The kind of one factor of a unit key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FactorKind {
    /// `curr-usd`.
    Currency,
    /// `xxx-person`.
    PrivateUse,
    /// A run of CLDR units, `kilowatt-hour`.
    Cldr,
}

/// The facts of one structure.
#[derive(Debug, Default)]
pub struct Facts {
    /// `(node, type)`; a type the schema does not know is `Unknown`, with no
    /// further facts but its name.
    pub node: Vec<(NodeId, &'static str)>,
    /// `(node, type name)` for a node of a type the schema does not know:
    /// `<Foo>` is `Foo`.
    pub unknown_type: Vec<(NodeId, Value)>,
    /// `(node, field, position, value)`: the position counts the field's
    /// values in written order from 0.
    pub text: Vec<(NodeId, &'static str, usize, Value)>,
    /// `(parent, field, position, child)`.
    pub child: Vec<(NodeId, &'static str, usize, NodeId)>,
    /// `(node, field, position, factor position, kind, name)` for a unit
    /// key: `curr-usd` is one currency factor named `usd`.
    pub unit_factor: Vec<(NodeId, &'static str, usize, usize, FactorKind, Value)>,
    /// `(node, field, position)`: the unit key divides by a unit constant
    /// (`part-per-1e6`).
    pub unit_constant: Vec<(NodeId, &'static str, usize)>,
    /// `(node, field, position)`: the value is a unit key.
    pub unit_key: Vec<(NodeId, &'static str, usize)>,
    /// `(node, field, position)`: the unit key is known, a product of CLDR
    /// units, currencies CLDR knows and listed private-use units.
    pub known_unit: Vec<(NodeId, &'static str, usize)>,
    /// `(node, field, position, single unit position, quantity)` for each
    /// single unit of a known key: `square-meter` is one single unit of
    /// quantity `area`.
    pub unit_single: Vec<(NodeId, &'static str, usize, usize, Value)>,
    /// `(node, quantity)`: what the node's unit group measures, its unit
    /// over its `per_unit`s, when every key of it is known.
    pub measures: Vec<(NodeId, Value)>,
    /// `(node, above, base unit)`: a base unit of the node's unit group,
    /// above the line or below it, before cancelling (`$/€` has the
    /// currency on both sides).
    pub base_unit: Vec<(NodeId, bool, Value)>,
    /// `(node, field, position, system, digits, fraction)`: the value reads
    /// as a numeral of the system, its integer part in ASCII digits
    /// (`٠٥` is arab `05`), with or without a decimal fraction.
    pub numeral: Vec<(NodeId, &'static str, usize, Value, Value, bool)>,
    /// `(node, system, value)`: the numeric value of a Quantity that is not
    /// a chain, its numeral fields read in the system, when they read in one;
    /// no system when none of its fields reads.
    pub number_in: Vec<(NodeId, Option<Value>, Number)>,
    /// `(node, attribute, value)`: a realization hint the node carries
    /// (`~separator_reading spoken`).
    pub attribute: Vec<(NodeId, Value, Value)>,
}

impl Facts {
    /// Add the facts of one more structure; its nodes are numbered after
    /// those already added.
    pub fn add(&mut self, node: &Node, schema: &Schema) {
        self.walk(&to_quark_with(node, Factoring::Never), schema);
    }

    fn walk(&mut self, wire: &quark::Node, schema: &Schema) -> NodeId {
        let id = NodeId(self.node.len());
        let Some(spec) = schema::type_spec_by_name(&wire.type_name) else {
            self.node.push((id, "Unknown"));
            self.unknown_type.push((id, wire.type_name.as_str().into()));
            return id;
        };
        let type_name = spec.kind.type_name();
        self.node.push((id, type_name));
        let numerals = &Parameters::get().numerals;
        let mut positions: HashMap<&'static str, usize> = HashMap::new();
        // The unit group's keys, each marked whether it is the unit (above
        // the line) or a `per_unit`.
        let mut unit_keys: Vec<(bool, Value)> = Vec::new();
        for member in &wire.members {
            let (name, value) = match member {
                quark::Member::Field { name, value } => (name, value),
                quark::Member::Attribute { name, text } => {
                    self.attribute.push((
                        id,
                        name.as_str().into(),
                        String::from_utf8_lossy(text).into(),
                    ));
                    continue;
                }
            };
            let Some(field) = schema::field_spec(spec.kind, name).or_else(|| {
                schema::ATTACHMENT_FIELDS
                    .iter()
                    .find(|field| field.name == name)
            }) else {
                continue;
            };
            let position = positions.entry(field.name).or_default();
            let index = *position;
            *position += 1;
            match value {
                quark::Value::Text(bytes) => {
                    let value: Value = String::from_utf8_lossy(bytes).into();
                    let (_, written) =
                        sign_and_digits(schema.is_signed_field(type_name, name), &value);
                    if let Some(reading) = numerals.read(written) {
                        self.numeral.push((
                            id,
                            field.name,
                            index,
                            reading.system.into(),
                            reading.digits.into(),
                            reading.fraction,
                        ));
                    }
                    if field.value == ValueKind::Text(Vocabulary::Table("unit_catalogue")) {
                        self.unit(id, field.name, index, &value);
                        unit_keys.push((field.name == "unit", value.clone()));
                    }
                    self.text.push((id, field.name, index, value));
                }
                quark::Value::Node(child) => {
                    let child = self.walk(child, schema);
                    self.child.push((id, field.name, index, child));
                }
            }
        }
        self.unit_group(id, &unit_keys);
        if type_name == "Quantity"
            && let Some((system, folded)) = numerals_folded(wire, type_name, schema, numerals)
            && let Ok(Node {
                core: Core::Quantity(quantity),
                ..
            }) = from_quark(&folded, Strictness::Lenient)
            && let Some(value) = Number::of_quantity(&quantity)
        {
            self.number_in.push((id, system.map(Value::from), value));
        }
        id
    }

    fn unit(&mut self, id: NodeId, field: &'static str, index: usize, key: &str) {
        self.unit_key.push((id, field, index));
        let units = UnitFacts::get();
        if let Some(singles) = units.single_units(key) {
            self.known_unit.push((id, field, index));
            for (position, single) in singles.iter().enumerate() {
                self.unit_single.push((
                    id,
                    field,
                    index,
                    position,
                    units.quantity(&single.base).into(),
                ));
            }
        }
        let Some(unit) = Unit::parse(key) else {
            return;
        };
        for (position, factor) in unit.factors.iter().enumerate() {
            let (kind, name) = match factor {
                UnitFactor::Currency { code, .. } => (FactorKind::Currency, code),
                UnitFactor::PrivateUse { name, .. } => (FactorKind::PrivateUse, name),
                UnitFactor::Cldr(units) => (FactorKind::Cldr, units),
            };
            self.unit_factor
                .push((id, field, index, position, kind, name.as_str().into()));
        }
        if unit.per_constant.is_some() {
            self.unit_constant.push((id, field, index));
        }
    }

    /// What the node's unit group measures and its base units, when the
    /// node has a unit or a `per_unit` and every key of the group is known.
    fn unit_group(&mut self, id: NodeId, keys: &[(bool, Value)]) {
        let units = UnitFacts::get();
        if keys.is_empty() {
            return;
        }
        let mut base = BaseUnit::default();
        for (above, key) in keys {
            let Some(singles) = units.single_units(key) else {
                return;
            };
            for single in singles {
                base.multiply(&single.base, if *above { 1 } else { -1 });
            }
        }
        self.measures.push((id, units.quantity(&base).into()));
        for (above, side) in [(true, &base.numerator), (false, &base.denominator)] {
            for unit in side.keys() {
                self.base_unit.push((id, above, unit.as_str().into()));
            }
        }
    }
}

/// The node with its numeral fields read in ASCII digits, and the one
/// system they read in, if any reads; `None` when they read in several, or
/// a fraction stands where a digit field is.
fn numerals_folded(
    wire: &quark::Node,
    type_name: &'static str,
    schema: &Schema,
    numerals: &Numerals,
) -> Option<(Option<String>, quark::Node)> {
    let mut system: Option<String> = None;
    let mut folded = wire.clone();
    for member in &mut folded.members {
        let quark::Member::Field {
            name,
            value: quark::Value::Text(bytes),
        } = member
        else {
            continue;
        };
        if !schema.is_digit_field(type_name, name) {
            continue;
        }
        let text = String::from_utf8_lossy(bytes).into_owned();
        let (sign, written) = sign_and_digits(schema.is_signed_field(type_name, name), &text);
        let Some(reading) = numerals.read(written) else {
            continue;
        };
        if reading.fraction || system.as_ref().is_some_and(|s| *s != reading.system) {
            return None;
        }
        *bytes = format!("{sign}{}", reading.digits).into_bytes();
        system = Some(reading.system);
    }
    Some((system, folded))
}

/// A digit field's sign and digits: where the field is `signed`
/// ([`Schema::is_signed_field`]), a leading minus is its sign (`10−14` is
/// power `-14`); every other digit field is digits alone.
fn sign_and_digits(signed: bool, text: &str) -> (&'static str, &str) {
    match text.strip_prefix('-') {
        Some(rest) if signed => ("-", rest),
        _ => ("", text),
    }
}
