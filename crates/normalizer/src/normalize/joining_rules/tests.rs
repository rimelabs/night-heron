use super::*;
use night_heron_structure::catalogue::Catalogues;

#[test]
fn an_apostrophe_is_the_grammars() {
    // Tables that name the apostrophes hold to them.
    let tables = crate::testing::toy_grammar::tables(
        "linearizer_table\tapostrophes\t' \u{FF07}\n\
     linearizer_table\tpossessive_suffix\t's\n",
    );
    let named = Linearization::of(&tables);
    for c in ['\'', '\u{FF07}'] {
        assert!(named.apostrophe_char(c), "{c}");
    }
    for c in ['\u{2019}', '\u{2018}', '"', 's'] {
        assert!(!named.apostrophe_char(c), "{c}");
    }
    assert!(named.writes_possessive("\u{FF07}", "s"));
    assert!(!named.writes_possessive("\u{2019}", "s"));
    // Tables that name none hold no apostrophe.
    let none = crate::testing::toy_grammar::tables("linearizer_table\tapostrophes\t\n");
    let none = Linearization::of(&none);
    for c in ['\'', '\u{2019}'] {
        assert!(!none.apostrophe_char(c), "{c}");
    }
    // A possessive suffix opens with one of the tables' apostrophes.
    let curly = crate::testing::toy_grammar::tables(
        "linearizer_table\tapostrophes\t'\n\
     linearizer_table\tpossessive_suffix\t\u{2019}s\n",
    );
    assert!(Linearization::parse(&curly).is_err());
}

#[test]
fn a_mark_sounds_as_its_tables_say() {
    // A mark the tables give an empty sound is silent; one of no row is said
    // as written.
    let english = crate::testing::toy_grammar::tables("");
    let english = Linearization::of(&english);
    assert_eq!(english.mark_sound("["), Some(None));
    assert_eq!(english.mark_sound("\u{201c}"), Some(None));
    assert_eq!(english.mark_sound("."), Some(Some(".")));
    assert_eq!(english.mark_sound("\u{201e}"), None);
    let sounded = crate::testing::toy_grammar::tables("mark_sound_table\t*\tstar\n");
    assert_eq!(
        Linearization::of(&sounded).mark_sound("*"),
        Some(Some("star"))
    );
}

/// The quotation marks and the opening and closing punctuation of four
/// languages, each placed by its row of the mark table: an opening mark
/// hugs the word after it, a closing one the word before it, whatever
/// Unicode's Pi and Pf say of the curly quotes (de closes with `“`).
#[test]
fn a_mark_attaches_as_its_placement_says() {
    let german = crate::testing::toy_grammar::tables(
        "mark_sound_table\t\u{201e}\t\u{201e}\nmark_sound_table\t\u{201c}\t\u{201c}\n\
     mark_table\t\u{201e}\topens\nmark_table\t\u{201c}\tcloses\n",
    );
    assert_eq!(
        Linearization::of(&german).join([
            "Er", "sagte", "\u{201e}", "Hallo", "\u{201c}", "zu", "mir", "."
        ]),
        "Er sagte \u{201e}Hallo\u{201c} zu mir."
    );
    let french = crate::testing::toy_grammar::tables(
        "mark_table\t\u{ab}\topens\nmark_table\t\u{bb}\tcloses\n\
     mark_sound_table\t\u{ab}\t\u{ab}\nmark_sound_table\t\u{bb}\t\u{bb}\n",
    );
    assert_eq!(
        Linearization::of(&french).join(["Il", "dit", "\u{ab}", "Bonjour", "\u{bb}", "."]),
        "Il dit \u{ab}Bonjour\u{bb}."
    );
    let spanish = crate::testing::toy_grammar::tables("mark_table\t\u{bf}\topens\n");
    assert_eq!(
        Linearization::of(&spanish).join(["Dijo", "\u{bf}", "Qu\u{e9}", "?"]),
        "Dijo \u{bf}Qu\u{e9}?"
    );
    let japanese = crate::testing::toy_grammar::tables(
        "linearizer_table\tword_separator\tnone\n\
     mark_table\t\u{300c}\topens\nmark_table\t\u{300d}\tcloses\n\
     mark_table\t\u{3002}\tcloses\n",
    );
    assert_eq!(
        Linearization::of(&japanese).join([
            "\u{732b}",
            "\u{300c}",
            "\u{305f}\u{307e}",
            "\u{300d}",
            "\u{3002}",
            "Office"
        ]),
        "\u{732b}\u{300c}\u{305f}\u{307e}\u{300d}\u{3002}Office"
    );
    // A mark the table places nowhere is a word of its own.
    let unplaced = crate::testing::toy_grammar::tables("");
    assert_eq!(
        Linearization::of(&unplaced).join(["Dijo", "\u{bf}", "Qu\u{e9}", "?"]),
        "Dijo \u{bf} Qu\u{e9}?"
    );
    // A pause attaches by its own row: tables that place no comma leave it a
    // word apart.
    let english = crate::testing::toy_grammar::tables("");
    assert_eq!(
        Linearization::of(&english).join(["third", ",", "sixty"]),
        "third, sixty"
    );
    let comma = Catalogues::parse(
        &std::str::from_utf8(crate::testing::toy_grammar::MINIMAL_TABLES)
            .unwrap()
            .replace("mark_table\t,\tcloses\n", ""),
    )
    .unwrap();
    assert_eq!(
        Linearization::of(&comma).join(["third", ",", "sixty"]),
        "third , sixty"
    );
}

