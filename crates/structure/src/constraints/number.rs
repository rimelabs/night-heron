//! Exact numeric values for the rules that compare them (R2, P3–P6, P8).
//!
//! A quantity's value is a signed fraction of decimal digit strings of any
//! length, so the rules order `9007199254740992` before `9007199254740993`
//! and `1/3` before `0.34`, as a float cannot.

use crate::distance::canonical_value;
use crate::node::Quantity;
use crate::signature::compare_digit_strings;
use crate::vocabulary::Sign;

/// The most digits a power may raise a value to; a larger power has no
/// exact value the rules compare (`10 @power 1000000`).
const MOST_DIGITS: usize = 4096;

/// A numeric value, `numerator / denominator`: `2.5` is 25/10, `1 1/2` is
/// 3/2. Both are ASCII digit runs without leading zeros (zero is `0`), the
/// denominator is never zero and zero is never negative.
#[derive(Clone, Debug)]
pub struct Number {
    negative: bool,
    numerator: Vec<u8>,
    denominator: Vec<u8>,
}

impl Number {
    /// The value of a quantity that is not a chain, its digit fields in ASCII
    /// digits; `None` for a chain, a zero denominator, digits that are not
    /// ASCII, zero raised to a negative power or a power past
    /// [`MOST_DIGITS`].
    pub(super) fn of_quantity(quantity: &Quantity) -> Option<Number> {
        if quantity.is_chain() {
            return None;
        }
        let value = canonical_value(quantity);
        let decimal = digits(&format!("{}{}", value.integer, value.fraction_digits))?;
        let scale = power_of_ten(value.fraction_digits.len());
        let (numerator, denominator) = match (&value.numerator, &value.denominator) {
            (Some(numerator), Some(denominator)) => {
                let (numerator, denominator) = (digits(numerator)?, digits(denominator)?);
                if denominator == b"0" {
                    return None;
                }
                (
                    add(
                        &multiply(&decimal, &denominator),
                        &multiply(&numerator, &scale),
                    ),
                    multiply(&scale, &denominator),
                )
            }
            _ => (decimal, scale),
        };
        let number = Number::signed(value.sign == Some(Sign::Negative), numerator, denominator);
        match &value.power {
            Some(power) => number.raised(power.parse().ok()?),
            None => Some(number),
        }
    }

    /// The value raised to a whole power, a negative power raising its
    /// reciprocal (`10^-2` is 1/100); the sign is the whole value's, as a
    /// quantity writes it (`-10^2` is -100). `None` for zero raised to a
    /// negative power and past [`MOST_DIGITS`].
    fn raised(self, exponent: isize) -> Option<Number> {
        let (numerator, denominator) = if exponent < 0 {
            if self.numerator == b"0" {
                return None;
            }
            (self.denominator, self.numerator)
        } else {
            (self.numerator, self.denominator)
        };
        let exponent = exponent.unsigned_abs();
        Some(Number::signed(
            self.negative,
            raise(&numerator, exponent)?,
            raise(&denominator, exponent)?,
        ))
    }

    /// A decimal written `-12.5`, `30` or `0.25`.
    pub(super) fn from_decimal(text: &str) -> Option<Number> {
        let (negative, text) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (integer, fraction) = text.split_once('.').unwrap_or((text, ""));
        Some(Number::signed(
            negative,
            digits(&format!("{integer}{fraction}"))?,
            power_of_ten(fraction.len()),
        ))
    }

    /// Whether the value is above zero.
    pub fn is_positive(&self) -> bool {
        !self.negative && self.numerator != b"0"
    }

    /// Whether the value is below zero.
    pub fn is_negative(&self) -> bool {
        self.negative
    }

    /// The value as a natural number, zero included (`2.0` is 2), `None`
    /// when it is negative, has a fraction, or is past `u64`, or its
    /// numerator or denominator past `u128`.
    pub fn natural(&self) -> Option<u64> {
        if self.negative {
            return None;
        }
        let numerator: u128 = std::str::from_utf8(&self.numerator).ok()?.parse().ok()?;
        let denominator: u128 = std::str::from_utf8(&self.denominator).ok()?.parse().ok()?;
        numerator
            .is_multiple_of(denominator)
            .then(|| u64::try_from(numerator / denominator).ok())
            .flatten()
    }

