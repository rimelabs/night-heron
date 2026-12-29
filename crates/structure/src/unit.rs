//! The closed unit catalogue key.
//!
//! A key names one unit: the text of a `FIELD(unit)` or a `FIELD(per_unit)`
//! is a CLDR core unit identifier (Unicode TR35, Part 6, Unit Identifiers)
//! without a rate: `kilometer`, `square-meter`, `kilowatt-hour`, `percent`.
//! A currency is `curr-` and its lowercase ISO 4217 code (`curr-usd`); a
//! unit CLDR lacks is a private-use unit, `xxx-` and three to eight
//! lowercase letters or digits (`xxx-times`, `xxx-person`). A key never
//! divides: a rate is its `unit` over one `per_unit` key per denominator
//! unit (`km/h` is kilometer over hour). The one `-per-` a key may hold
//! comes before a CLDR unit constant, a single concentration like percent
//! (`part-per-1e6`).
//!
//! Which keys exist is CLDR's and the private-use list's
//! (`crate::constraints::units`); this module checks the syntax and splits
//! the key into factors without CLDR's unit list, so a product of CLDR
//! units stays one [`UnitFactor::Cldr`].

use std::fmt;

/// The separator between a unit's numerator and its denominator.
const PER: &str = "per";
/// The first token of a currency factor: `curr-usd`.
const CURRENCY: &str = "curr";
/// The first token of a private-use factor: `xxx-usdminor`.
const PRIVATE_USE: &str = "xxx";

/// One factor of a unit key's numerator or denominator.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum UnitFactor {
    /// A currency, `curr-` and its ISO 4217 code: `curr-usd`.
    Currency {
        /// The ISO 4217 code, lowercase as the key writes it (`usd`).
        code: String,
        /// The power its dimensionality prefix gives: 1 when there is none, 2
        /// for `square-`, 3 for `cubic-`, N for `powN-`.
        power: u8,
    },
    /// A private-use unit, `xxx-` and three to eight lowercase letters or
    /// digits: `xxx-usdminor`, `xxx-beat`.
    PrivateUse {
        /// The name after `xxx-` (`usdminor`).
        name: String,
        /// The power its dimensionality prefix gives, as for `Currency`.
        power: u8,
    },
    /// A run of CLDR single units, with any SI prefix and dimensionality
    /// prefix as written: `meter`, `kilometer`, `square-meter`,
    /// `kilowatt-hour`, `arc-minute`, `1e6`. Splitting a run into its single
    /// units needs CLDR's unit list, so a product of them is one factor.
    Cldr(String),
}

impl UnitFactor {
    /// Whether this factor is a currency.
    pub fn is_currency(&self) -> bool {
        matches!(self, UnitFactor::Currency { .. })
    }

    /// The text of a run of CLDR units (`kilometer`), `None` for a currency
    /// or a private-use unit.
    pub fn cldr_units(&self) -> Option<&str> {
        match self {
            UnitFactor::Cldr(units) => Some(units),
            _ => None,
        }
    }
}

impl fmt::Display for UnitFactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnitFactor::Currency { code, power } => {
                write_power(f, *power)?;
                write!(f, "{CURRENCY}-{code}")
            }
            UnitFactor::PrivateUse { name, power } => {
                write_power(f, *power)?;
                write!(f, "{PRIVATE_USE}-{name}")
            }
            UnitFactor::Cldr(units) => f.write_str(units),
        }
    }
}

fn write_power(f: &mut fmt::Formatter<'_>, power: u8) -> fmt::Result {
    match power {
        1 => Ok(()),
        2 => f.write_str("square-"),
        3 => f.write_str("cubic-"),
        power => write!(f, "pow{power}-"),
    }
}

/// One unit: a product of factors, divided by a CLDR unit constant when it
/// is a concentration (`part-per-1e6`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Unit {
    /// The factors of the product; never empty.
    pub factors: Vec<UnitFactor>,
    /// The unit constant after `-per-` (`1e6` in `part-per-1e6`); `None`
    /// when the key has no `-per-`.
    pub per_constant: Option<String>,
}

