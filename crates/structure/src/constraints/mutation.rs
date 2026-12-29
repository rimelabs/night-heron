//! Structures built to break one rule each, to show that the checker
//! refuses what each rule forbids.
//!
//! [`mutations`] builds, from a structure the checker accepts, structures
//! that must break one rule each by undoing what the rule requires:
//! dropping a field it requires, adding one it forbids, pushing a count out
//! of bounds, unpairing parallel lists, adding a second shape. [`EDITS`]
//! says, per code, which edits must break it; it is written apart from the
//! program, so the program is tested against an independent statement of
//! what each rule forbids. For each principle that consults a locale
//! parameter, [`parameter_mutations`] writes values no licensed option
//! allows: no option of any locale, or, for the agreement of an ordinal
//! suffix, none of the locale the structures are checked under.

use std::collections::{BTreeMap, BTreeSet};

use night_heron_quark as quark;

use super::Rule;
use super::declarations::Schema;
use super::locale::{self, Concept, Locale, Parameters};
use crate::marshal::{Factoring, Strictness, from_quark, to_quark_with};

/// A structure built to break one rule.
#[derive(Debug, Clone)]
pub struct Mutation {
    /// The rule the structure must be reported under.
    pub code: Rule,
    /// How it was built: `drop unit_written`, `add numerator`.
    pub operator: String,
    /// The structure.
    pub wire: quark::Node,
}

/// Field values seen in valid structures, by type and field, to add a
/// field a rule forbids.
#[derive(Debug, Clone, Default)]
pub struct Donors {
    values: BTreeMap<(String, String), quark::Value>,
}

impl Donors {
    /// Record every field value of a structure (in its distributed form).
    pub fn add(&mut self, wire: &quark::Node) {
        let Some(canonical) = canonical(wire) else {
            return;
        };
        let mut stack = vec![&canonical];
        while let Some(node) = stack.pop() {
            for member in &node.members {
                if let quark::Member::Field { name, value } = member {
                    self.values
                        .entry((node.type_name.clone(), name.clone()))
                        .or_insert_with(|| value.clone());
                    if let quark::Value::Node(child) = value {
                        stack.push(child);
                    }
                }
            }
        }
    }

    fn get(&self, type_name: &str, field: &str) -> Option<&quark::Value> {
        self.values.get(&(type_name.to_string(), field.to_string()))
    }
}

/// The structure in its distributed form, as the rules see it; `None` when
/// it does not marshal.
fn canonical(wire: &quark::Node) -> Option<quark::Node> {
    from_quark(wire, Strictness::Strict)
        .ok()
        .map(|node| to_quark_with(&node, Factoring::Never))
}

/// Every structure that breaks one rule by undoing one of its
/// requirements ([`EDITS`]) on one node of `wire`, then every one
/// [`parameter_mutations`] builds under `locale`. Other value patterns are
/// not mutated: a value that breaks one is written by hand. An edit that
/// marshalling undoes (an abbreviated end completed again from the start)
/// is no mutation and is left out.
pub fn mutations(wire: &quark::Node, donors: &Donors, locale: &Locale) -> Vec<Mutation> {
    let mut out = rule_mutations(wire, donors);
    out.extend(parameter_mutations(wire, locale));
    out
}

/// Whether an edit survives marshalling unchanged.
fn survives(mutated: &quark::Node) -> bool {
    canonical(mutated).is_none_or(|marshalled| sorted(&marshalled) == sorted(mutated))
}

/// The value of every option of a concept any locale sets.
fn options_anywhere(concept: Concept) -> BTreeSet<&'static str> {
    let parameters = Parameters::get();
    parameters
        .sets
        .iter()
        .filter(|(_, parameter, ..)| parameters.parameters[parameter].concept == concept)
        .map(|(_, _, option, _)| option.as_str())
        .collect()
}

