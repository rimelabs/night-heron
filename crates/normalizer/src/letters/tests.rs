use super::*;

/// The tables of a language that joins a spelled run with `joiner`.
fn joined_by(joiner: &str) -> Catalogues {
    crate::testing::toy_grammar::tables(&format!("linearizer_table\tletter_joiner\t{joiner}\n"))
}

#[test]
fn spelled_letters_are_capitals_joined_by_the_language_s_joiner() {
    let hyphen = joined_by("-");
    assert_eq!(
        render(&format!("six {LETTER}A{JOIN}{LETTER}M."), &hyphen),
        "six A-M."
    );
    assert_eq!(
        render(&format!("{LETTER}A{JOIN}one{JOIN}{LETTER}C"), &hyphen),
        "A-one-C"
    );
    assert_eq!(
        render(&format!("fourteen {LETTER}C"), &hyphen),
        "fourteen C"
    );
    // Another language's joiner, of any length.
    assert_eq!(
        render(&format!("{LETTER}A{JOIN}{LETTER}M"), &joined_by("\u{30fb}")),
        "A\u{30fb}M"
    );
    assert_eq!(
        render(&format!("{LETTER}A{JOIN}{LETTER}M"), &joined_by(". ")),
        "A. M"
    );
}

#[test]
fn text_without_marks_is_unchanged() {
    assert_eq!(
        render("Coca-Cola at 3", &joined_by("\u{30fb}")),
        "Coca-Cola at 3"
    );
}

/// A word's edges are its base characters, what a word boundary passes over
/// read with them.
#[test]
fn a_word_s_edges_are_read_past_what_a_word_boundary_passes_over() {
    assert_eq!(last_base("cafe\u{301}"), Some('e'));
    assert_eq!(
        last_base("\u{ba4}\u{bae}\u{bbf}\u{bb4}\u{bcd}"),
        Some('\u{bb4}')
    );
    assert_eq!(last_base("caf\u{e9}"), Some('\u{e9}'));
    // A soft hyphen or a zero width joiner goes with the letter before it.
    assert_eq!(last_base("ab\u{ad}"), Some('b'));
    assert_eq!(last_base("a\u{200d}"), Some('a'));
    assert_eq!(first_base("\u{301}a"), Some('a'));
    assert_eq!(first_base("ab"), Some('a'));
    assert_eq!(last_base("\u{301}"), None);
    assert_eq!(last_base(""), None);
}

#[test]
fn dotted_letters_are_lowercase_with_a_period_and_a_run_s_pieces_apart() {
    assert_eq!(
        render_dotted(&format!("six {LETTER}A{JOIN}{LETTER}M.")),
        "six a. m.."
    );
    assert_eq!(
        render_dotted(&format!("{LETTER}A{JOIN}one{JOIN}{LETTER}C")),
        "a. one c."
    );
    assert_eq!(
        render_dotted(&format!("number four, {LETTER}A")),
        "number four, a."
    );
    // A combining mark stays with its letter, before the period.
    assert_eq!(render_dotted(&format!("{LETTER}E\u{301}")), "e\u{301}.");
    // An unmarked capital and a hyphen no mark joined are left as written.
    assert_eq!(render_dotted("A Coca-Cola"), "A Coca-Cola");
}
