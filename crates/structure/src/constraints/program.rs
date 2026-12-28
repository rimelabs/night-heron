//! The rules as one Datalog program, evaluated with `ascent`.
//!
//! The input is a structure's facts ([`super::facts`]), the schema's
//! declarations ([`super::declarations`]: which types a field accepts, the
//! digit fields, the conventional chain families, the separator roles, the
//! written orders, the three-part roles), CLDR's units ([`super::units`]:
//! the mixed units, the ratio quantity, currency digits) and the locale's
//! licensed options. Every structural rule is stated here, each code's
//! statements together, in modules by the types they constrain:
//!
//! * `every_node` — SCHEMA, E9, DIGITS, ATTACH;
//! * `quantity` — N1–N5, N7, N8, N10, N12, Q1–Q5, U1, U2;
//! * `identifier` — I1–I4;
//! * `temporal` — T1–T7, B23, N9;
//! * `positions` — S1–S4 (SequencePosition), V1–V4 (IndexVector);
//! * `pairs` — P1–P8, X1;
//! * `intervals` — R1–R6;
//! * `constructions` — B37 (Text), B43, C3, AD1–AD4, B45.
//!
//! This file declares the relations every module reads and the helper
//! relations they share. Each violation carries the invariant's code and
//! a statement of the rule, so a structure is reported with every rule it
//! breaks.
//!
//! Every rule is a principle that holds in every locale. What varies by
//! locale is consulted through the licensed options of a concept
//! ([`super::locale::Concept`]): a value is read as a numeral only in a
//! numeral system the locale licenses, an hour is checked against the
//! clocks it licenses, a written unit against the units the locale's
//! tables list for its form. No rule names a locale or a locale's value,
//! and the closed sets a rule reads are the schema's declarations (chain
//! families, separator roles, written orders, three-part roles) or CLDR's
//! (mixed units, quantities, currency digits).

mod constructions;
mod every_node;
mod identifier;
mod intervals;
mod pairs;
mod positions;
mod quantity;
mod temporal;

use ascent::aggregators::count;
use ascent::ascent;

use super::Rule;
use super::facts::{FactorKind, NodeId, Value};
use super::number::Number;
use crate::vocabulary::{ClosedVocabulary, FiscalPeriod, PairRole};
use constructions::ascending;
use positions::{at_most_3999, octet};
use quantity::positive_without_leading_zero;
pub(super) use temporal::assigns_exactly;
use temporal::{CalendarDate, days_in_month, minute_or_second, season_follows, suffix_agrees};

/// Whether a value is a nonempty run of ASCII digits.
fn ascii_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether a label's word breaks leave a piece empty (`n,,y`, `,ny`) or
/// its escapes are unfinished (`a\`): see [`crate::label`].
fn malformed_label(value: &str) -> bool {
    let label = crate::label::pieces(value);
    label.malformed_escape || (label.pieces.len() > 1 && label.pieces.iter().any(String::is_empty))
}

/// Whether a value is written with zeros only (`0`, `000`): a zero.
fn all_zeros(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c == '0')
}

/// The digits of a run of ASCII digits after its leading zeros
/// ([`crate::digits::significant`]): `007` is `7`, `000` is empty.
fn significant(digits: &str) -> &str {
    &digits[digits.len() - crate::digits::significant(digits.as_bytes()).len()..]
}

/// Compare ordinal suffixes case-insensitively, reading the raised Latin
/// letters in suffixes such as `ˢᵗ`, `ⁿᵈ` and `ᵈᵉ`, and the ordinal
/// indicators `º` and `ª`, at the baseline (`5o` writes `5º`). The written
/// spelling is preserved, and the locale still licenses the suffix.
fn ordinal_suffix_matches(written: &str, licensed: &str) -> bool {
    let baseline = |letter| match letter {
        'ª' => 'a',
        'º' => 'o',
        'ᵈ' | 'ᴰ' => 'd',
        'ᵉ' | 'ᴱ' => 'e',
        'ʰ' | 'ᴴ' => 'h',
        'ⁿ' | 'ᴺ' => 'n',
        'ʳ' | 'ᴿ' => 'r',
        'ˢ' | '꟱' => 's',
        'ᵗ' | 'ᵀ' => 't',
        other => other,
    };
    let written: String = written.chars().map(baseline).collect();
    let licensed: String = licensed.chars().map(baseline).collect();
    written.to_lowercase() == licensed.to_lowercase()
}

