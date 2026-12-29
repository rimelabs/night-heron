//! The decimal digits of every script (Unicode general category Nd).

use std::sync::LazyLock;

/// Whether `character` is a decimal digit of any script (Unicode Nd: `7`,
/// `７`, `७`; not `½`, `②`).
pub fn is_decimal_digit(character: char) -> bool {
    static DECIMAL: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^\p{Nd}$").expect("a valid class"));
    DECIMAL.is_match(character.encode_utf8(&mut [0; 4]))
}

/// The value of a decimal digit of any script, `None` for any other
/// character. Unicode encodes each script's digits as one run of ten from
/// zero, so a digit's value is the count of digits just before it, modulo
/// ten.
pub fn decimal_value(character: char) -> Option<u32> {
    if !is_decimal_digit(character) {
        return None;
    }
    let before = (0..u32::from(character))
        .rev()
        .map_while(|code| char::from_u32(code).filter(|c| is_decimal_digit(*c)))
        .count();
    Some((before % 10) as u32)
}

/// A run of ASCII digits after its leading zeros: `007` is `7`, `000` is
/// empty. Every reading of a digit run by value strips its zeros here.
pub(crate) fn significant(digits: &[u8]) -> &[u8] {
    let zeros = digits.iter().take_while(|digit| **digit == b'0').count();
    &digits[zeros..]
}

/// A run of decimal digits of any script in ASCII digits (`１２` is `12`);
/// `None` for an empty text or one that holds anything else.
pub fn ascii_run(text: &str) -> Option<String> {
    text.chars()
        .map(|c| decimal_value(c).and_then(|value| char::from_digit(value, 10)))
        .collect::<Option<String>>()
        .filter(|digits| !digits.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A digit's value is its place in its script's run of ten.
    #[test]
    fn a_digit_of_any_script_has_its_value() {
        for zero in [
            '0',
            '\u{ff10}',
            '\u{966}',
            '\u{660}',
            '\u{1d7ce}',
            '\u{1d7d8}',
        ] {
            for value in 0..10 {
                let digit = char::from_u32(u32::from(zero) + value).unwrap();
                assert_eq!(decimal_value(digit), Some(value), "{digit}");
            }
        }
        for other in ['a', '\u{2460}', '\u{bd}', ' '] {
            assert_eq!(decimal_value(other), None, "{other}");
        }
    }

    #[test]
    fn a_run_is_digits_alone() {
        assert_eq!(ascii_run("\u{ff11}\u{ff12}"), Some("12".to_string()));
        assert_eq!(ascii_run("\u{967}a"), None);
        assert_eq!(ascii_run(""), None);
    }
}