#[test]
fn a_grammar_sounds_the_runtime_marks_in_its_own_words() {
    let english = crate::testing::toy_grammar::tables("");
    let english = Linearization::of(&english);
    assert_eq!(english.mark_sound("-"), Some(Some(",")));
    assert_eq!(english.mark_sound("/"), Some(Some("slash")));
    // A mark of no table is said as written.
    assert_eq!(english.mark_sound("@"), None);
    let japanese = crate::testing::toy_grammar::tables(
        "mark_sound_table\t-\t\u{3001}\nmark_sound_table\t/\t\u{30b9}\u{30e9}\u{30c3}\u{30b7}\u{30e5}\n",
    );
    let japanese = Linearization::of(&japanese);
    assert_eq!(japanese.mark_sound("-"), Some(Some("\u{3001}")));
    assert_eq!(
        japanese.mark_sound("/"),
        Some(Some("\u{30b9}\u{30e9}\u{30c3}\u{30b7}\u{30e5}"))
    );
    // A sound attaches as the tables place it; a word attaches to nothing.
    let placed = crate::testing::toy_grammar::tables("mark_table\t\u{3001}\tcloses\n");
    let placed = Linearization::of(&placed);
    assert_eq!(placed.role_of("\u{3001}"), Some(Role::Previous));
    assert_eq!(placed.role_of(","), Some(Role::Previous));
    assert_eq!(
        placed.role_of("\u{30b9}\u{30e9}\u{30c3}\u{30b7}\u{30e5}"),
        None
    );
    // A pause mark that is silent (`#`), or has no row and is said as
    // written (`@`), gives no pause.
    for mark in ["#", "@"] {
        let soundless =
            crate::testing::toy_grammar::tables(&format!("linearizer_table\tpause_mark\t{mark}\n"));
        let soundless = Linearization::of(&soundless);
        assert_eq!(soundless.pause(), None, "{mark}");
    }
}

#[test]
fn a_bare_number_of_a_row_is_of_a_type_and_fields_the_row_names() {
    let node = |text: &str| {
        night_heron_structure::marshal::from_quark(
            &text.parse().unwrap(),
            night_heron_structure::marshal::Strictness::Strict,
        )
        .unwrap()
    };
    let rows = crate::testing::toy_grammar::tables(
        "linearizer_table\tnumbers_in_rows\tTemporalName.year Quantity.integer+decimal_tail\n",
    );
    let rows = Linearization::of(&rows);
    assert!(rows.parts_rows());
    for bare in [
        "<TemporalName> @year 2008 </>",
        "<Quantity> @integer 5118 </>",
        "<Quantity> @integer 4 @decimal_tail 5 </>",
    ] {
        assert!(rows.row_number(&node(bare)), "{bare}");
    }
    for other in [
        "<TemporalName> @month 5 @year 2008 </>",
        "<Quantity> @integer 5 @unit kilogram </>",
        "<Quantity> @integer 1 @numerator 1 @denominator 2 </>",
        "<SequencePosition> @value 3 @construction plain @written_form arabic_suffixed @suffix_written rd </>",
    ] {
        assert!(!rows.row_number(&node(other)), "{other}");
    }
    let empty = crate::testing::toy_grammar::tables("");
    let empty = Linearization::of(&empty);
    assert!(!empty.parts_rows());
    assert!(!empty.row_number(&node("<TemporalName> @year 2008 </>")));
}

#[test]
fn a_grammar_silences_only_the_marks_it_declares() {
    let declared = crate::testing::toy_grammar::tables("linearizer_table\tsilent_marks\t+\n");
    let declared = Linearization::of(&declared);
    assert!(declared.silences("+"));
    assert!(!declared.silences("-"));
    let empty = crate::testing::toy_grammar::tables("");
    assert!(!Linearization::of(&empty).silences("+"));
}
