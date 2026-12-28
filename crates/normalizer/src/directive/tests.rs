use super::*;

/// The two tables a directive reads, at their smallest
/// ([`crate::testing::toy_grammar::MINIMAL_TABLES`]).
fn minimal() -> Catalogues {
    Catalogues::parse(std::str::from_utf8(crate::testing::toy_grammar::MINIMAL_TABLES).unwrap())
        .unwrap()
}

/// The tables of these rows.
fn tables(rows: &str) -> Catalogues {
    Catalogues::parse(&format!("# quark TABLES v1\n{rows}")).unwrap()
}

#[test]
fn a_written_span_is_a_directive_of_its_text() {
    let span = |start, end| CodepointRange::new(start, end);
    let found = with_written("I {l1Iv} in [x]", Vec::new(), &[span(2, 8), span(12, 13)]);
    let ranges: Vec<_> = found.iter().map(|directive| directive.range).collect();
    assert_eq!(ranges, [span(2, 8), span(12, 13)]);
    assert_eq!(found[0].node.to_string(), "<Text> @words {l1Iv} </>");
    // A written span inside a directive is the directive's.
    let sentence = "spell({ab}) and {cd}";
    let spelled = find(sentence, &minimal(), FOURS);
    let found = with_written(sentence, spelled.clone(), &[span(6, 10), span(16, 20)]);
    assert_eq!(found.len(), spelled.len() + 1);
    assert_eq!(
        found.last().unwrap().node.to_string(),
        "<Text> @words {cd} </>"
    );
}

/// Groups of up to four, the longer ones last, a run of up to four
/// digits whole.
const FOURS: DigitGroups = DigitGroups(Grouping::Fewest {
    size: 4,
    from: GroupFrom::Right,
    whole_up_to: 4,
});

/// The fewest groups of up to four, as equal as they can be, the longer
/// ones last: never a group of one, and a group of two only in a run of
/// five.
#[test]
fn a_run_is_said_in_the_fewest_even_groups() {
    let groups = |run: &str| FOURS.split(run);
    assert_eq!(groups("1234"), vec!["1234"]);
    assert_eq!(groups("12345"), vec!["12", "345"]);
    assert_eq!(groups("123456"), vec!["123", "456"]);
    assert_eq!(groups("5551234"), vec!["555", "1234"]);
    assert_eq!(groups("12345678"), vec!["1234", "5678"]);
    assert_eq!(groups("123456789"), vec!["123", "456", "789"]);
    assert_eq!(groups("2125550143"), vec!["212", "555", "0143"]);
    assert_eq!(groups("01626000001"), vec!["016", "2600", "0001"]);
    assert_eq!(groups("4901085612342"), vec!["490", "108", "561", "2342"]);
    assert_eq!(
        groups("4532015112830366"),
        vec!["4532", "0151", "1283", "0366"]
    );
}

/// The longer groups stand at the end the tables name, and the size bounds
/// every group.
#[test]
fn the_longer_groups_stand_at_the_named_end() {
    let left = DigitGroups(Grouping::Fewest {
        size: 4,
        from: GroupFrom::Left,
        whole_up_to: 4,
    });
    assert_eq!(left.split("2125550143"), vec!["2125", "550", "143"]);
    let fives = DigitGroups(Grouping::Fewest {
        size: 5,
        from: GroupFrom::Right,
        whole_up_to: 5,
    });
    assert_eq!(fives.split("9811045672"), vec!["98110", "45672"]);
    assert_eq!(fives.split("482913065731"), vec!["4829", "1306", "5731"]);
}

/// A table whose `spell` is `pairs` groups up to three digits whole, then
/// pairs, the last group three when the count is odd.
#[test]
fn spell_pairs_groups_in_pairs() {
    let groups = DigitGroups::parse(&minimal()).unwrap();
    assert_eq!(groups, DigitGroups::PAIRS);
    assert_eq!(groups.split("1"), vec!["1"]);
    assert_eq!(groups.split("123"), vec!["123"]);
    assert_eq!(groups.split("1234"), vec!["12", "34"]);
    assert_eq!(groups.split("12345"), vec!["12", "345"]);
    assert_eq!(groups.split("123456"), vec!["12", "34", "56"]);
    assert_eq!(groups.split("1234567"), vec!["12", "34", "567"]);
    assert_eq!(groups.split("123456789"), vec!["12", "34", "56", "789"]);
    assert_eq!(
        groups.split("1234567890"),
        vec!["12", "34", "56", "78", "90"]
    );
}

