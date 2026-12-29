//! The units the rules read, from the embedded unit facts generated from CLDR
//! and the English unit tables (`data/unit_facts.json`): CLDR's simple units
//! with their base units, CLDR's quantities, the private-use units, the
//! currencies with their minor digits, CLDR's mixed units, and the written
//! forms of units in each locale.
//!
//! The generator reads CLDR's calendar base unit (`year`) as `second`, so a
//! month measures a duration as an hour does.
//!
//! A unit key ([`crate::unit::Unit`]) is known when it is a product of
//! CLDR simple units, each with an optional SI or binary prefix and power,
//! of currencies CLDR knows and of listed private-use units. Its quantity is
//! CLDR's: its base
//! unit is the product of its single units' base units, a base unit
//! keeping each side's powers (`kilowatt-hour` is kilogram, meter squared
//! and second over second cubed); its quantity is the one CLDR names for
//! that base unit, else for its reciprocal (miles per gallon is a
//! consumption), else for the base unit with the units common to both
//! sides cancelled, or its reciprocal (`kilowatt-hour` is energy), as ICU
//! derives a compound's quantity. A base unit CLDR names no quantity for
//! is its own quantity, written as its cancelled identifier
//! (`curr-usd` over `xxx-person` measures `currency-per-person`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

use serde::Deserialize;

use crate::unit::{Unit, UnitFactor};

/// The unit facts.
const UNIT_FACTS: &str = include_str!("../../data/unit_facts.json");

/// CLDR's quantity of the ratio units: `percent`, `permille`,
/// `permyriad`, `karat`, `part`.
pub const RATIO_QUANTITY: &str = "portion";

/// The longest unit key, in bytes, the facts read: no unit names more
/// (CLDR's longest base unit, `kilogram-square-meter-per-cubic-second-
/// square-ampere`, is 52).
pub const MAX_KEY_LENGTH: usize = 256;

/// The quantity of a base unit with no base unit left after cancelling
/// (`kilometer` over `meter`).
pub const DIMENSIONLESS: &str = "dimensionless";

/// A base unit: each CLDR base unit's power above and below the line.
///
/// Example: `pascal` is `{numerator: {kilogram: 1}, denominator: {meter:
/// 1, second: 2}}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct BaseUnit {
    /// The base units above the line, with their powers.
    #[serde(default)]
    pub numerator: BTreeMap<String, i32>,
    /// The base units below the line, with their powers.
    #[serde(default)]
    pub denominator: BTreeMap<String, i32>,
}

impl BaseUnit {
    /// Multiply by `other` raised to `power`; a negative power divides.
    pub fn multiply(&mut self, other: &BaseUnit, power: i32) {
        let (above, below) = if power >= 0 {
            (&other.numerator, &other.denominator)
        } else {
            (&other.denominator, &other.numerator)
        };
        for (unit, exponent) in above {
            *self.numerator.entry(unit.clone()).or_default() += exponent * power.abs();
        }
        for (unit, exponent) in below {
            *self.denominator.entry(unit.clone()).or_default() += exponent * power.abs();
        }
    }

    /// The base unit upside down.
    pub fn reciprocal(&self) -> BaseUnit {
        BaseUnit {
            numerator: self.denominator.clone(),
            denominator: self.numerator.clone(),
        }
    }

    /// The base unit with the units common to both sides cancelled.
    pub fn cancelled(&self) -> BaseUnit {
        let mut net: BTreeMap<String, i32> = self.numerator.clone();
        for (unit, exponent) in &self.denominator {
            *net.entry(unit.clone()).or_default() -= exponent;
        }
        BaseUnit {
            numerator: net
                .iter()
                .filter(|(_, exponent)| **exponent > 0)
                .map(|(unit, exponent)| (unit.clone(), *exponent))
                .collect(),
            denominator: net
                .iter()
                .filter(|(_, exponent)| **exponent < 0)
                .map(|(unit, exponent)| (unit.clone(), -exponent))
                .collect(),
        }
    }

    /// The base unit as a CLDR identifier: `kilogram-square-meter-per-
    /// cubic-second`, `per-second`; `dimensionless` when it is empty.
    pub fn identifier(&self) -> String {
        let side = |units: &BTreeMap<String, i32>| -> String {
            units
                .iter()
                .map(|(unit, power)| match power {
                    1 => unit.clone(),
                    2 => format!("square-{unit}"),
                    3 => format!("cubic-{unit}"),
                    power => format!("pow{power}-{unit}"),
                })
                .collect::<Vec<_>>()
                .join("-")
        };
        match (self.numerator.is_empty(), self.denominator.is_empty()) {
            (true, true) => DIMENSIONLESS.to_string(),
            (false, true) => side(&self.numerator),
            (true, false) => format!("per-{}", side(&self.denominator)),
            (false, false) => {
                format!("{}-per-{}", side(&self.numerator), side(&self.denominator))
            }
        }
    }
}

