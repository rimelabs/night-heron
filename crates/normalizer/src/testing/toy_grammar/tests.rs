use super::*;

fn spoken(sentence: &str) -> String {
    fake_grammar().normalize(sentence).unwrap().text
}

#[test]
fn reads_what_the_toy_grammar_reads() {
    // February 29 is a date; a lowercase head governs its number; a
    // three-digit label pairs with "oh" and "hundred"; a year reads in
    // pairs, as the toy FAR reads it.
    assert_eq!(spoken("It is 2/29."), "It is February twenty-ninth.");
    assert_eq!(spoken("Take flight 482."), "Take flight four eighty-two.");
    assert_eq!(spoken("Gate 405."), "Gate four oh five.");
    assert_eq!(spoken("Gate 400."), "Gate four hundred.");
    assert_eq!(
        spoken("On 4/20/2000."),
        "On April twentieth, twenty hundred."
    );
    assert_eq!(
        spoken("On 4/20/2005."),
        "On April twentieth, twenty oh five."
    );
}

#[test]
fn spaces_anywhere_and_long_numbers_still_read() {
    assert_eq!(spoken("Seats  48."), "Seats forty-eight.");
    assert_eq!(spoken(" Seats 48. "), "Seats forty-eight.");
    // Past the readers' range a slash pair is read as written, not a panic.
    assert_eq!(spoken("Ratio 99999999999/2."), "Ratio 99999999999/2.");
}

#[test]
fn a_meridiem_is_spelled_as_hyphenated_capitals() {
    assert_eq!(spoken("Dinner at 6pm."), "Dinner at six P-M.");
}