/// The tables name the groups; no table, a table without every key, or a
/// value out of range is an error.
#[test]
fn the_grammar_tables_name_the_groups() {
    assert_eq!(
        DigitGroups::parse(&tables(
            "digit_group_table\tsize\t4\ndigit_group_table\tfrom\tright\n\
         digit_group_table\tspell_groups\t1\n"
        )),
        Ok(FOURS)
    );
    let three = |size: &str, from: &str, groups: &str| {
        DigitGroups::parse(&tables(&format!(
            "digit_group_table\tsize\t{size}\ndigit_group_table\tfrom\t{from}\n\
         digit_group_table\tspell_groups\t{groups}\n"
        )))
    };
    assert_eq!(
        DigitGroups::parse(&tables("")),
        Err(DigitGroupsError::NoTable)
    );
    assert_eq!(
        DigitGroups::parse(&tables(
            "digit_group_table\tsize\t4\ndigit_group_table\tfrom\tright\n"
        )),
        Err(DigitGroupsError::MissingKey(SPELL_GROUPS))
    );
    assert_eq!(
        three("2", "right", "1"),
        Err(DigitGroupsError::SizeUnderThree(2))
    );
    assert_eq!(
        three("3", "middle", "1"),
        Err(DigitGroupsError::NoSuchEnd("middle".into()))
    );
    assert_eq!(
        DigitGroups::parse(&tables("digit_group_table\tspell\ttriples\n")),
        Err(DigitGroupsError::NotPairs("triples".into()))
    );
    assert_eq!(
        three("4", "right", "one"),
        Err(DigitGroupsError::NotANumber {
            key: SPELL_GROUPS,
            value: "one".into()
        })
    );
    // No groups, and more digits than a count holds, each refused as such.
    assert_eq!(three("4", "right", "0"), Err(DigitGroupsError::ZeroGroups));
    assert_eq!(
        three("4", "right", &usize::MAX.to_string()),
        Err(DigitGroupsError::Overflow {
            size: 4,
            groups: NonZeroUsize::MAX
        })
    );
}

/// Whitespace and commas break groups; the boundary is the comma pause.
#[test]
fn word_breaks_are_pauses_and_collapse() {
    assert_eq!(
        segments("ross, scott"),
        vec![
            (Boundary::First, "ross".to_string()),
            (Boundary::Pause, "scott".to_string())
        ]
    );
    assert_eq!(
        segments("a,b"),
        vec![
            (Boundary::First, "a".to_string()),
            (Boundary::Pause, "b".to_string())
        ]
    );
}

/// A symbol stands alone and joins with a plain gap on both sides.
#[test]
fn symbols_stand_alone_between_gaps() {
    assert_eq!(
        segments("a-v-a"),
        vec![
            (Boundary::First, "a".to_string()),
            (Boundary::Gap, "-".to_string()),
            (Boundary::Gap, "v".to_string()),
            (Boundary::Gap, "-".to_string()),
            (Boundary::Gap, "a".to_string()),
        ]
    );
}

#[test]
fn a_body_that_spells_nothing_is_not_a_directive() {
    assert_eq!(spell_structure("", &minimal(), DigitGroups::PAIRS), None);
    assert_eq!(spell_structure(" , ", &minimal(), DigitGroups::PAIRS), None); // word breaks alone
}

#[test]
fn directives_are_found_with_code_point_ranges_and_masked_out() {
    let sentence = "My name is spelled spell(david) spell(pesetsky)";
    let found = find(sentence, &minimal(), DigitGroups::PAIRS);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].range, CodepointRange::new(19, 31));
    assert_eq!(found[1].range, CodepointRange::new(32, 47));
    let masked = mask(sentence, &found);
    assert_eq!(masked.chars().count(), sentence.chars().count());
    assert_eq!(masked.trim_end(), "My name is spelled");
    // Text between and after directives is kept in place.
    let between = "a spell(x) b spell(yz) c";
    assert_eq!(
        mask(between, &find(between, &minimal(), DigitGroups::PAIRS)),
        format!("a {} b {} c", " ".repeat(8), " ".repeat(9))
    );

    // A non-ASCII neighbour: the masked string keeps every code point index.
    let accented = "Caf\u{e9} spell(a) now";
    let found = find(accented, &minimal(), DigitGroups::PAIRS);
    assert_eq!(found[0].range, CodepointRange::new(5, 13));
    assert_eq!(
        mask(accented, &found).chars().count(),
        accented.chars().count()
    );
}