ascent! {
  pub struct Program;

  // ------------------------------------------------------------ the facts

  relation node(NodeId, &'static str);
  // `(node, type name)`: a node of a type the schema does not know.
  relation unknown_type(NodeId, Value);
  relation text(NodeId, &'static str, usize, Value);
  relation child(NodeId, &'static str, usize, NodeId);
  relation unit_factor(NodeId, &'static str, usize, usize, FactorKind, Value);
  relation unit_constant(NodeId, &'static str, usize);
  // `(node, field, position, system, digits, fraction)`: the value reads as
  // a numeral of the system, its integer part in ASCII digits, with or
  // without a decimal fraction.
  relation numeral(NodeId, &'static str, usize, Value, Value, bool);
  // `(node, system, value)`: the value of a Quantity that is not a chain,
  // its digits read in the system; no system when none of its fields
  // reads.
  relation number_in(NodeId, Option<Value>, Number);
  // `(node, field, position)`: the value is a unit key.
  relation unit_key(NodeId, &'static str, usize);
  // `(node, field, position)`: the unit key is a known unit.
  relation known_unit(NodeId, &'static str, usize);
  // `(node, field, position, single unit position, quantity)`.
  relation unit_single(NodeId, &'static str, usize, usize, Value);
  // `(node, quantity)`: what the node's unit group measures.
  relation measures(NodeId, Value);
  // `(node, above the line, base unit)`: the unit group's base units.
  relation base_unit(NodeId, bool, Value);
  // `(node, attribute, value)`: a realization hint the node carries.
  relation attribute(NodeId, Value, Value);

  // ----------------------------------------- the schema's declarations

  // A node-valued field that accepts only some types, one fact per type.
  relation accepts(&'static str, &'static str, &'static str);
  // `(type, field)`: a digit field.
  relation digit_field(&'static str, &'static str);
  // `(type, field)`: a field whose labels may mark word breaks.
  relation word_field(&'static str, &'static str);
  // `(unit, family, rank)`: each unit of a chain family with its rank,
  // largest first; the families are CLDR's mixed units and the ontology's
  // conventional chains.
  relation chain_unit(Value, usize, usize);
  // CLDR's quantity of the ratio units, `portion`.
  relation ratio_quantity(Value);
  // The base unit every currency has, and the quantity it measures.
  relation currency_base(Value);
  relation currency_quantity(Value);
  // `(ISO 4217 code, minor digits)`, lowercase as a key writes it: `jpy`
  // has 0.
  relation currency_minor_digits(Value, u32);
  // The Identifier separators that may stand before the first segment, and
  // those that may join a head to the number after it.
  relation leading_separator(Value);
  relation head_separator(Value);
  // The DistributivePair roles that take a third part.
  relation three_part_role(Value);
  // The DistributivePair roles that take two parts or more.
  relation open_part_role(Value);
  // `(written order, field)`: the order assigns the calendar field.
  relation written_order_assigns(Value, &'static str);
  // `(written order, statement)`: what B23 reports for the order.
  relation written_order_statement(Value, &'static str);
  // `(pressure unit, lowest, highest)`: the range each part of a blood
  // pressure written in the unit lies in.
  relation vitals_range(Value, Number, Number);

  // --------------------------------------------- the locale's parameters

  relation licensed_numeral_system(Value);
  relation licensed_clock(Value);
  // An era key whose years count backward (`bc`).
  relation backward_era(Value);
  // `(clock, first hour, last hour, whole hour only)`.
  relation clock_hours(Value, u64, u64, bool);
  relation twelve_hour_clock(Value);
  // `(clock, type, field)`: the clock lets the field carry a fraction.
  relation clock_fraction(Value, &'static str, &'static str);
  // `(run length, window)`: consecutive groups of a licensed grouping that
  // a run of that many digit groups could fill, each distinct run of
  // groups once.
  relation grouping_window(usize, usize);
  // `(window, place, fewest digits, most digits)`.
  relation window_group(usize, usize, usize, usize);
  // `(language, CLDR ordinal category or *, suffix)`.
  relation licensed_ordinal_suffix(Value, Value, Value);
  relation licensed_verse_separator(Value);
  // A written form the locale lists, whitespace removed (`sq ft` is
  // `sqft`).
  relation listed_form(Value);
  // `(written form, unit)`: the locale lists the form as writing the unit.
  relation written_unit(Value, Value);

  // `(node, code, statement)`: the node breaks the rule.
  relation violation(NodeId, Rule, &'static str);

  // ---------------------------------------------------- helper relations

  // The node has the field: a text value or a child.
  relation has(NodeId, &'static str);
  has(n, f) <-- text(n, f, _, _);
  has(n, f) <-- child(n, f, _, _);
  // `(node, field, position)`: one value of the field.
  relation occurrence(NodeId, &'static str, usize);
  occurrence(n, f, i) <-- text(n, f, i, _);
  occurrence(n, f, i) <-- child(n, f, i, _);
  relation later(NodeId, &'static str, usize);
  later(n, f, i) <-- occurrence(n, f, i), occurrence(n, f, j), if j > i;
  relation last(NodeId, &'static str, usize);
  last(n, f, i) <-- occurrence(n, f, i), !later(n, f, i);
  // `(node, field)`: a rule counts the field's values on the node.
  relation counted(NodeId, &'static str);
  // How many values the node has of a counted field, 0 when it has none.
  relation count_of(NodeId, &'static str, usize);
  count_of(n, f, c) <-- counted(n, f), agg c = count() in occurrence(n, f, _);
  relation parent(NodeId, NodeId);
  parent(c, p) <-- child(p, _, _, c);

  // A value read as a numeral of a licensed system (a fraction only where a
  // licensed clock lets the field carry one), by its ASCII digits.
  relation fraction_licensed(&'static str, &'static str);
  fraction_licensed(t, f) <-- licensed_clock(o), clock_fraction(o, t, f);
  relation reading(NodeId, &'static str, usize, Value);
  reading(n, f, i, d.clone()) <-- numeral(n, f, i, s, d, false), licensed_numeral_system(s);
  reading(n, f, i, d.clone()) <--
    numeral(n, f, i, s, d, true), licensed_numeral_system(s), node(n, t), fraction_licensed(t, f);
  relation read(NodeId, &'static str, usize);
  read(n, f, i) <-- reading(n, f, i, _);
  // A text value as the rules read it: its reading when it reads as a
  // numeral of a licensed system, as written otherwise (`٠٥` is `05` in an
  // Arabic locale).
  relation as_read(NodeId, &'static str, usize, Value);
  as_read(n, f, i, d.clone()) <-- reading(n, f, i, d);
  as_read(n, f, i, v.clone()) <-- text(n, f, i, v), !read(n, f, i);
  relation value_of(NodeId, &'static str, usize, u64);
  value_of(n, f, i, v) <-- reading(n, f, i, d), if let Ok(v) = d.parse::<u64>();
  relation valued(NodeId, &'static str, usize);
  valued(n, f, i) <-- value_of(n, f, i, _);
  // A Quantity's value, read in a licensed system.
  relation number(NodeId, Number);
  number(n, x.clone()) <-- number_in(n, system, x), if system.is_none();
  number(n, x.clone()) <-- number_in(n, system, x), if let Some(s) = system, licensed_numeral_system(s);

  relation quantity(NodeId);
  quantity(n) <-- node(n, "Quantity");
  // A quantity's unit group: what its number counts, the unit, each
  // per_unit, the amount on the first and a minor-unit denomination.
  // `5 m`, `5 m/s` and `5¢` (`curr-usd`, `minor`) are in three unit
  // groups.
  relation unit_group_field(&'static str);
  unit_group_field("unit");
  unit_group_field("per_unit");
  unit_group_field("unit_denominator_amount");
  unit_group_field("denomination");
  relation unit_group_value(NodeId, &'static str, usize, Value);
  unit_group_value(n, f, i, v.clone()) <-- quantity(n), text(n, f, i, v), unit_group_field(f);
  // `(a, b)`: two quantities whose unit groups a rule compares.
  relation unit_group_compared(NodeId, NodeId);
  relation unit_groups_differ(NodeId, NodeId);
  unit_groups_differ(a, b) <--
    unit_group_compared(a, b), unit_group_value(a, f, i, v), !unit_group_value(b, f, i, v);
  unit_groups_differ(a, b) <--
    unit_group_compared(a, b), unit_group_value(b, f, i, v), !unit_group_value(a, f, i, v);

  // A calendar field: weekday, day, month, year, decade or century.
  relation calendar_field(&'static str);
  calendar_field("weekday");
  calendar_field("day");
  calendar_field("month");
  calendar_field("year");
  calendar_field("decade");
  calendar_field("century");
  // A TemporalName that names a calendar entity: it has a calendar field.
  relation calendar_name(NodeId);
  calendar_name(n) <-- node(n, "TemporalName"), has(n, f), calendar_field(f);

  // ---------------------------------------------------------- the rules

  include_source!(every_node::every_node_rules);
  include_source!(quantity::quantity_rules);
  include_source!(identifier::identifier_rules);
  include_source!(temporal::temporal_rules);
  include_source!(positions::position_rules);
  include_source!(pairs::pair_rules);
  include_source!(intervals::interval_rules);
  include_source!(constructions::construction_rules);
}

#[cfg(test)]
mod tests;
