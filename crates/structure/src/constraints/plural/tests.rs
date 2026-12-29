use super::holds;

#[test]
fn english_ordinal_categories() {
    let one = "n % 10 = 1 and n % 100 != 11";
    assert_eq!(holds(one, 21), Some(true));
    assert_eq!(holds(one, 11), Some(false));
    assert_eq!(holds(one, 1), Some(true));
    assert_eq!(holds("n % 10 = 3 and n % 100 != 13", 113), Some(false));
}

#[test]
fn lists_ranges_and_disjunctions() {
    assert_eq!(holds("n = 2,3", 3), Some(true));
    assert_eq!(holds("n = 2,3", 4), Some(false));
    assert_eq!(holds("n % 100 = 2..4", 103), Some(true));
    assert_eq!(holds("n = 1 or n = 5", 5), Some(true));
    assert_eq!(holds("i = 0 or v != 0", 3), Some(false));
    assert_eq!(holds("", 7), Some(true));
}

#[test]
fn an_unknown_operand_does_not_parse() {
    assert_eq!(holds("x = 1", 1), None);
}

#[test]
fn a_rule_does_not_parse_when_a_later_condition_does_not() {
    assert_eq!(holds("n = 1 or x = 1", 1), None);
}

#[test]
fn a_modulus_is_one_positive_number() {
    assert_eq!(holds("n % 0 = 1", 5), None);
    assert_eq!(holds("n % 10 % 3 = 1", 4), None);
}