    fn signed(negative: bool, numerator: Vec<u8>, denominator: Vec<u8>) -> Number {
        Number {
            negative: negative && numerator != b"0",
            numerator,
            denominator,
        }
    }
}

impl From<u64> for Number {
    fn from(value: u64) -> Number {
        Number::signed(false, value.to_string().into_bytes(), b"1".to_vec())
    }
}

impl PartialEq for Number {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Number {}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Number {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self.negative, other.negative) {
            (false, true) => std::cmp::Ordering::Greater,
            (true, false) => std::cmp::Ordering::Less,
            (negative, _) => {
                let order = compare_digit_strings(
                    &multiply(&self.numerator, &other.denominator),
                    &multiply(&other.numerator, &self.denominator),
                );
                if negative { order.reverse() } else { order }
            }
        }
    }
}

impl std::hash::Hash for Number {
    /// Equal values may be different fractions (`1/2` and `5/10`), so the
    /// hash covers only what every way of writing a value shares: its sign.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.negative.hash(state);
        self.is_positive().hash(state);
    }
}

/// An ASCII digit run without its leading zeros, `0` for zero or empty;
/// `None` when a byte is not an ASCII digit.
fn digits(text: &str) -> Option<Vec<u8>> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(trimmed(text.as_bytes().to_vec()))
}

fn trimmed(mut digits: Vec<u8>) -> Vec<u8> {
    let zeros = digits.len() - crate::digits::significant(&digits).len();
    digits.drain(..zeros);
    if digits.is_empty() {
        digits.push(b'0');
    }
    digits
}

fn power_of_ten(exponent: usize) -> Vec<u8> {
    let mut digits = vec![b'1'];
    digits.resize(exponent + 1, b'0');
    digits
}

/// The sum of two digit runs.
fn add(left: &[u8], right: &[u8]) -> Vec<u8> {
    let mut sum = Vec::with_capacity(left.len().max(right.len()) + 1);
    let mut carry = 0;
    let (mut left, mut right) = (left.iter().rev(), right.iter().rev());
    loop {
        let (a, b) = (left.next(), right.next());
        if a.is_none() && b.is_none() {
            break;
        }
        let total = a.map_or(0, |digit| digit - b'0') + b.map_or(0, |digit| digit - b'0') + carry;
        sum.push(b'0' + total % 10);
        carry = total / 10;
    }
    if carry > 0 {
        sum.push(b'0' + carry);
    }
    sum.reverse();
    trimmed(sum)
}

/// The product of two digit runs.
fn multiply(left: &[u8], right: &[u8]) -> Vec<u8> {
    let mut columns = vec![0u64; left.len() + right.len()];
    for (i, a) in left.iter().rev().enumerate() {
        for (j, b) in right.iter().rev().enumerate() {
            columns[i + j] += u64::from(a - b'0') * u64::from(b - b'0');
        }
    }
    let mut carry = 0;
    let mut product = Vec::with_capacity(columns.len());
    for column in columns {
        let total = column + carry;
        product.push(b'0' + (total % 10) as u8);
        carry = total / 10;
    }
    product.reverse();
    trimmed(product)
}

/// A digit run raised to a power; `None` past [`MOST_DIGITS`].
fn raise(base: &[u8], exponent: usize) -> Option<Vec<u8>> {
    if base == b"0" || base == b"1" {
        return Some(if exponent == 0 {
            b"1".to_vec()
        } else {
            base.to_vec()
        });
    }
    if base.len().saturating_mul(exponent) > MOST_DIGITS {
        return None;
    }
    let mut result = b"1".to_vec();
    for _ in 0..exponent {
        result = multiply(&result, base);
    }
    Some(result)
}

#[cfg(test)]
mod tests;
