use super::*;

/// A character a word boundary passes over is a word letter after a letter
/// and no other character.
#[test]
fn a_mark_is_a_word_letter_by_the_base_it_follows() {
    assert!(word_letter("a".chars(), '\u{301}'));
    assert!(!word_letter("1".chars(), '\u{301}'));
    assert!(!word_letter("".chars(), '\u{301}'));
    assert!(word_letter("e\u{301}".chars().rev(), '\u{ad}'));
    assert_eq!(trailing_word_letters("1ab\u{301}"), "ab\u{301}");
    assert_eq!(trailing_word_letters("x1\u{301}"), "");
    assert_eq!(leading_word_letters("a", "\u{301}b."), "\u{301}b");
    assert_eq!(leading_word_letters("1", "\u{301}b."), "");
}

/// A long run of marks after a letter is read in one pass: a rescan of the
/// run for each mark would not finish.
#[test]
fn the_word_letters_of_a_long_run_of_marks_are_read_in_one_pass() {
    let text = format!("a{}", "\u{301}".repeat(1 << 20));
    assert_eq!(leading_word_letters("", &text), text);
    assert_eq!(trailing_word_letters(&text), text);
    assert_eq!(trailing_word_letters(&format!("1{text}")), text);
}

/// A capital after a small letter begins a word only where more letters
/// follow it: a last capital stays in its word (`CoV`, `IoT`).
#[test]
fn a_last_capital_stays_in_its_word() {
    let boundaries = |text: &str| {
        let chars: Vec<char> = text.chars().collect();
        (1..chars.len())
            .filter(|&at| identifier_boundary(&chars, at))
            .collect::<Vec<_>>()
    };
    assert_eq!(boundaries("CoV"), Vec::<usize>::new());
    assert_eq!(boundaries("IoT"), Vec::<usize>::new());
    assert_eq!(boundaries("listAppend"), [4]);
    assert_eq!(boundaries("iPhone"), [1]);
    assert_eq!(boundaries("iOS"), [1]);
    assert_eq!(boundaries("JavaScript"), [4]);
    assert_eq!(boundaries("JPTokyo"), [2]);
}
