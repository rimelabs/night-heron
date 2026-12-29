//! CLDR plural rules (Unicode TR35, Part 3, Language Plural Rules) on
//! whole numbers, for the ordinal category of a written position or day.
//!
//! A rule is `condition (or condition)*`, a condition `relation (and
//! relation)*`, a relation `operand [% modulus] (= | !=) ranges`, ranges a
//! comma list of values and `low..high` ranges. On a whole number the
//! operands `n` and `i` are the number and the others (`v`, `w`, `f`, `t`,
//! `c`, `e`) are 0.
//!
//! Example: English `one` is `n % 10 = 1 and n % 100 != 11`, so 21 is `one`
//! and 11 is not.

/// Whether the whole number meets the rule; `None` when the rule does not
/// parse.
pub fn holds(rule: &str, number: u64) -> Option<bool> {
    let rule = rule.trim();
    if rule.is_empty() {
        return Some(true);
    }
    let mut held = false;
    for condition in rule.split(" or ") {
        let mut all = true;
        for relation in condition.split(" and ") {
            all &= relation_holds(relation.trim(), number)?;
        }
        held |= all;
    }
    Some(held)
}

fn relation_holds(relation: &str, number: u64) -> Option<bool> {
    let (expression, ranges, negated) = if let Some((left, right)) = relation.split_once("!=") {
        (left, right, true)
    } else {
        let (left, right) = relation.split_once('=')?;
        (left, right, false)
    };
    let mut parts = expression.split('%');
    let operand = match parts.next()?.trim() {
        "n" | "i" => number,
        "v" | "w" | "f" | "t" | "c" | "e" => 0,
        _ => return None,
    };
    let value = match parts.next() {
        Some(modulus) if parts.next().is_none() => {
            let modulus = modulus.trim().parse::<u64>().ok()?;
            operand.checked_rem(modulus)?
        }
        Some(_) => return None,
        None => operand,
    };
    let mut within = false;
    for range in ranges.split(',') {
        let range = range.trim();
        let (low, high) = match range.split_once("..") {
            Some((low, high)) => (low.parse::<u64>().ok()?, high.parse::<u64>().ok()?),
            None => {
                let value = range.parse::<u64>().ok()?;
                (value, value)
            }
        };
        within |= (low..=high).contains(&value);
    }
    Some(within != negated)
}

#[cfg(test)]
mod tests;
