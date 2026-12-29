//! Numerals read by value, for every numbering system CLDR defines.
//!
//! A decimal system's digits are read by their position in the system's ten
//! digits (CLDR `numberingSystems.json`): `٢٣` is arab `23`, `᱒᱐` olck `20`.
//! An additive system with a value derivation is read by its symbols'
//! Unicode numeric values: Ethiopic `፲፱፻፵፩` is ethi `1941`. A value reads
//! in at most one system, since no two systems share a symbol. Which
//! systems a locale licenses is a locale parameter; this module only reads.

use std::collections::HashMap;

/// A text value read as a numeral.
///
/// Example: `٠٥` is `{system: "arab", digits: "05", fraction: false}`;
/// `44.7` is `{system: "latn", digits: "44", fraction: true}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The CLDR numbering system id (`latn`, `arab`, `ethi`).
    pub system: String,
    /// The integer part in ASCII digits: a decimal system's digits one for
    /// one (leading zeros kept), an additive system's value.
    pub digits: String,
    /// Whether a decimal fraction follows the integer part.
    pub fraction: bool,
}

/// The numbering systems, read from the generated locale facts.
#[derive(Debug, Default)]
pub struct Numerals {
    /// Each decimal digit with its system's index and its value.
    digits: HashMap<char, (usize, u8)>,
    /// The decimal systems' ids, by index.
    decimal_systems: Vec<String>,
    /// Each additive symbol with its system's index and its value.
    symbols: HashMap<char, (usize, u64)>,
    /// The additive systems' ids, by index.
    additive_systems: Vec<String>,
    /// The decimal separators CLDR locales write.
    decimal_symbols: Vec<String>,
}

impl Numerals {
    /// The numbering systems of a locale facts export (`locale_facts.json`).
    pub fn from_facts(json: &serde_json::Value) -> Result<Numerals, String> {
        let mut numerals = Numerals::default();
        let systems = json["numbering_systems"]
            .as_object()
            .ok_or("locale facts without numbering_systems")?;
        for (name, digits) in systems {
            let digits = digits.as_str().ok_or("a system's digits are a string")?;
            let index = numerals.decimal_systems.len();
            numerals.decimal_systems.push(name.clone());
            for (value, digit) in digits.chars().enumerate() {
                numerals.digits.insert(digit, (index, value as u8));
            }
        }
        for (name, symbols) in json["additive_systems"]
            .as_object()
            .ok_or("locale facts without additive_systems")?
        {
            let index = numerals.additive_systems.len();
            numerals.additive_systems.push(name.clone());
            for (symbol, value) in symbols.as_object().ok_or("additive symbols")? {
                let symbol = symbol.chars().next().ok_or("an empty symbol")?;
                let value = value.as_u64().ok_or("a symbol's value")?;
                numerals.symbols.insert(symbol, (index, value));
            }
        }
        numerals.decimal_symbols = json["decimal_symbols"]
            .as_array()
            .ok_or("locale facts without decimal_symbols")?
            .iter()
            .filter_map(|symbol| symbol.as_str().map(str::to_string))
            .collect();
        Ok(numerals)
    }

    /// The value read as a numeral: a run of one decimal system's digits,
    /// optionally with a decimal fraction in the same system, or a
    /// well-formed additive numeral; `None` otherwise.
    pub fn read(&self, text: &str) -> Option<Reading> {
        if let Some((system, digits)) = self.decimal_run(text) {
            return Some(Reading {
                system,
                digits,
                fraction: false,
            });
        }
        for separator in &self.decimal_symbols {
            if let Some((integer, fraction)) = text.split_once(separator.as_str()) {
                let (Some((system, digits)), Some((fraction_system, _))) =
                    (self.decimal_run(integer), self.decimal_run(fraction))
                else {
                    continue;
                };
                if system == fraction_system {
                    return Some(Reading {
                        system,
                        digits,
                        fraction: true,
                    });
                }
            }
        }
        self.additive(text)
    }

    /// A nonempty run of one decimal system's digits, as that system and
    /// ASCII digits.
    pub fn decimal_run(&self, text: &str) -> Option<(String, String)> {
        let mut system = None;
        let mut digits = String::with_capacity(text.len());
        for character in text.chars() {
            let (index, value) = self.digits.get(&character)?;
            if *system.get_or_insert(*index) != *index {
                return None;
            }
            digits.push(char::from(b'0' + value));
        }
        Some((self.decimal_systems[system?].clone(), digits))
    }

    /// An additive numeral written in descending terms, each a units part
    /// (at most one tens symbol, then at most one units symbol; 1 when empty)
    /// times the run of multiplier symbols after it (each symbol worth 100
    /// or more): Ethiopic `፲፱፻፵፩` is 19 × 100 + 41.
    fn additive(&self, text: &str) -> Option<Reading> {
        let mut system = None;
        let mut total: u64 = 0;
        let mut units: Option<u64> = None;
        let mut tens_written = false;
        let mut units_written = false;
        let mut multiplier: u64 = 1;
        let mut last_multiplier = u64::MAX;
        let mut in_multiplier = false;
        let flush = |units: Option<u64>, multiplier: u64, total: &mut u64| {
            *total = total.checked_add(units.unwrap_or(1).checked_mul(multiplier)?)?;
            Some(())
        };
        for character in text.chars() {
            let (index, value) = *self.symbols.get(&character)?;
            if *system.get_or_insert(index) != index {
                return None;
            }
            if value >= 100 {
                multiplier = if in_multiplier {
                    multiplier.checked_mul(value)?
                } else {
                    value
                };
                in_multiplier = true;
                continue;
            }
            if in_multiplier {
                if multiplier >= last_multiplier {
                    return None;
                }
                flush(units, multiplier, &mut total)?;
                last_multiplier = multiplier;
                units = None;
                tens_written = false;
                units_written = false;
                in_multiplier = false;
            }
            if value >= 10 {
                if tens_written || units_written {
                    return None;
                }
                tens_written = true;
            } else {
                if units_written {
                    return None;
                }
                units_written = true;
            }
            units = Some(units.unwrap_or(0) + value);
        }
        if in_multiplier {
            if multiplier >= last_multiplier {
                return None;
            }
            flush(units, multiplier, &mut total)?;
        } else if let Some(units) = units {
            total = total.checked_add(units)?;
        }
        Some(Reading {
            system: self.additive_systems[system?].clone(),
            digits: total.to_string(),
            fraction: false,
        })
    }
}

#[cfg(test)]
mod tests;
