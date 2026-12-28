//! The structural invariants as Datalog rules, checked by one checker.
//!
//! Every rule is a Datalog rule of `program`: the single-node rules
//! (fields that go together, mutually exclusive shapes, value patterns,
//! counts) and the relational ones (parent, endpoints, parts, chain links,
//! positions, arithmetic on values, a unit key's factors). The quark schema
//! (`data/structures.json`) declares what the rules read
//! (the types and fields, the digit fields, the conventional chain
//! families, the separator roles, the written orders, the three-part
//! roles), loaded by [`declarations`]; CLDR supplies
//! the units ([`units`]: which units exist, what each measures, the mixed
//! units, currency digits). [`check_in`] turns a structure into facts, adds
//! the declarations as facts, and runs the program once; every violation
//! carries its invariant code.
//!
//! The rules are the structural invariants that
//! need no grammar and no sentence context, each with a stable code (`Q1`,
//! `T3`, …). Priors and licensing rules (whether a
//! scheme is plausible for a shape, which collisions a grammar should
//! prefer) are not here: they are grammar weights or envelope-builder
//! rules, and a well-formed structure is never rejected for being
//! unlikely. [`mutation`] builds the structures that must break each rule.
//!
//! Every rule is a principle that holds in every locale; what varies by
//! locale is a parameter of a [`locale::Locale`], resolved through CLDR's
//! locale inheritance, whose licensed options the program consults.
//! [`check_in`] checks a structure under a locale, [`check_all_in`] every
//! structure of a batch in one run of the program.

mod bcp47;
pub mod declarations;
mod facts;
pub mod locale;
pub mod mutation;
mod number;
pub mod numeral;
mod plural;
mod program;
mod rule;
pub mod units;

use facts::{Facts, NodeId};
use locale::{Concept, Locale, Parameters};
use number::Number;
use program::Program;
pub use rule::{Rule, UnknownRule};
use units::UnitFacts;

use crate::node::Node;

/// One broken rule.
///
/// Example: `{code: Rule::N5, message: "Quantity: magnitude goes with its
/// written form"}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantViolation {
    /// The rule broken.
    pub code: Rule,
    /// The node's type and the rule's statement.
    pub message: String,
}

/// What the schema declares for the rules to read, loaded from its
/// export.
pub use declarations::Schema;

/// Check every rule under a locale, where the eras whose years count
/// backward are `backward_eras` (the grammar's `era_table` keys: en `bc`,
/// `bce`); reports all violations, each once, in node order.
pub fn check_in(
    node: &Node,
    locale: &Locale,
    backward_eras: &[impl AsRef<str>],
) -> Result<(), Vec<InvariantViolation>> {
    check_all_in(std::slice::from_ref(node), locale, backward_eras)
        .pop()
        .expect("one result per structure")
}

/// [`check_in`] for several structures in one evaluation, which shares the
/// program's setup among them, over any sequence of structures (a
/// sentence's candidates across its regions); one result per structure, in
/// order.
pub fn check_all_in<'a>(
    nodes: impl IntoIterator<Item = &'a Node>,
    locale: &Locale,
    backward_eras: &[impl AsRef<str>],
) -> Vec<Result<(), Vec<InvariantViolation>>> {
    let schema = Schema::get();
    let mut facts = Facts::default();
    // The first node of each structure.
    let mut starts = Vec::new();
    for node in nodes {
        starts.push(facts.node.len());
        facts.add(node, schema);
    }
    // No structures, no run: the program's setup alone costs as much as
    // checking a sentence's structures.
    if starts.is_empty() {
        return Vec::new();
    }
    evaluate(facts, &starts, schema, locale, backward_eras)
}