/// Every structure that breaks a principle consulting a locale parameter
/// on one node of `wire`, written with a value no licensed option allows:
///
/// * DIGITS: a digit field written in two numeral systems (`1٢`);
/// * T4: an hour past every clock (25), 24 past the whole hour, 13 with a
///   meridiem, a minute or a second of 60;
/// * T3: a day of 32, read in any numeral system;
/// * N9 and S4: a suffix no language writes, and a suffix that disagrees
///   with the value under every option of `locale`;
/// * V4: a verse separator no locale licenses;
/// * I1: a first separator that neither leads nor joins a head;
/// * I2: a telephone number written whole in more digits than any plan's
///   longest group;
/// * P5: a vitals pair beyond every pressure unit's range, and one that
///   ascends.
pub fn parameter_mutations(wire: &quark::Node, locale: &Locale) -> Vec<Mutation> {
    let Some(distributed) = canonical(wire) else {
        return Vec::new();
    };
    let schema = Schema::get();
    let parameters = Parameters::get();
    let suffixes = options_anywhere(Concept::OrdinalSuffix);
    let unwritten_suffix = ["zz", "zzz", "zzzz"]
        .into_iter()
        .find(|candidate| {
            !suffixes.iter().any(|option| {
                locale::ordinal_suffix(option)
                    .is_some_and(|(_, _, suffix)| suffix.eq_ignore_ascii_case(candidate))
            })
        })
        .expect("a suffix no language writes");
    let verse_separators = options_anywhere(Concept::VerseSeparator);
    let longest_group = options_anywhere(Concept::TelephoneGrouping)
        .iter()
        .filter_map(|option| locale::grouping(option))
        .flatten()
        .map(|(_, most)| most)
        .max()
        .unwrap_or_default();
    let last_hour = |twelve_hour_only: bool| {
        parameters
            .clock
            .values()
            .filter(|clock| clock.twelve_hour || !twelve_hour_only)
            .filter_map(|clock| clock.hours.map(|(_, last)| last))
            .max()
            .unwrap_or_default()
    };
    let past_every_clock = (last_hour(false) + 1).to_string();
    let past_every_twelve_hour_clock = (last_hour(true) + 1).to_string();
    let highest_pressure = schema
        .vitals_ranges
        .values()
        .map(|(_, high)| *high)
        .fold(0.0, f64::max);
    // A suffix of the locale that none of its options admits for the
    // number.
    let disagreeing = |number: u64| -> Option<&str> {
        let options: Vec<(&str, &str, &str)> = locale
            .options(Concept::OrdinalSuffix)
            .filter_map(locale::ordinal_suffix)
            .collect();
        options.iter().map(|(_, _, suffix)| *suffix).find(|suffix| {
            !options.iter().any(|(language, category, other)| {
                other == suffix
                    && (*category == "*"
                        || *category == parameters.ordinal_category(language, number))
            })
        })
    };

    let mut out = Vec::new();
    let mut paths = Vec::new();
    node_paths(&distributed, &mut Vec::new(), &mut paths);
    for path in &paths {
        let node = node_at(&distributed, path);
        let mut emit = |rule: Rule, operator: String, edit: &dyn Fn(&mut quark::Node)| {
            let mut mutated = distributed.clone();
            edit(node_at_mut(&mut mutated, path));
            if survives(&mutated) {
                out.push(Mutation {
                    code: rule,
                    operator,
                    wire: mutated,
                });
            }
        };
        let text = |field: &str| -> Option<String> {
            node.fields(field)
                .next()
                .and_then(|value| value.text())
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        };
        // A field's value read as a whole numeral of any numeral system: `٢`
        // is 2.
        let value = |field: &str| {
            text(field)
                .and_then(|text| parameters.numerals.read(&text))
                .filter(|reading| !reading.fraction)
                .and_then(|reading| reading.digits.parse::<u64>().ok())
        };
        for member in &node.members {
            if let quark::Member::Field {
                name,
                value: quark::Value::Text(_),
            } = member
                && schema.is_digit_field(&node.type_name, name)
            {
                emit(
                    Rule::DIGITS,
                    format!("mix numeral systems in {name}"),
                    &|node| set(node, name, "1٢"),
                );
                break;
            }
        }
        match node.type_name.as_str() {
            "TemporalName" => {
                if count(node, "hour") > 0 {
                    emit(Rule::T4, "hour past every clock".into(), &|node| {
                        set(node, "hour", &past_every_clock)
                    });
                    if count(node, "minute") > 0 {
                        emit(Rule::T4, "24 past the whole hour".into(), &|node| {
                            set(node, "hour", "24");
                            set(node, "minute", "30");
                        });
                    }
                    if count(node, "meridiem") > 0 {
                        emit(
                            Rule::T4,
                            "hour past every twelve-hour clock".into(),
                            &|node| set(node, "hour", &past_every_twelve_hour_clock),
                        );
                    }
                }
                if count(node, "minute") > 0 {
                    emit(Rule::T4, "minute 60".into(), &|node| {
                        set(node, "minute", "60")
                    });
                }
                if count(node, "second") > 0 {
                    emit(Rule::T4, "second 60".into(), &|node| {
                        set(node, "second", "60")
                    });
                }
                if count(node, "day") > 0 {
                    emit(Rule::T3, "day 32".into(), &|node| set(node, "day", "32"));
                }
                if count(node, "day_suffix_written") > 0 {
                    emit(Rule::N9, "a suffix no language writes".into(), &|node| {
                        set(node, "day_suffix_written", unwritten_suffix)
                    });
                    if let Some(suffix) = value("day").and_then(disagreeing) {
                        emit(Rule::N9, "a disagreeing suffix".into(), &|node| {
                            set(node, "day_suffix_written", suffix)
                        });
                    }
                }
            }
            "SequencePosition" => {
                if count(node, "suffix_written") > 0 {
                    emit(Rule::S4, "a suffix no language writes".into(), &|node| {
                        set(node, "suffix_written", unwritten_suffix)
                    });
                    if let Some(suffix) = value("value").and_then(disagreeing) {
                        emit(Rule::S4, "a disagreeing suffix".into(), &|node| {
                            set(node, "suffix_written", suffix)
                        });
                    }
                }
            }
            "IndexVector" => {
                if text("scheme").as_deref() == Some("chapter_verse")
                    && let Some(separator) = ["hyphen", "dot"]
                        .into_iter()
                        .find(|separator| !verse_separators.contains(separator))
                {
                    emit(Rule::V4, format!("verse separator {separator}"), &|node| {
                        set(node, "separator", separator)
                    });
                }
            }
            "Identifier" => {
                let free = |separator: &str| {
                    !schema.leading_separators.iter().any(|s| s == separator)
                        && !schema.head_separators.iter().any(|s| s == separator)
                };
                if count(node, "separator") > 0 && count(node, "country_code") == 0 && free("dot") {
                    emit(Rule::I1, "first separator dot".into(), &|node| {
                        set(node, "separator", "dot")
                    });
                }
                if text("scheme").as_deref() == Some("telephone") && count(node, "segment") > 0 {
                    let block = "9".repeat(longest_group + 1);
                    emit(
                        Rule::I2,
                        "a block longer than any plan's group".into(),
                        &|node| {
                            remove(node, "separator", 0);
                            remove(node, "segment", 0);
                            add(node, "separator", &quark::Value::Text(b"none".to_vec()), 1);
                            add(
                                node,
                                "segment",
                                &quark::Value::Text(block.clone().into_bytes()),
                                1,
                            );
                        },
                    );
                }
            }
            "DistributivePair" if text("role").as_deref() == Some("vitals") => {
                let beyond = ((highest_pressure as u64) + 200).to_string();
                let below = ((highest_pressure as u64) + 100).to_string();
                emit(Rule::P5, "beyond every unit's range".into(), &|node| {
                    set_parts(node, &[&beyond, &below])
                });
                emit(Rule::P5, "ascending".into(), &|node| {
                    set_parts(node, &["80", "120"])
                });
            }
            _ => {}
        }
    }
    out
}