/// The tables' names: every letter its capital, a digit its word in the
/// named groups, a mark its name or, unnamed, as written, the pause the
/// sound of the pause mark; nothing is dropped.
#[test]
fn the_grammar_tables_name_what_a_directive_says() {
    let tables = crate::testing::toy_grammar::tables(
        "spell_name_table\t1\tone\nspell_name_table\t2\ttwo\n\
       spell_name_table\t3\tthree\nspell_name_table\t4\tfour\n\
       spell_name_table\t-\tdash\nspell_name_table\t<\tless-than\n\
       spell_name_table\t.\tdot\nspell_name_table\twww\tWWW\n\
       spell_name_table\t\u{f8}\tO\n\
       mark_sound_table\t-\t,\nlinearizer_table\tpause_mark\t-\n\
       digit_group_table\tspell\tpairs\n",
    );
    let said = |body: &str| {
        let node = spell_structure(body, &tables, DigitGroups::parse(&tables).unwrap())
            .expect("a structure");
        assert_eq!(node.type_name, "Sequence");
        node.children()
            .map(|text| {
                let words = text.fields("words").next().and_then(|v| v.text());
                crate::letters::render(std::str::from_utf8(words.expect("words")).unwrap(), &tables)
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        said("hello-world 1234"),
        "H-E-L-L-O dash W-O-R-L-D, one two, three four"
    );
    assert_eq!(said("a<b"), "A less-than B");
    assert_eq!(said("WWW.ab"), "WWW dot A-B");
    assert_eq!(said("caf\u{e9}12"), "C-A-F-\u{c9}, one two");
    // A decomposed `é` is one letter, its combining mark kept with its base.
    assert_eq!(said("cafe\u{301}12"), "C-A-F-E\u{301}, one two");
    assert_eq!(said("Zo\u{308}e"), "Z-O\u{308}-E");
    // Only a letter keeps a mark: a digit is said without it.
    assert!(!said("1\u{301}2").contains("one\u{301}"));
    assert_eq!(said("ab\u{6771}\u{4eac}cd"), "A-B-\u{6771}-\u{4eac}-C-D");
    assert_eq!(said("stra\u{df}e"), "S-T-R-A-\u{df}-E");
    // A letter the table names says its name, whatever its case.
    assert_eq!(said("bj\u{f8}rn"), "B-J-O-R-N");
    assert_eq!(said("BJ\u{d8}RN"), "B-J-O-R-N");
    // A mark without a name is said as written.
    assert_eq!(said("a\u{2042}b"), "A \u{2042} B");
    // A digit of another script is a digit, grouped and named by its value:
    // full-width, Devanagari.
    assert_eq!(
        said("\u{ff11}\u{ff12}\u{ff13}\u{ff14}"),
        "one two, three four"
    );
    assert_eq!(said("\u{967}\u{968}-\u{ff13}"), "one two dash three");
    // A letter of any script is a letter, spelled as its capital.
    assert_eq!(said("\u{ff41}\u{3b2}1"), "\u{ff21}-\u{392}, one");
}

#[test]
fn a_sentence_without_a_directive_finds_nothing() {
    assert!(
        find(
            "Plain text, no markup at all.",
            &minimal(),
            DigitGroups::PAIRS
        )
        .is_empty()
    );
    assert!(find("spell without a paren", &minimal(), DigitGroups::PAIRS).is_empty());
}

/// A `(` inside a body is nested, no directive's: the scan resumes at the
/// marker that may open one there, and a run of unclosed markers is read in
/// one pass, the directive after it still found.
#[test]
fn a_nested_paren_is_no_directive_and_is_scanned_once() {
    let ranges = |sentence: &str| {
        find(sentence, &minimal(), DigitGroups::PAIRS)
            .iter()
            .map(|found| found.range)
            .collect::<Vec<_>>()
    };
    assert_eq!(ranges("spell(a(b)"), []);
    assert_eq!(ranges("spell(a spell(b)"), [CodepointRange::new(8, 16)]);
    assert_eq!(
        ranges("spell(\u{e9}bbbb(c) spell(d)"),
        [CodepointRange::new(15, 23)]
    );
    // A hundred thousand unclosed markers (600 kB): read once each, they take
    // milliseconds; read to the end once per marker (30 GB), seconds.
    let sentence = format!("{}spell(x)", "spell(".repeat(100_000));
    let started = std::time::Instant::now();
    let found = ranges(&sentence);
    let elapsed = started.elapsed();
    let end = sentence.chars().count();
    assert_eq!(found, [CodepointRange::new(end - 8, end)]);
    assert!(
        elapsed < std::time::Duration::from_millis(500),
        "{elapsed:?}"
    );
}

/// Spans that are empty, run past the sentence or overlap are refused.
#[test]
fn written_spans_that_do_not_fit_the_sentence_are_refused() {
    let span = |start, end| CodepointRange::new(start, end);
    assert!(WrittenSpans::new("ab", vec![span(1, 1)]).is_err());
    assert!(WrittenSpans::new("ab", vec![span(1, 3)]).is_err());
    assert!(WrittenSpans::new("abc", vec![span(0, 2), span(1, 3)]).is_err());
    let fits = WrittenSpans::new("abc", vec![span(2, 3), span(0, 1)]).unwrap();
    assert_eq!(fits.ranges(), [span(0, 1), span(2, 3)]);
}
