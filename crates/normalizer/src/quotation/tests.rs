use super::*;

/// What each quoting mark and apostrophe of `sentence` does, as English
/// writes them (`"` and `'` quote, `'` and `’` are apostrophes, `'s` the
/// possessive suffix).
fn quotations(sentence: &str) -> Quotations {
    let tables = crate::testing::toy_grammar::tables("linearizer_table\tpossessive_suffix\t's\n");
    let chars: Vec<char> = sentence.chars().collect();
    Quotations::of(&chars, Linearization::of(&tables))
}

/// The code points of `sentence` that close a quotation.
fn closing(sentence: &str) -> Vec<usize> {
    let quotations = quotations(sentence);
    (0..sentence.chars().count())
        .filter(|&at| quotations.at(at) == Some(Quote::Closes))
        .collect()
}

/// What the mark at `at` of `sentence` does.
fn quote(sentence: &str, at: usize) -> Option<Quote> {
    quotations(sentence).at(at)
}

#[test]
fn a_quotation_mark_closes_only_a_quotation_it_opened() {
    assert_eq!(closing(r#"The "Top 10" list"#), [11]);
    assert_eq!(closing(r#"The "Group 47" list"#), [13]);
    assert_eq!(closing(r#""Group 47""#), [9]);
    assert_eq!(closing(r#""Museum 2""#), [9]);
    assert_eq!(closing(r#""Top 10""#), [7]);
    // A closer glued after a word wins over the inches or feet of a height
    // quoted inside the quotation.
    assert_eq!(closing(r#""I am 5'6" tall," she said."#), [16]);
    assert_eq!(closing("Rated 'Excellent', it's 6' long"), [16]);
    // An apostrophe inside a word closes nothing.
    assert_eq!(closing("'Hello, it's me' he said, 6' tall"), [15]);
    // A list mark before the quotation does not stop it opening.
    assert_eq!(closing(r##"#"Zeiramu 2" (1994)"##), [11]);
    // With no such closer, the first glued after a digit closes, never the
    // inches that follow the quotation.
    assert_eq!(closing(r#"The "Top 10" list is 55" wide."#), [11]);
    assert_eq!(closing(r#"Samsung "The Frame" 55" TV"#), [18]);
    assert_eq!(closing(r#""Group 47" and a 12" pizza"#), [9]);
    assert_eq!(closing(r#""A 3" and "B 4""#), [4, 14]);
    assert_eq!(closing(r#"" "Museum 2" (1982)"#), [11]);
    assert_eq!(
        closing(concat!(
            r#"" In the following years, Andersch worked with the literary "#,
            r#"circle "Group 47", members of which included the authors"#
        )),
        [76]
    );
    assert_eq!(closing(r#"he said, "go." Then"#), [13]);
    // A mark after a space before closing punctuation or the end closes.
    assert_eq!(closing(r#"the reference "Act, 2006 ";"#), [25]);
    // Any mark the language's mark table says closes (the Arabic comma,
    // where it lists it), but a full stop that may open what it quotes.
    let arabic_comma = "the reference \"Act, 2006 \"\u{060C}";
    assert!(closing(arabic_comma).is_empty());
    let tables = crate::testing::toy_grammar::tables("mark_table\t\u{060C}\tcloses\n");
    let chars: Vec<char> = arabic_comma.chars().collect();
    let listed = Quotations::of(&chars, Linearization::of(&tables));
    assert_eq!(listed.at(25), Some(Quote::Closes));
    assert_eq!(closing(r#"John 2:5 "... do what he tells you""#), [34]);
    assert_eq!(closing(r#"read "Act 2006 ""#), [15]);
    // A mark spaced on both sides closes an open quotation.
    assert_eq!(closing(r#"read "Act " and"#), [10]);
    // A mark after a question mark closes; it opens nothing to pair with
    // the inches after it.
    assert_eq!(closing(r#""Why?", he asked about the 55" TV."#), [5]);
    // A mark after a number with no quotation open, or inside a word.
    assert!(closing(r#"a 12" pizza"#).is_empty());
    assert!(closing(r#"He is 5'6" tall"#).is_empty());
    assert!(closing("Repaired (11') and rock'n'roll").is_empty());
    // One mark never closes the other's quotation; an apostrophe before a
    // digit elides one and is closed by no foot sign.
    assert!(closing(r#""The 6' wall"#).is_empty());
    assert!(closing("In the '90s we built a 6' fence").is_empty());
    assert_eq!(closing("She made the 'Top 100' list"), [21]);
}

/// A single-quoted sentence is a quotation, its marks paired, the
/// apostrophes inside it apostrophes, and a mark no other pairs with hugs
/// the side it is glued to.
#[test]
fn each_mark_is_decided_once() {
    let patel = "She said, 'Dr. Patel will see you now.'";
    assert_eq!(quote(patel, 10), Some(Quote::Opens));
    assert_eq!(quote(patel, 38), Some(Quote::Closes));
    let inside = "'It's rock'n'roll,' she said";
    assert_eq!(quote(inside, 0), Some(Quote::Opens));
    assert_eq!(quote(inside, 3), Some(Quote::Apostrophe));
    assert_eq!(quote(inside, 10), Some(Quote::Apostrophe));
    assert_eq!(quote(inside, 12), Some(Quote::Apostrophe));
    assert_eq!(quote(inside, 18), Some(Quote::Closes));
    // Glued after a mark before the possessive suffix, an apostrophe.
    let law = "'R.J.'s Law' passing";
    assert_eq!(quote(law, 0), Some(Quote::Opens));
    assert_eq!(quote(law, 5), Some(Quote::Possessive));
    assert_eq!(quote(law, 11), Some(Quote::Closes));
    assert_eq!(quote("the 1990's", 8), Some(Quote::Possessive));
    // After a directive's closing paren, as after any mark: the directive
    // does not turn it into a quotation mark.
    let rockets = "spell(NASA)'s rockets' fuel";
    assert_eq!(quote(rockets, 11), Some(Quote::Possessive));
    assert!(closing(rockets).is_empty());
    // After a digit it is no letter of a word, which a reading may cut at
    // (`15°10'S`, minutes and a hemisphere).
    assert_eq!(quote("15\u{b0}10'S", 5), Some(Quote::Possessive));
    // Nested and mixed: each mark pairs with its own kind.
    let nested = r#""He said 'no' twice," she wrote"#;
    assert_eq!(quote(nested, 0), Some(Quote::Opens));
    assert_eq!(quote(nested, 9), Some(Quote::Opens));
    assert_eq!(quote(nested, 12), Some(Quote::Closes));
    assert_eq!(quote(nested, 20), Some(Quote::Closes));
    // Unpaired marks.
    assert_eq!(quote("the students' work", 12), Some(Quote::Unpaired));
    assert_eq!(quote("the '90s", 4), Some(Quote::Unpaired));
    assert_eq!(quote(r#"a 55" TV"#, 4), Some(Quote::Unpaired));
    assert_eq!(quote(r#"a " b"#, 2), Some(Quote::Unpaired));
    // Spaced on both sides, one opens and the next closes.
    let spaced = r#"say " hi " now"#;
    assert_eq!(quote(spaced, 4), Some(Quote::Opens));
    assert_eq!(quote(spaced, 9), Some(Quote::Closes));
    // The curly apostrophe is an apostrophe inside a word, and no other
    // character is a mark.
    assert_eq!(quote("it\u{2019}s", 2), Some(Quote::Apostrophe));
    assert_eq!(quote("a-b", 1), None);
}

#[test]
fn a_quotation_mark_opens_or_closes_by_its_sides() {
    let sides = |sentence: &str, at: usize| {
        let chars: Vec<char> = sentence.chars().collect();
        let tables = crate::testing::toy_grammar::tables("");
        let sides = QuoteSides::of(
            &chars,
            CodepointRange::new(at, at + 1),
            Linearization::of(&tables),
        );
        (sides.opens, sides.closes)
    };
    // `?",`: after a mark, before a comma, the mark closes.
    let why = r#""Why?", he asked about the 55" TV."#;
    assert_eq!(sides(why, 0), (true, false));
    assert_eq!(sides(why, 5), (false, true));
    assert_eq!(sides(why, 29), (false, true));
    // `.")`: after a full stop, before a bracket, it closes.
    let bracket = r#"(He said "go.") Then"#;
    assert_eq!(sides(bracket, 9), (true, false));
    assert_eq!(sides(bracket, 13), (false, true));
    // After opening punctuation, before a word, it opens.
    assert_eq!(sides(r#"("hi")"#, 1), (true, false));
    assert_eq!(sides("\u{201c}'hi", 1), (true, false));
    // The apostrophe inside `it's` neither opens nor closes; the one of
    // `'07` after a space may open.
    assert_eq!(sides("Rated it's fine", 8), (false, false));
    // What a word boundary passes over goes with the letter before it
    // (`cafe\u{301}'s`, Tamil `\u{ba4}\u{bae}\u{bbf}\u{bb4}\u{bcd}'s`,
    // `don\u{ad}'t`).
    assert_eq!(sides("cafe\u{301}'s", 5), (false, false));
    assert_eq!(
        sides("\u{ba4}\u{bae}\u{bbf}\u{bb4}\u{bcd}'s", 5),
        (false, false)
    );
    assert_eq!(quote("don\u{ad}'t", 4), Some(Quote::Apostrophe));
    assert_eq!(sides("the class of '07", 13), (true, false));
    // Spaced on both sides it does neither by its sides.
    assert_eq!(sides(r#"a " b"#, 2), (false, false));
    // After a colon or a list mark, before a word, it opens.
    assert_eq!(sides(r#"said:"hi""#, 5), (true, false));
    assert_eq!(sides(r##"#"Zeiramu 2" (1994)"##, 1), (true, false));
}

/// An apostrophe before a number pairs with the mark after it where the
/// two quote that number alone (`'5'`); a foot, minute or decade mark
/// stays unpaired (`5'10"`, `a 6' fence`, `'90s`).
#[test]
fn a_quoted_number_pairs_and_a_foot_mark_does_not() {
    let said = "He said '5' and then '10' twice.";
    assert_eq!(closing(said), [10, 24]);
    assert_eq!(quote(said, 8), Some(Quote::Opens));
    assert_eq!(quote(said, 21), Some(Quote::Opens));
    assert!(closing("He is 5'10\" tall.").is_empty());
    assert!(closing("a 6' fence").is_empty());
    assert!(closing("'90s").is_empty());
    assert!(closing("the '90s").is_empty());
    assert!(closing("In the '90s we built a 6' fence").is_empty());
    assert_eq!(quote("the '90s", 4), Some(Quote::Unpaired));
}

/// A facing quotation mark that closes pairs with the nearest open one
/// that opens; a closing mark with none open stays unpaired, an inch or
/// foot sign (`55” wide`, `5’10”`).
#[test]
fn a_facing_quotation_mark_pairs_with_the_one_that_opens() {
    let tables = crate::testing::toy_grammar::tables(concat!(
        "mark_table\t\u{201c}\topens\nmark_table\t\u{201d}\tcloses\n",
        "mark_table\t\u{2018}\topens\nmark_table\t\u{2019}\tcloses\n",
    ));
    let closing = |sentence: &str| {
        let chars: Vec<char> = sentence.chars().collect();
        let quotations = Quotations::of(&chars, Linearization::of(&tables));
        (0..chars.len())
            .filter(|&at| quotations.at(at) == Some(Quote::Closes))
            .collect::<Vec<_>>()
    };
    assert_eq!(closing("\u{201c}Catch 22\u{201d}"), [9]);
    assert_eq!(closing("\u{201c}8\u{201d}"), [2]);
    assert!(closing("a 55\u{201d} wide TV").is_empty());
    assert!(closing("5\u{2019}10\u{201d}").is_empty());
    assert_eq!(
        closing("\u{201c}He said \u{2018}hi\u{2019} twice\u{201d}"),
        [12, 19]
    );
    assert!(closing("don\u{2019}t").is_empty());
    // A closing mark that may be an apostrophe takes no quotation another
    // mark closes.
    assert_eq!(
        closing("\u{201c}My students\u{2019} score was 22\u{201d}"),
        [26]
    );
    assert_eq!(closing("\u{201c}Back in the \u{2019}90s\u{201d}"), [17]);
    assert_eq!(closing("\u{2018}fine\u{2019}"), [5]);
    assert_eq!(
        closing("\u{201c}She said \u{2018}hi\u{2019} to me\u{201d}"),
        [13, 20]
    );
    // A closer of a quotation opened after it leaves the apostrophe-like
    // mark its own quotation to close.
    assert_eq!(
        closing("He said \u{2018}fine\u{2019} and \u{201c}ok\u{201d}."),
        [13, 22]
    );
    assert_eq!(
        closing("\u{201c}He said \u{2018}no\u{2019}\u{201d} and \u{201c}left\u{201d}"),
        [12, 13, 24]
    );
    assert_eq!(
        closing("She chose \u{2018}5\u{2019} and he said \u{201c}ok\u{201d}."),
        [12, 29]
    );
    // An apostrophe-like mark whose sides cannot close closes nothing.
    assert_eq!(closing("\u{2018}the \u{2019}90s\u{2019}"), [9]);
    assert_eq!(closing("\u{201c}\u{2019}Twas\u{201d}"), [6]);
}

/// Facing marks pair by the language's own marks: de `„` opens and `“`
/// closes, fr `«` opens and `»` closes.
#[test]
fn a_languages_facing_marks_pair_by_its_mark_table() {
    let closing = |table: &str, sentence: &str| {
        let tables = crate::testing::toy_grammar::tables(table);
        let chars: Vec<char> = sentence.chars().collect();
        let quotations = Quotations::of(&chars, Linearization::of(&tables));
        (0..chars.len())
            .filter(|&at| quotations.at(at) == Some(Quote::Closes))
            .collect::<Vec<_>>()
    };
    let german = "mark_table\t\u{201e}\topens\nmark_table\t\u{201c}\tcloses\n";
    assert_eq!(closing(german, "Er sagte \u{201e}Ja\u{201c}."), [12]);
    let french = "mark_table\t\u{ab}\topens\nmark_table\t\u{bb}\tcloses\n";
    assert_eq!(closing(french, "Il a dit \u{ab} oui \u{bb}."), [15]);
}

/// A quotation set apart from what is around it is taken out of what the
/// classifier reads; one glued to a symbol outside it keeps its marks
/// there, so the symbol is read as written beside it.
#[test]
fn only_a_quotation_set_apart_is_taken_out() {
    let taken = |sentence: &str| {
        let tables =
            crate::testing::toy_grammar::tables("linearizer_table\tpossessive_suffix\t's\n");
        let mut chars: Vec<char> = sentence.chars().collect();
        let quotations = Quotations::of(&chars, Linearization::of(&tables));
        quotations
            .take_paired(&mut chars)
            .into_iter()
            .map(|(at, _)| at)
            .collect::<Vec<_>>()
    };
    assert_eq!(taken("say 'ok' now"), [4, 7]);
    assert_eq!(taken("set (\"a\" \"b\"/2) now"), [5, 7]);
    assert_eq!(taken("it is \"5\"/2"), Vec::<usize>::new());
}

/// A quotation is unambiguous only where the facing rule pairs its marks
/// and neither may be an apostrophe: never through a straight mark, which
/// may close as an inch or a foot sign, nor through `’`.
#[test]
fn only_facing_marks_that_are_no_apostrophe_make_an_unambiguous_quotation() {
    let tables = crate::testing::toy_grammar::tables(concat!(
        "linearizer_table\tpossessive_suffix\t's\n",
        "mark_table\t\u{201C}\topens\nmark_table\t\u{201D}\tcloses\n",
        "mark_table\t\u{2018}\topens\nmark_table\t\u{2019}\tcloses\n",
    ));
    let unambiguous = |sentence: &str| -> Vec<(usize, usize)> {
        let chars: Vec<char> = sentence.chars().collect();
        Quotations::of(&chars, Linearization::of(&tables))
            .unambiguous()
            .iter()
            .map(|range| (range.start, range.end))
            .collect()
    };
    assert_eq!(
        unambiguous("He wrote \u{201C}It ended. We left.\u{201D} twice."),
        [(9, 29)]
    );
    // The inner pair's `’` may be an apostrophe.
    assert_eq!(
        unambiguous("\u{201C}He said \u{2018}hi\u{2019} twice\u{201D}"),
        [(0, 20)]
    );
    for straight in [
        "I look forward to 'R.J.'s Law' passing.",
        r#"He said "go. The TV is 55" wide."#,
        r#"'go. She is 5'10" tall."#,
        "'cause it rained. The players' bus left.",
    ] {
        assert!(unambiguous(straight).is_empty(), "{straight}");
    }
}