/// Replace the first value of a text field.
fn set(node: &mut quark::Node, field: &str, text: &str) {
    if let Some(quark::Member::Field { value, .. }) = node
        .members
        .iter_mut()
        .find(|member| matches!(member, quark::Member::Field { name, .. } if name == field))
    {
        *value = quark::Value::Text(text.as_bytes().to_vec());
    }
}

/// Write the integers of a pair's parts, in order, dropping their other
/// value fields.
fn set_parts(node: &mut quark::Node, integers: &[&str]) {
    let mut parts = node.members.iter_mut().filter_map(|member| match member {
        quark::Member::Field {
            name,
            value: quark::Value::Node(child),
        } if name == "part" => Some(child),
        _ => None,
    });
    for integer in integers {
        let Some(part) = parts.next() else {
            return;
        };
        for field in ["decimal_tail", "numerator", "denominator", "power"] {
            remove(part, field, 0);
        }
        if count(part, "integer") == 0 {
            add(
                part,
                "integer",
                &quark::Value::Text(integer.as_bytes().to_vec()),
                1,
            );
        } else {
            set(part, "integer", integer);
        }
    }
}

/// Which nodes a rule applies to.
#[derive(Clone, Copy, Debug)]
pub enum On {
    /// Nodes of one type.
    Type(&'static str),
    /// Every node: the rules on the attachments.
    EveryNode,
}

/// A condition on a field's value.
#[derive(Clone, Copy, Debug)]
pub enum When {
    /// No condition.
    Always,
    /// The field holds one of the values: `Is("scheme", &["electronic"])`.
    Is(&'static str, &'static [&'static str]),
    /// The pair's role takes a third part (`true`) or exactly two (`false`);
    /// a role whose part count is open (a series, a ratio) is neither.
    ThreePartRole(bool),
}

/// An edit that must break a rule.
#[derive(Clone, Copy, Debug)]
pub enum Edit {
    /// Drop each of the fields the node has, one structure per field.
    Drop(&'static [&'static str]),
    /// Drop all of the fields at once, when the node has one of them.
    DropAll(&'static [&'static str]),
    /// Add each of the fields the node lacks, from a donor, one structure
    /// per field.
    Add(&'static [&'static str]),
    /// Cut a field that has more values than the count to the count.
    Cut(&'static str, usize),
    /// Raise a field the node has to the count, from a donor.
    Raise(&'static str, usize),
    /// Drop the last value of the first of two parallel lists.
    Unpair(&'static str),
    /// Add a field of the first shape, in order, the node does not have, from
    /// a donor.
    AddShape(&'static [&'static [&'static str]]),
    /// Drop each field the node's written order assigns, then add each of
    /// day, month and year it does not assign, from a donor.
    WrittenOrderFields,
}

/// The edits that must break a rule, on a node the rule applies to.
#[derive(Clone, Copy, Debug)]
pub struct RuleEdits {
    /// The rule the edited structure is reported under.
    pub code: Rule,
    /// The nodes the rule applies to.
    pub on: On,
    /// The fields such a node has.
    pub has: &'static [&'static str],
    /// The condition on a field's value.
    pub when: When,
    /// The edits, in order.
    pub edits: &'static [Edit],
}

const CALENDAR_FIELDS: &[&str] = &["weekday", "day", "month", "year", "decade", "century"];

/// The edits of every rule that a field's presence, absence or count can
/// break, by type in name order, then the attachments. The rules on values
/// (patterns, arithmetic, positions) are broken by hand-written cases and
/// [`parameter_mutations`].
pub const EDITS: &[RuleEdits] = {
    use Edit::*;
    use On::{EveryNode, Type};
    use When::{Always, Is, ThreePartRole};
    const fn rule(
        code: Rule,
        on: &'static str,
        has: &'static [&'static str],
        edits: &'static [Edit],
    ) -> RuleEdits {
        RuleEdits {
            code,
            on: Type(on),
            has,
            when: Always,
            edits,
        }
    }
    const fn when(
        code: Rule,
        on: &'static str,
        has: &'static [&'static str],
        when: When,
        edits: &'static [Edit],
    ) -> RuleEdits {
        RuleEdits {
            code,
            on: Type(on),
            has,
            when,
            edits,
        }
    }
    &[
        rule(
            Rule::AD1,
            "Address",
            &["postal_code"],
            &[DropAll(&["locality", "region"])],
        ),
        rule(Rule::AD1, "Address", &["region"], &[Drop(&["locality"])]),
        rule(Rule::P1, "DistributivePair", &[], &[Cut("part", 1)]),
        when(
            Rule::P1,
            "DistributivePair",
            &["role"],
            ThreePartRole(true),
            &[Raise("part", 4)],
        ),
        when(
            Rule::P1,
            "DistributivePair",
            &["role"],
            ThreePartRole(false),
            &[Raise("part", 3)],
        ),
        rule(Rule::B43, "HeadedNumber", &[], &[Cut("head", 0)]),
        rule(
            Rule::I1,
            "Identifier",
            &[],
            &[DropAll(&["segment", "electronic_kind"])],
        ),
        rule(Rule::I1, "Identifier", &[], &[Unpair("separator")]),
        rule(
            Rule::I1,
            "Identifier",
            &["electronic_kind"],
            &[DropAll(&["host", "username", "path", "segment"])],
        ),
        when(
            Rule::I3,
            "Identifier",
            &["electronic_kind"],
            Is("electronic_kind", &["email", "url", "domain"]),
            &[Drop(&["host"])],
        ),
        when(
            Rule::I3,
            "Identifier",
            &["electronic_kind"],
            Is("electronic_kind", &["email"]),
            &[Drop(&["username"])],
        ),
        when(
            Rule::I3,
            "Identifier",
            &["scheme"],
            Is("scheme", &["electronic"]),
            &[Drop(&["electronic_kind"])],
        ),
        rule(Rule::V1, "IndexVector", &[], &[Cut("component", 1)]),
        when(
            Rule::V3,
            "IndexVector",
            &["scheme"],
            Is("scheme", &["network_address"]),
            &[Cut("component", 3), Raise("component", 5)],
        ),
        when(
            Rule::V4,
            "IndexVector",
            &["scheme"],
            Is("scheme", &["chapter_verse"]),
            &[Cut("component", 1), Raise("component", 3)],
        ),
        rule(
            Rule::N7,
            "Interval",
            &["approximation"],
            &[Drop(&["approximation_written"])],
        ),
        rule(
            Rule::N7,
            "Interval",
            &["approximation_written"],
            &[Drop(&["approximation"])],
        ),
        rule(
            Rule::N1,
            "Quantity",
            &[],
            &[DropAll(&[
                "integer",
                "decimal_tail",
                "numerator",
                "denominator",
                "part",
            ])],
        ),
        rule(
            Rule::N7,
            "Quantity",
            &["approximation"],
            &[Drop(&["approximation_written"])],
        ),
        rule(Rule::Q4, "Quantity", &["approximation"], &[Add(&["part"])]),
        rule(
            Rule::N7,
            "Quantity",
            &["approximation_written"],
            &[Drop(&["approximation"])],
        ),
        rule(
            Rule::N2,
            "Quantity",
            &["decimal_tail"],
            &[Add(&["numerator", "denominator"])],
        ),
        rule(
            Rule::N1,
            "Quantity",
            &["denominator"],
            &[Drop(&["numerator"])],
        ),
        rule(
            Rule::N5,
            "Quantity",
            &["magnitude"],
            &[Drop(&["magnitude_written"])],
        ),
        rule(
            Rule::N5,
            "Quantity",
            &["magnitude_written"],
            &[Drop(&["magnitude"])],
        ),
        rule(
            Rule::N1,
            "Quantity",
            &["numerator"],
            &[Drop(&["denominator"])],
        ),
        rule(Rule::Q1, "Quantity", &["part"], &[Cut("part", 1)]),
        rule(
            Rule::Q1,
            "Quantity",
            &["part"],
            &[Add(&[
                "integer",
                "decimal_tail",
                "numerator",
                "denominator",
                "power",
                "unit",
                "magnitude",
            ])],
        ),
        rule(
            Rule::N4,
            "Quantity",
            &["power"],
            &[Add(&[
                "decimal_tail",
                "numerator",
                "denominator",
                "magnitude",
            ])],
        ),
        rule(
            Rule::N10,
            "Quantity",
            &["unit_denominator_amount"],
            &[Drop(&["per_unit"])],
        ),
        rule(
            Rule::N8,
            "Quantity",
            &["unit_written"],
            &[DropAll(&["unit", "per_unit"])],
        ),
        rule(Rule::B45, "Sequence", &[], &[Cut("item", 1)]),
        rule(
            Rule::B23,
            "TemporalName",
            &["day", "month"],
            &[Drop(&["written_order"])],
        ),
        rule(
            Rule::B23,
            "TemporalName",
            &["day", "year"],
            &[Drop(&["written_order"])],
        ),
        rule(
            Rule::B23,
            "TemporalName",
            &["month", "year"],
            &[Drop(&["written_order"])],
        ),
        rule(
            Rule::T1,
            "TemporalName",
            &[],
            &[DropAll(&[
                "weekday",
                "day",
                "month",
                "year",
                "decade",
                "century",
                "hour",
                "named_time",
                "era",
                "named_era",
                "season_second_year",
                "part_of_period",
                "minute",
                "second",
                "meridiem",
                "day_part",
                "zone",
                "utc_offset",
                "fiscal_period",
            ])],
        ),
        rule(
            Rule::T2,
            "TemporalName",
            &["era"],
            &[DropAll(CALENDAR_FIELDS)],
        ),
        rule(Rule::T5, "TemporalName", &["era"], &[Drop(&["year"])]),
        rule(Rule::T4, "TemporalName", &["meridiem"], &[Drop(&["hour"])]),
        rule(
            Rule::T2,
            "TemporalName",
            &["named_era"],
            &[DropAll(CALENDAR_FIELDS)],
        ),
        rule(Rule::T5, "TemporalName", &["named_era"], &[Drop(&["year"])]),
        rule(
            Rule::T2,
            "TemporalName",
            &["part_of_period"],
            &[DropAll(CALENDAR_FIELDS)],
        ),
        rule(
            Rule::T2,
            "TemporalName",
            &["season_second_year"],
            &[DropAll(CALENDAR_FIELDS)],
        ),
        rule(
            Rule::T7,
            "TemporalName",
            &["role"],
            &[Drop(&["season_second_year"])],
        ),
        rule(
            Rule::B23,
            "TemporalName",
            &["written_order"],
            &[WrittenOrderFields],
        ),
        rule(
            Rule::T2,
            "TemporalName",
            &["written_order"],
            &[DropAll(CALENDAR_FIELDS)],
        ),
        rule(
            Rule::B37,
            "Text",
            &[],
            &[AddShape(&[
                &["words"],
                &["written", "expansion", "expansion_class"],
                &["spelled"],
                &["symbol", "reading"],
            ])],
        ),
        rule(Rule::B37, "Text", &["expansion"], &[Drop(&["written"])]),
        rule(
            Rule::B37,
            "Text",
            &["expansion_class"],
            &[Drop(&["written", "expansion"])],
        ),
        rule(Rule::B37, "Text", &["reading"], &[Drop(&["symbol"])]),
        rule(Rule::B37, "Text", &["written"], &[Drop(&["expansion"])]),
        RuleEdits {
            code: Rule::ATTACH,
            on: EveryNode,
            has: &["proclitic"],
            when: Always,
            edits: &[Unpair("proclitic")],
        },
        RuleEdits {
            code: Rule::ATTACH,
            on: EveryNode,
            has: &["proclitic_function"],
            when: Always,
            edits: &[Unpair("proclitic")],
        },
        RuleEdits {
            code: Rule::ATTACH,
            on: EveryNode,
            has: &["enclitic"],
            when: Always,
            edits: &[Unpair("enclitic")],
        },
        RuleEdits {
            code: Rule::ATTACH,
            on: EveryNode,
            has: &["enclitic_function"],
            when: Always,
            edits: &[Unpair("enclitic")],
        },
        RuleEdits {
            code: Rule::ATTACH,
            on: EveryNode,
            has: &["suffix"],
            when: Always,
            edits: &[Drop(&["suffix_function"])],
        },
        RuleEdits {
            code: Rule::ATTACH,
            on: EveryNode,
            has: &["suffix_function"],
            when: Always,
            edits: &[Drop(&["suffix"])],
        },
    ]
};

/// [`mutations`] of the rules [`EDITS`] states.
fn rule_mutations(wire: &quark::Node, donors: &Donors) -> Vec<Mutation> {
    let Some(distributed) = canonical(wire) else {
        return Vec::new();
    };
    let schema = Schema::get();
    let mut out = Vec::new();
    let mut paths = Vec::new();
    node_paths(&distributed, &mut Vec::new(), &mut paths);
    for path in &paths {
        let node = node_at(&distributed, path);
        for rule in EDITS {
            if !applies(rule, node, schema) {
                continue;
            }
            let mut emit = |operator: String, edit: &dyn Fn(&mut quark::Node)| {
                let mut mutated = distributed.clone();
                edit(node_at_mut(&mut mutated, path));
                if survives(&mutated) {
                    out.push(Mutation {
                        code: rule.code,
                        operator,
                        wire: mutated,
                    });
                }
            };
            let donor = |field: &str| donors.get(&node.type_name, field);
            for edit in rule.edits {
                match *edit {
                    Edit::Drop(fields) => {
                        for field in fields {
                            if count(node, field) > 0 {
                                emit(format!("drop {field}"), &|node| remove(node, field, 0));
                            }
                        }
                    }
                    Edit::DropAll(fields) => {
                        if fields.iter().any(|field| count(node, field) > 0) {
                            emit(format!("drop {}", fields.join(" ")), &|node| {
                                for field in fields {
                                    remove(node, field, 0);
                                }
                            });
                        }
                    }
                    Edit::Add(fields) => {
                        for field in fields {
                            if count(node, field) == 0
                                && let Some(value) = donor(field)
                            {
                                emit(format!("add {field}"), &|node| add(node, field, value, 1));
                            }
                        }
                    }
                    Edit::Cut(field, keep) => {
                        if count(node, field) > keep {
                            emit(format!("cut {field} to {keep}"), &|node| {
                                remove(node, field, keep)
                            });
                        }
                    }
                    Edit::Raise(field, to) => {
                        let found = count(node, field);
                        if found > 0
                            && let Some(value) = donor(field)
                        {
                            let extra = to - found.min(to - 1);
                            emit(format!("raise {field} to {to}"), &|node| {
                                add(node, field, value, extra)
                            });
                        }
                    }
                    Edit::Unpair(field) => {
                        let found = count(node, field);
                        if found > 0 {
                            emit(format!("unpair {field}"), &|node| {
                                remove(node, field, found - 1)
                            });
                        }
                    }
                    Edit::AddShape(shapes) => {
                        let present = shapes
                            .iter()
                            .position(|shape| shape.iter().any(|field| count(node, field) > 0));
                        if let Some((field, value)) = shapes
                            .iter()
                            .enumerate()
                            .filter(|(index, _)| Some(*index) != present)
                            .find_map(|(_, shape)| {
                                shape
                                    .iter()
                                    .find_map(|field| donor(field).map(|value| (field, value)))
                            })
                        {
                            emit(format!("add {field}"), &|node| add(node, field, value, 1));
                        }
                    }
                    Edit::WrittenOrderFields => {
                        let Some(written) = schema.written_orders.iter().find(|written| {
                            node.fields("written_order")
                                .any(|value| value.text() == Some(written.order.as_bytes()))
                        }) else {
                            continue;
                        };
                        for field in &written.fields {
                            if count(node, field) > 0 {
                                emit(format!("drop {field}"), &|node| remove(node, field, 0));
                            }
                        }
                        for field in ["day", "month", "year"] {
                            if !written.fields.contains(&field)
                                && count(node, field) == 0
                                && let Some(value) = donor(field)
                            {
                                emit(format!("add {field}"), &|node| add(node, field, value, 1));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// Whether a rule applies to the node: its type, the fields it has, the
/// value condition.
fn applies(rule: &RuleEdits, node: &quark::Node, schema: &Schema) -> bool {
    let in_scope = match rule.on {
        On::Type(type_name) => node.type_name == type_name,
        On::EveryNode => true,
    };
    let text_is = |field: &str, accepted: &dyn Fn(&str) -> bool| {
        node.fields(field).any(|value| {
            value
                .text()
                .is_some_and(|text| accepted(&String::from_utf8_lossy(text)))
        })
    };
    in_scope
        && rule.has.iter().all(|field| count(node, field) > 0)
        && match rule.when {
            When::Always => true,
            When::Is(field, values) => text_is(field, &|text| values.contains(&text)),
            When::ThreePartRole(three) => text_is("role", &|role| {
                !schema.open_part_roles.iter().any(|open| open == role)
                    && schema.three_part_roles.iter().any(|known| known == role) == three
            }),
        }
}

/// The node with every node's fields sorted by name, values of one name
/// kept in order: two nodes that differ only in field order compare equal.
fn sorted(node: &quark::Node) -> quark::Node {
    let mut node = node.clone();
    node.members.sort_by(|a, b| a.name().cmp(b.name()));
    for member in &mut node.members {
        if let quark::Member::Field {
            value: quark::Value::Node(child),
            ..
        } = member
        {
            *child = sorted(child);
        }
    }
    node
}

fn count(node: &quark::Node, field: &str) -> usize {
    node.fields(field).count()
}

/// Keep the first `keep` values of the field, drop the rest.
fn remove(node: &mut quark::Node, field: &str, keep: usize) {
    let mut seen = 0;
    node.members.retain(|member| match member {
        quark::Member::Field { name, .. } if name == field => {
            seen += 1;
            seen <= keep
        }
        _ => true,
    });
}

fn add(node: &mut quark::Node, field: &str, value: &quark::Value, times: usize) {
    for _ in 0..times {
        node.members.push(quark::Member::Field {
            name: field.to_string(),
            value: value.clone(),
        });
    }
}

/// The member indices leading to every node, the root's path empty.
fn node_paths(node: &quark::Node, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    out.push(path.clone());
    for (index, member) in node.members.iter().enumerate() {
        if let quark::Member::Field {
            value: quark::Value::Node(child),
            ..
        } = member
        {
            path.push(index);
            node_paths(child, path, out);
            path.pop();
        }
    }
}

fn node_at<'a>(node: &'a quark::Node, path: &[usize]) -> &'a quark::Node {
    path.iter()
        .fold(node, |node, index| match &node.members[*index] {
            quark::Member::Field {
                value: quark::Value::Node(child),
                ..
            } => child,
            _ => unreachable!("a node path"),
        })
}

fn node_at_mut<'a>(node: &'a mut quark::Node, path: &[usize]) -> &'a mut quark::Node {
    path.iter()
        .fold(node, |node, index| match &mut node.members[*index] {
            quark::Member::Field {
                value: quark::Value::Node(child),
                ..
            } => child,
            _ => unreachable!("a node path"),
        })
}

#[cfg(test)]
mod tests;