impl Unit {
    /// Parse a catalogue key. Returns `None` when the text is not a key of
    /// the form above: anything but lowercase ASCII letters, digits and single
    /// hyphens; a `-per-` before anything but one unit constant, a second one,
    /// or one at either end; a `curr-` without a three-letter code; an `xxx-`
    /// without a private-use name; a dimensionality prefix with no unit after
    /// it; or a `powN` outside 4 to 15 or with a leading zero (2 and 3 are
    /// spelled `square` and `cubic`).
    pub fn parse(key: &str) -> Option<Unit> {
        let tokens: Vec<&str> = key.split('-').collect();
        if !tokens.iter().all(|token| is_well_formed_token(token)) {
            return None;
        }
        let sides: Vec<&[&str]> = tokens.split(|token| *token == PER).collect();
        let (product, per_constant) = match sides.as_slice() {
            [product] => (product, None),
            [product, [constant]] if is_unit_constant(constant) => {
                (product, Some(constant.to_string()))
            }
            _ => return None,
        };
        let factors = parse_product(product)?;
        if factors.is_empty() {
            return None;
        }
        Some(Unit {
            factors,
            per_constant,
        })
    }

    /// The key as it travels on the wire.
    pub fn key(&self) -> String {
        self.to_string()
    }

    /// The sole factor of a unit with no constant divisor.
    pub fn single_factor(&self) -> Option<&UnitFactor> {
        match (self.factors.as_slice(), &self.per_constant) {
            ([factor], None) => Some(factor),
            _ => None,
        }
    }

    /// Whether any factor is a currency.
    pub fn is_currency(&self) -> bool {
        self.factors.iter().any(UnitFactor::is_currency)
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_product(f, &self.factors)?;
        if let Some(constant) = &self.per_constant {
            write!(f, "-{PER}-{constant}")?;
        }
        Ok(())
    }
}

/// A CLDR unit constant: digits without a leading zero, optionally an
/// exponent, `1e6`, `100`.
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

fn write_product(f: &mut fmt::Formatter<'_>, factors: &[UnitFactor]) -> fmt::Result {
    for (index, factor) in factors.iter().enumerate() {
        if index > 0 {
            f.write_str("-")?;
        }
        fmt::Display::fmt(factor, f)?;
    }
    Ok(())
}

/// A token is a nonempty run of lowercase ASCII letters and digits, and a
/// `pow` token is a canonical `powN`.
fn is_well_formed_token(token: &str) -> bool {
    if token.is_empty()
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        return false;
    }
    match token.strip_prefix("pow") {
        Some(digits) if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) => {
            power_prefix(token).is_some()
        }
        _ => true,
    }
}

/// The power a dimensionality prefix token gives, `None` for any other
/// token.
fn power_prefix(token: &str) -> Option<u8> {
    match token {
        "square" => Some(2),
        "cubic" => Some(3),
        _ => token
            .strip_prefix("pow")
            .filter(|digits| !digits.starts_with('0'))?
            .parse::<u8>()
            .ok()
            .filter(|power| (4..=15).contains(power)),
    }
}

/// Split one side of the key into factors: `curr-` and `xxx-` factors each
/// take their prefix and the token after it, a dimensionality prefix
/// attaches to the factor after it, and every other run of tokens is one
/// [`UnitFactor::Cldr`].
fn parse_product(tokens: &[&str]) -> Option<Vec<UnitFactor>> {
    let mut factors = Vec::new();
    let mut cldr_run: Vec<&str> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let (power, start) = match power_prefix(tokens[index]) {
            Some(power) => (power, index + 1),
            None => (1, index),
        };
        let token = *tokens.get(start)?;
        let factor = match token {
            CURRENCY => {
                let code = tokens.get(start + 1).filter(|code| {
                    code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_lowercase())
                })?;
                Some(UnitFactor::Currency {
                    code: code.to_string(),
                    power,
                })
            }
            PRIVATE_USE => {
                let name = tokens
                    .get(start + 1)
                    .filter(|name| (3..=8).contains(&name.len()))?;
                Some(UnitFactor::PrivateUse {
                    name: name.to_string(),
                    power,
                })
            }
            _ if power_prefix(token).is_some() => return None,
            _ => None,
        };
        match factor {
            Some(factor) => {
                if !cldr_run.is_empty() {
                    factors.push(UnitFactor::Cldr(cldr_run.join("-")));
                    cldr_run.clear();
                }
                factors.push(factor);
                index = start + 2;
            }
            None => {
                cldr_run.extend(&tokens[index..=start]);
                index = start + 1;
            }
        }
    }
    if !cldr_run.is_empty() {
        factors.push(UnitFactor::Cldr(cldr_run.join("-")));
    }
    Some(factors)
}

#[cfg(test)]
mod tests;