/// A unit with its base unit and quantity.
#[derive(Clone, Debug, Deserialize)]
pub struct Measure {
    /// Its base unit.
    #[serde(flatten)]
    pub base: BaseUnit,
    /// The quantity CLDR (or the private-use list) gives it.
    pub quantity: Option<String>,
}

/// One single unit of a key: `square-kilometer` is kilometer squared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SingleUnit {
    /// The unit as the key names it, prefix included: `kilometer`,
    /// `curr-usd`, `xxx-beat`.
    pub name: String,
    /// The power its dimensionality prefix gives: 2 for `square-`.
    pub power: i32,
    /// Its base unit, raised to its power.
    pub base: BaseUnit,
}

/// The written forms one parameter sets in one locale.
#[derive(Clone, Debug)]
pub struct WrittenForms {
    /// The parameter: `written_unit.supplement`.
    pub parameter: String,
    /// The locale tag: `en`, `und`.
    pub locale: String,
    /// Each written form with the units it writes, each marked whether it
    /// is the form's default.
    pub forms: Vec<(String, Vec<(String, bool)>)>,
}

/// The unit facts.
#[derive(Debug)]
pub struct UnitFacts {
    prefixes: Vec<String>,
    simple_units: HashMap<String, Measure>,
    quantities: Vec<(String, BaseUnit)>,
    currency: Measure,
    private_units: HashMap<String, Measure>,
    /// Each currency CLDR knows, by its lowercase ISO 4217 code, with its
    /// minor digits: `usd` 2, `jpy` 0.
    pub minor_digits: HashMap<String, u32>,
    /// CLDR's mixed units, largest unit first: `[foot, inch]`.
    pub mixed_units: Vec<Vec<String>>,
    /// The written forms each parameter sets in each locale.
    pub written_forms: Vec<WrittenForms>,
    /// By language with tables, each written form it reads as a unit and
    /// the units it reads it as (`cldr.read_set`): en reads `£` as the
    /// pound, and no lone `P`.
    pub read_units: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    /// The longest simple unit name, in hyphen-separated tokens.
    longest: usize,
}

type WrittenFormEntries = BTreeMap<String, BTreeMap<String, BTreeMap<String, [Vec<String>; 2]>>>;

#[derive(Deserialize)]
struct UnitFactsJson {
    prefixes: Vec<String>,
    simple_units: HashMap<String, Measure>,
    quantities: BTreeMap<String, BaseUnit>,
    currency: Measure,
    private_units: HashMap<String, Measure>,
    currencies: HashMap<String, u32>,
    mixed_units: Vec<Vec<String>>,
    /// By parameter, by locale, by form: `[defaults, alternatives]`.
    written_forms: WrittenFormEntries,
    read_units: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
}