/// Run the program over the facts of several structures, whose first
/// nodes are `starts`.
fn evaluate(
    facts: Facts,
    starts: &[usize],
    schema: &'static Schema,
    locale: &Locale,
    backward_eras: &[impl AsRef<str>],
) -> Vec<Result<(), Vec<InvariantViolation>>> {
    let mut program = Program::default();
    load(&mut program, &facts, schema);
    load_locale(&mut program, &facts, locale);
    program.backward_era = backward_eras
        .iter()
        .map(|era| (era.as_ref().into(),))
        .collect();
    program.run();
    let mut found: Vec<(NodeId, Rule, &'static str)> = program.violation.to_vec();
    // In node order, then by code as written.
    found.sort_by_key(|(node, rule, statement)| (*node, rule.as_str(), *statement));
    found.dedup();
    let mut results: Vec<Vec<InvariantViolation>> = starts.iter().map(|_| Vec::new()).collect();
    for (node, code, statement) in found {
        let structure = starts.partition_point(|start| *start <= node.0) - 1;
        results[structure].push(InvariantViolation {
            code,
            message: format!("{}: {statement}", facts.node[node.0].1),
        });
    }
    results
        .into_iter()
        .map(|violations| {
            if violations.is_empty() {
                Ok(())
            } else {
                Err(violations)
            }
        })
        .collect()
}

fn load(program: &mut Program, facts: &Facts, schema: &'static Schema) {
    program.node = facts.node.clone();
    program.unknown_type = facts.unknown_type.clone();
    program.text = facts.text.clone();
    program.child = facts.child.clone();
    program.unit_factor = facts.unit_factor.clone();
    program.unit_constant = facts.unit_constant.clone();
    program.numeral = facts.numeral.clone();
    program.number_in = facts.number_in.clone();
    program.unit_key = facts.unit_key.clone();
    program.known_unit = facts.known_unit.clone();
    program.unit_single = facts.unit_single.clone();
    program.measures = facts.measures.clone();
    program.base_unit = facts.base_unit.clone();
    program.attribute = facts.attribute.clone();

    program.accepts = schema.accepts.clone();
    program.digit_field = schema.digit_fields.clone();
    program.word_field = schema.word_fields.clone();
    let units = UnitFacts::get();
    let families = units.mixed_units.iter().chain(&schema.chain_families);
    for (family, members) in families.enumerate() {
        for (rank, unit) in members.iter().enumerate() {
            program
                .chain_unit
                .push((unit.as_str().into(), family, rank));
        }
    }
    program.ratio_quantity = vec![(units::RATIO_QUANTITY.into(),)];
    program.currency_quantity = vec![(units.currency_quantity().into(),)];
    program.currency_base = units
        .currency_base()
        .map(|base| (base.into(),))
        .into_iter()
        .collect();
    // The digits of the currencies the structures name.
    for (_, _, _, _, kind, code) in &facts.unit_factor {
        if *kind == facts::FactorKind::Currency
            && let Some(digits) = units.minor_digits.get(&**code)
        {
            program.currency_minor_digits.push((code.clone(), *digits));
        }
    }
    let values = |names: &[String]| names.iter().map(|name| (name.as_str().into(),)).collect();
    program.leading_separator = values(&schema.leading_separators);
    program.head_separator = values(&schema.head_separators);
    program.three_part_role = values(&schema.three_part_roles);
    program.open_part_role = values(&schema.open_part_roles);
    for (unit, (low, high)) in &schema.vitals_ranges {
        let (Some(low), Some(high)) = (
            Number::from_decimal(&low.to_string()),
            Number::from_decimal(&high.to_string()),
        ) else {
            panic!("the schema export's {unit} vitals range is not decimal");
        };
        program.vitals_range.push((unit.as_str().into(), low, high));
    }
    for written in &schema.written_orders {
        let order: facts::Value = written.order.as_str().into();
        program
            .written_order_statement
            .push((order.clone(), written.statement.as_str()));
        for field in &written.fields {
            program.written_order_assigns.push((order.clone(), *field));
        }
    }
}

/// The locale's licensed options and what each means. The groupings, the
/// largest table, are loaded only when a telephone number is there to read
/// them (I2).
fn load_locale(program: &mut Program, facts: &Facts, locale: &Locale) {
    let parameters = Parameters::get();
    let options = |concept| locale.options(concept).map(|option| (option.into(),));
    program.licensed_numeral_system = options(Concept::NumeralSystem).collect();
    program.licensed_clock = options(Concept::Clock).collect();
    program.licensed_verse_separator = options(Concept::VerseSeparator).collect();
    for (name, clock) in &parameters.clock {
        let name: facts::Value = name.as_str().into();
        if let Some((first, last)) = clock.hours {
            program
                .clock_hours
                .push((name.clone(), first, last, clock.whole_hour));
            if clock.twelve_hour {
                program.twelve_hour_clock.push((name.clone(),));
            }
        }
        for (type_name, field) in &clock.fraction {
            if let Some(spec) = crate::schema::type_spec_by_name(type_name)
                && let Some(field) = crate::schema::field_spec(spec.kind, field)
            {
                program
                    .clock_fraction
                    .push((name.clone(), spec.kind.type_name(), field.name));
            }
        }
    }
    for (_, field, _, form) in &facts.text {
        if *field != "unit_written" {
            continue;
        }
        if let Some(units) = locale.units_read(form) {
            program.listed_form.push((form.clone(),));
            for unit in units {
                program
                    .written_unit
                    .push((form.clone(), unit.as_str().into()));
            }
        }
    }
    for option in locale.options(Concept::OrdinalSuffix) {
        if let Some((language, category, suffix)) = locale::ordinal_suffix(option) {
            program
                .licensed_ordinal_suffix
                .push((language.into(), category.into(), suffix.into()));
        }
    }
    let telephone = facts.text.iter().any(|(node, field, _, value)| {
        *field == "scheme" && &**value == "telephone" && facts.node[node.0].1 == "Identifier"
    });
    if telephone {
        let mut windows = std::collections::HashMap::new();
        for option in locale.options(Concept::TelephoneGrouping) {
            let Some(groups) = locale::grouping(option) else {
                continue;
            };
            for length in 1..=groups.len() {
                for window in groups.windows(length) {
                    if windows.contains_key(window) {
                        continue;
                    }
                    let id = windows.len();
                    windows.insert(window.to_vec(), id);
                    program.grouping_window.push((length, id));
                    for (place, &(fewest, most)) in window.iter().enumerate() {
                        program.window_group.push((id, place, fewest, most));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