impl UnitFacts {
    /// The embedded unit facts.
    pub fn get() -> &'static UnitFacts {
        static FACTS: OnceLock<UnitFacts> = OnceLock::new();
        FACTS.get_or_init(|| {
            UnitFacts::from_json(UNIT_FACTS)
                .unwrap_or_else(|error| panic!("the embedded unit facts: {error}"))
        })
    }

    /// The unit facts of a generated file.
    pub fn from_json(json: &str) -> Result<UnitFacts, String> {
        let json: UnitFactsJson = serde_json::from_str(json).map_err(|error| error.to_string())?;
        let mut written_forms = Vec::new();
        for (parameter, locales) in json.written_forms {
            for (locale, forms) in locales {
                let forms = forms
                    .into_iter()
                    .map(|(form, [defaults, alternatives])| {
                        let units = defaults
                            .into_iter()
                            .map(|unit| (unit, true))
                            .chain(alternatives.into_iter().map(|unit| (unit, false)))
                            .collect();
                        (form, units)
                    })
                    .collect();
                written_forms.push(WrittenForms {
                    parameter: parameter.clone(),
                    locale,
                    forms,
                });
            }
        }
        Ok(UnitFacts {
            longest: json
                .simple_units
                .keys()
                .map(|name| name.split('-').count())
                .max()
                .unwrap_or(1),
            prefixes: json.prefixes,
            simple_units: json.simple_units,
            quantities: json.quantities.into_iter().collect(),
            currency: json.currency,
            private_units: json.private_units,
            minor_digits: json.currencies,
            mixed_units: json.mixed_units,
            written_forms,
            read_units: json.read_units,
        })
    }

    /// The quantity every currency measures.
    pub fn currency_quantity(&self) -> &str {
        self.currency.quantity.as_deref().unwrap_or_default()
    }

    /// The base unit every currency has, as one base unit's name.
    pub fn currency_base(&self) -> Option<&str> {
        self.currency
            .base
            .numerator
            .keys()
            .next()
            .map(String::as_str)
    }

    /// The single units of a unit key, `None` when the key names a unit
    /// that is neither CLDR's nor listed: a simple unit CLDR lacks, a
    /// currency it does not know, an unlisted private-use unit. A unit
    /// constant (`part-per-1e6`) has no base unit and is left out.
    pub fn single_units(&self, key: &str) -> Option<Vec<SingleUnit>> {
        if key.len() > MAX_KEY_LENGTH {
            return None;
        }
        let unit = Unit::parse(key)?;
        let mut singles = Vec::new();
        for factor in &unit.factors {
            match factor {
                UnitFactor::Currency { code, power } => {
                    self.minor_digits.get(code)?;
                    singles.push(single(
                        format!("curr-{code}"),
                        i32::from(*power),
                        &self.currency.base,
                    ));
                }
                UnitFactor::PrivateUse { name, power } => {
                    let name = format!("xxx-{name}");
                    let measure = self.private_units.get(&name)?;
                    singles.push(single(name, i32::from(*power), &measure.base));
                }
                UnitFactor::Cldr(run) => {
                    let tokens: Vec<&str> = run.split('-').collect();
                    singles.extend(self.split(&tokens)?);
                }
            }
        }
        Some(singles)
    }

    /// A run of CLDR tokens as single units: at each position an optional
    /// dimensionality prefix, then a unit constant or the longest simple
    /// unit (with an optional SI or binary prefix) after which the rest
    /// still splits. Each position is decided once, from the end of the run
    /// back, and the units are assembled once from the start.
    fn split(&self, tokens: &[&str]) -> Option<Vec<SingleUnit>> {
        /// How the tokens from a position on split: the single unit there
        /// (none for a constant) and the position after it.
        struct Step<'a> {
            single: Option<(String, i32, &'a Measure)>,
            next: usize,
        }
        let mut steps: Vec<Option<Step>> = (0..=tokens.len()).map(|_| None).collect();
        steps[tokens.len()] = Some(Step {
            single: None,
            next: tokens.len(),
        });
        for index in (0..tokens.len()).rev() {
            let (power, start) = match power_prefix(tokens[index]) {
                Some(power) => (power, index + 1),
                None => (1, index),
            };
            if start >= tokens.len() {
                continue;
            }
            if power == 1 && is_unit_constant(tokens[start]) && steps[start + 1].is_some() {
                steps[index] = Some(Step {
                    single: None,
                    next: start + 1,
                });
                continue;
            }
            let widest = self.longest.min(tokens.len() - start);
            for width in (1..=widest).rev() {
                if steps[start + width].is_none() {
                    continue;
                }
                let name = tokens[start..start + width].join("-");
                if let Some(measure) = self.simple_measure(&name) {
                    steps[index] = Some(Step {
                        single: Some((name, power, measure)),
                        next: start + width,
                    });
                    break;
                }
            }
        }
        let mut singles = Vec::new();
        let mut index = 0;
        while index < tokens.len() {
            let step = steps[index].as_ref()?;
            if let Some((name, power, measure)) = &step.single {
                singles.push(single(name.clone(), *power, &measure.base));
            }
            index = step.next;
        }
        Some(singles)
    }

    /// A simple unit with an optional SI or binary prefix: `kilometer` is
    /// `meter`'s measure.
    fn simple_measure(&self, name: &str) -> Option<&Measure> {
        self.simple_units.get(name).or_else(|| {
            self.prefixes
                .iter()
                .find_map(|prefix| self.simple_units.get(name.strip_prefix(prefix.as_str())?))
        })
    }

    /// The quantity of a base unit, as CLDR derives it (see the module
    /// documentation).
    pub fn quantity(&self, base: &BaseUnit) -> String {
        let cancelled = base.cancelled();
        [
            base.clone(),
            base.reciprocal(),
            cancelled.clone(),
            cancelled.reciprocal(),
        ]
        .iter()
        .find_map(|candidate| {
            self.quantities
                .iter()
                .find(|(_, named)| named == candidate)
                .map(|(name, _)| name.clone())
        })
        .unwrap_or_else(|| cancelled.identifier())
    }

    /// Every CLDR simple unit with the quantity the generator recorded.
    pub fn simple_quantities(&self) -> impl Iterator<Item = (&str, Option<&str>)> + '_ {
        self.simple_units
            .iter()
            .map(|(name, measure)| (name.as_str(), measure.quantity.as_deref()))
    }
}

fn single(name: String, power: i32, base: &BaseUnit) -> SingleUnit {
    let mut raised = BaseUnit::default();
    raised.multiply(base, power);
    SingleUnit {
        name,
        power,
        base: raised,
    }
}

/// The power a dimensionality prefix gives: `square` 2, `cubic` 3, `powN`
/// N.
fn power_prefix(token: &str) -> Option<i32> {
    match token {
        "square" => Some(2),
        "cubic" => Some(3),
        _ => token.strip_prefix("pow")?.parse().ok(),
    }
}

/// A CLDR unit constant: `1e6`, `100`.
fn is_unit_constant(token: &str) -> bool {
    let (mantissa, exponent) = match token.split_once('e') {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (token, None),
    };
    let digits = |text: &str| {
        !text.is_empty() && !text.starts_with('0') && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    digits(mantissa) && exponent.is_none_or(digits)
}

#[cfg(test)]
mod tests;
