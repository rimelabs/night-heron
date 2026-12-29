use super::{
    Readings, Shape, glued_after_digit, glued_point, glued_unspoken, merge_same_spoken,
    refuse_improved_on, unsaid_marks, word_cuts, words,
};
use crate::backend::{Arc, Label, Path};
use crate::classify::paths::{ParsedToken, TokenKind};
use crate::classify::tests::{format, node, node_kind, parsed, ranked_path, symbol_kind};
use crate::classify::*;
use crate::normalize::Linearization;
use crate::number_format::{Group, NumberFormat};
use night_heron_quark as quark;
use night_heron_structure::catalogue::Catalogues;
use night_heron_structure::marshal::to_quark;
use night_heron_structure::signature::signature;

/// Whether the mark at a code point of `chars` is an apostrophe between two
/// letters, as the sentence's quotation marks decide it.
fn in_word(
    chars: &[char],
    tables: &night_heron_structure::catalogue::Catalogues,
) -> impl Fn(usize) -> bool {
    let quotations = crate::quotation::Quotations::of(chars, Linearization::of(tables));
    move |at| quotations.in_word(at)
}

/// Whether the mark at a code point of `chars` is a word's apostrophe
/// before the possessive suffix, as the sentence's quotation marks decide
/// it.
fn before_possessive(
    chars: &[char],
    tables: &night_heron_structure::catalogue::Catalogues,
) -> impl Fn(usize) -> bool {
    let quotations = crate::quotation::Quotations::of(chars, Linearization::of(tables));
    move |at| quotations.before_possessive(at)
}

/// Removes from `paths` each one another improves on by the positions
/// `read_at` gives it ([`refuse_improved_on`]).
fn improved_on<T>(paths: &mut Vec<T>, read_at: impl Fn(&T) -> Vec<usize>) {
    let read: Vec<Shape> = paths
        .iter()
        .map(|path| Shape {
            refused: read_at(path)
                .into_iter()
                .map(|at| (Refusal::GluedMark, at))
                .collect(),
            cut: Vec::new(),
        })
        .collect();
    let read: Vec<&Shape> = read.iter().collect();
    let mut readings = Readings::from(std::mem::take(paths));
    refuse_improved_on(&mut readings, &read, |_| true);
    *paths = readings.into_iter().collect();
}

/// A path reading `text` byte by byte, each `(start, end)` of `nodes`
/// opened and closed around its bytes, and each byte at one of `marks`
/// read as a mark, under labels 300 (`<Identifier>`), 301 (`</>`), 302
/// (`<MARK>`) and 303 (`<WORD>`), every other byte outside a node a word.
fn path_with_nodes(text: &str, nodes: &[(usize, usize)], marks: &[usize]) -> Path {
    let mut arcs = Vec::new();
    let arc = |ilabel: Label, olabel: Label| Arc {
        ilabel,
        olabel,
        weight: 0.0,
    };
    let inside = |at: usize| nodes.iter().any(|&(s, e)| s <= at && at < e);
    for (at, byte) in text.bytes().enumerate() {
        if nodes.iter().any(|&(start, _)| start == at) {
            arcs.push(arc(0, 300));
        } else if !inside(at) {
            arcs.push(arc(0, if marks.contains(&at) { 302 } else { 303 }));
        }
        arcs.push(arc(Label::from(byte), Label::from(byte)));
        if nodes.iter().any(|&(_, end)| end == at + 1) {
            arcs.push(arc(0, 301));
        }
    }
    Path { arcs, weight: 0.0 }
}

#[test]
fn a_point_is_read_inside_a_node_only_where_it_leaves_nothing_unsaid() {
    let symbols = quark::SymbolTable::from_pairs([
        (300, "<Identifier>"),
        (301, "</>"),
        (302, "<MARK>"),
        (303, "<WORD>"),
    ])
    .expect("symbols");
    // `#INV-88.2041`: the code `#INV-88` ends at the point, and a decimal
    // `88.2041` reads the point but leaves the number sign a mark.
    let text = "#INV-88.2041";
    let code = path_with_nodes(text, &[(0, 7), (8, 12)], &[7]);
    let decimal = path_with_nodes(text, &[(5, 12)], &[0, 4]);
    assert_eq!(unsaid_marks(&code, &decimal, &[7], &[4], &symbols), [0]);
    // `206.272.4343`: the count `206` inside the telephone number.
    let text = "206.272.4343";
    let counts = path_with_nodes(text, &[(0, 3), (4, 12)], &[3]);
    let telephone = path_with_nodes(text, &[(0, 12)], &[]);
    assert!(unsaid_marks(&counts, &telephone, &[3, 7], &[], &symbols).is_empty());
    // `X1.2.3`: the word before the section `1.2.3` stays a word.
    let text = "X1.2.3";
    let ordinal = path_with_nodes(text, &[(0, 2), (3, 6)], &[2]);
    let section = path_with_nodes(text, &[(1, 6)], &[]);
    assert!(unsaid_marks(&ordinal, &section, &[2], &[], &symbols).is_empty());
    // `DRV-3.0.2`: the code `DRV-3` leaves its hyphen silent, so a section
    // `3.0.2` after the letters `DRV` and that hyphen read as a mark leaves
    // nothing unsaid; were the hyphen said, it would.
    let text = "DRV-3.0.2";
    let code = path_with_nodes(text, &[(0, 5), (6, 9)], &[5]);
    let section = path_with_nodes(text, &[(0, 3), (4, 9)], &[3]);
    assert!(unsaid_marks(&code, &section, &[5], &[3], &symbols).is_empty());
    assert_eq!(unsaid_marks(&code, &section, &[5], &[], &symbols), [3]);
}

/// Marks, points and nodes by the thousand are matched in one sweep: a
/// rescan of every node for every point of every mark would not finish.
#[test]
fn unsaid_marks_among_many_nodes_are_found_in_one_sweep() {
    let symbols = quark::SymbolTable::from_pairs([
        (300, "<Identifier>"),
        (301, "</>"),
        (302, "<MARK>"),
        (303, "<WORD>"),
    ])
    .expect("symbols");
    let count = 1 << 12;
    let text = "1.".repeat(count);
    let nodes: Vec<(usize, usize)> = (0..count).map(|pair| (2 * pair, 2 * pair + 2)).collect();
    let marks: Vec<usize> = (0..count).map(|pair| 2 * pair + 1).collect();
    let listed = path_with_nodes(&text, &nodes, &[]);
    let again = path_with_nodes(&text, &[], &marks);
    let points: Vec<usize> = nodes.iter().map(|&(_, end)| end).collect();
    assert_eq!(unsaid_marks(&listed, &again, &points, &[], &symbols), marks);
    // The first node ends at no point and the third's mark is silent.
    let expected: Vec<usize> = [marks[1]]
        .into_iter()
        .chain(marks[3..].iter().copied())
        .collect();
    assert_eq!(
        unsaid_marks(&listed, &again, &points[1..], &marks[2..3], &symbols),
        expected
    );
}

/// Whether [`glued_point`] holds for `mark` at `at` of `sentence`, under
/// the minimal tables with `rows` after them.
fn glued_under(rows: &str, mark: &str, sentence: &str, at: usize) -> bool {
    let tables = crate::testing::toy_grammar::tables(rows);
    let chars: Vec<char> = sentence.chars().collect();
    let range = CodepointRange::new(at, at + 1);
    let linearization = Linearization::of(&tables);
    let quotations = crate::quotation::Quotations::of(&chars, linearization);
    glued_point(mark, range, &chars, linearization, &|at| {
        quotations.role(at) == Some(MarkRole::Apostrophe)
    })
}

#[test]
fn a_glued_point_is_never_a_mark() {
    let point = |sentence: &str, at: usize| glued_under("", ".", sentence, at);
    assert!(point("M7.1", 2));
    assert!(point("揺れ7.1", 3));
    assert!(!point("7. 1", 1));
    assert!(!point("7.It", 1));
    // A domain the language marks as a word may follow a sentence's stop;
    // another domain, or a longer word, follows a name's.
    let word = |sentence: &str, at: usize| {
        let rows = ["it", "so", "us", "be", "me"]
            .map(|domain| format!("top_level_domain_table\t{domain}\tword\n"))
            .concat();
        glued_under(&rows, ".", sentence, at)
    };
    assert!(!word("went home.it was", 9));
    assert!(!word("done.so we", 4));
    assert!(!word("corriere.it", 8));
    assert!(!word("Visit example.it, then", 13));
    assert!(word("Hotels.com", 6));
    assert!(word("home.item", 4));
    assert!(word("home.it2", 4));
    // Inside an address the stop ends no sentence: one goes on after the
    // label, or opened before it.
    assert!(word("a@firma.it", 7));
    assert!(word("zoom.us/j/1", 4));
    assert!(word("youtu.be/x", 5));
    assert!(word("t.me/c", 1));
    assert!(word("example.it?q=1", 7));
    assert!(word("a.it.b", 1));
    assert!(word("https://example.it today", 15));
    assert!(word("www.home.it was", 8));
    assert!(word("(www.home.it was", 9));
    assert!(word("host.it:8080 then", 4));
    assert!(word("t.me:80", 1));
    // Prose goes on after the domain: the sentence's own stop, a question
    // mark, an apostrophe and its letters, straight or curly.
    assert!(!word("Visit example.it.", 13));
    assert!(!word("Did you go home.it?", 15));
    assert!(!word("I got home.it's late", 10));
    assert!(!word("I got home.it\u{2019}s late", 10));
    assert!(point("went home.it was", 9));
    assert!(!point("v.2", 1));
    assert!(!point("7.", 1));
    assert!(point(".30 in", 0));
    assert!(point("a .5% fee", 2));
    assert!(!point("ends. 5 more", 4));
    // A superscript is no digit (`m².5`); a digit of any script is (`१.५`).
    assert!(!point("m².5", 2));
    assert!(point("१.५", 1));
    assert!(!glued_under("", "-", "1-2", 1));
    let comma = |sentence: &str, at: usize| glued_under("", ",", sentence, at);
    let row_between = |sentence: &str, at: usize, between: &str| {
        let rows = format!(
            "linearizer_table\tnumbers_in_rows\tQuantity.integer+decimal_tail\n\
       linearizer_table\tbetween_digit_marks\t{between}\n"
        );
        glued_under(&rows, ",", sentence, at)
    };
    let row = |sentence: &str, at: usize| row_between(sentence, at, "/");
    // A language that groups by two keeps groups of two; one that groups the
    // last three and each two before (hi `1,00,000`) keeps those.
    let grouped = |sentence: &str, at: usize, primary: usize, secondary: usize| {
        let rows = format!(
            "linearizer_table\tgroup_size\t{primary}\n\
       linearizer_table\tsecondary_group_size\t{secondary}\n"
        );
        glued_under(&rows, ",", sentence, at)
    };
    assert!(grouped("1,00BC", 1, 2, 2));
    assert!(!grouped("1,00BC", 1, 3, 3));
    assert!(grouped("1,00,000BC", 1, 3, 2));
    assert!(!grouped("1,00,000BC", 1, 3, 3));
    assert!(grouped("10,000BC", 2, 3, 2));
    // The format is the tables', every part of it required.
    let tables = crate::testing::toy_grammar::tables("");
    assert_eq!(NumberFormat::parse(&tables), Ok(format('.', ',', 3, 3)));
    let indian_tables =
        crate::testing::toy_grammar::tables("linearizer_table\tsecondary_group_size\t2\n");
    assert_eq!(
        NumberFormat::parse(&indian_tables),
        Ok(format('.', ',', 3, 2))
    );
    assert!(NumberFormat::parse(&Catalogues::empty()).is_err());
    // Refused: two marks that read as one, a space folded or not, and a
    // group no byte counts.
    for refused in [
        "linearizer_table\tdecimal_mark\t,\n",
        "linearizer_table\tdecimal_mark\t\u{202f}\nlinearizer_table\tgroup_mark\t\u{a0}\n",
        "linearizer_table\tgroup_size\t0\n",
        "linearizer_table\tsecondary_group_size\t256\n",
        "linearizer_table\tgroup_size\t18446744073709551615\n",
    ] {
        let tables = crate::testing::toy_grammar::tables(refused);
        assert!(NumberFormat::parse(&tables).is_err(), "{refused:?}");
    }
    // A language that groups with `.` (de `10.000BC`): a `.` takes the group
    // mark's rules and a `,` the decimal point's.
    let mark = |mark: &str, sentence: &str, at: usize| {
        let dot = "linearizer_table\tdecimal_mark\t,\nlinearizer_table\tgroup_mark\t.\n";
        glued_under(dot, mark, sentence, at)
    };
    assert!(mark(".", "10.000BC", 2));
    assert!(!mark(".", "1.2.3", 1));
    // A full stop inside a name is one in a language that writes decimals
    // with another mark, and that mark before a letter is punctuation.
    assert!(mark(".", "Hotels.com", 6));
    assert!(!mark(".", "Ende.Haus", 4));
    assert!(!mark(".", "z.b.", 1));
    assert!(!mark(",", "ja,nein", 2));
    assert!(mark(",", "M7,1", 2));
    assert!(!mark(",", "7, 1", 1));
    // In a row of numbers, a grouped number keeps its comma.
    assert!(row("4,210 5,118 22", 1));
    assert!(!comma("4,210 5,118 22", 1));
    assert!(!row("10,000 people", 2));
    assert!(!row("1,2 3", 1));
    assert!(!row("2,443 2/3 innings", 1));
    // The mixed number's mark is the tables' `between_digit_marks`.
    assert!(row_between("2,443 2/3 innings", 1, ""));
    assert!(!row_between("2,443 2÷3 innings", 1, "/ ÷"));
    assert!(comma("10,000BC", 2));
    assert!(comma("1,000,000km", 1));
    assert!(comma("1,000,000's of users", 1));
    assert!(!comma("1,000,' said", 1));
    assert!(!comma("1,2,3", 1));
    assert!(!comma("2001,2002", 4));
    assert!(!comma("10, 000", 2));
    // A list of numbers, glued or not, keeps its commas.
    assert!(!comma("101,102,103", 3));
    assert!(!comma("120,121 and", 3));
    assert!(!comma("10,000", 2));
    // A number goes on past its groups with its decimal mark and a digit, or
    // with a mark and a letter; a row's next number may follow any spaces.
    assert!(comma("10,000.5km", 2));
    assert!(!comma("10,000.It", 2));
    assert!(comma("\u{a5}4,500/\u{4eba}", 2));
    assert!(!comma("4,500/3", 1));
    assert!(row("4,210  5,118 22", 1));
    assert!(point("Hotels.com", 6));
    assert!(point("rick.l.kennedy", 4));
    assert!(!point("7-9:30 p.m.", 8));
    assert!(!point("e.g. this", 1));
    assert!(!point("end.The", 3));
    assert!(!point("end. the", 3));
    // Before a letter of a script without case it may end the sentence.
    assert!(!point("OK.東京", 2));
    let mut paths = vec![1, 2, 3];
    let at_zero = |path: &i32| if *path != 2 { vec![0] } else { vec![] };
    improved_on(&mut paths, at_zero);
    assert_eq!(paths, vec![2]);
    improved_on(&mut paths, |_| vec![0]);
    assert_eq!(paths, vec![2]);
    // Every path reads one of two points so (`Mint.com-valuable ...
    // Mint.coms`): none improves on another, so all are kept; a path that
    // reads both is dropped, whichever position is found first.
    let mut paths = vec![1, 2, 3, 4];
    improved_on(&mut paths, |path| match path {
        1 => vec![4],
        4 => vec![9, 4],
        _ => vec![9],
    });
    assert_eq!(paths, vec![1, 2, 3]);
}

#[test]
fn a_symbol_glued_after_a_digit_is_never_said_as_nothing() {
    let chars: Vec<char> = "1/2 cup, 10:30/9:30c, 3BR/2BA, d20/Pathfinder"
        .chars()
        .collect();
    let slash = |at: usize, reading: &str| parsed(symbol_kind("/", reading), at, at + 1);
    let around = |before: &str, symbol: ParsedToken, after: &str| {
        let at = symbol.range.start;
        vec![
            parsed(node_kind(before), at - 1, at),
            symbol,
            parsed(node_kind(after), at + 1, at + 2),
        ]
    };
    let unspoken =
        crate::testing::toy_grammar::tables("linearizer_table\tunspoken_reading\tunspoken\n");
    let silent =
        |tokens: Vec<ParsedToken>| glued_unspoken(&tokens, 1, &chars, Linearization::of(&unspoken));
    // A grammar whose tables name no unspoken reading refuses none.
    let none = crate::testing::toy_grammar::tables("");
    let symbol = || around("Quantity", slash(1, "unspoken"), "Quantity");
    assert!(!glued_unspoken(
        &symbol(),
        1,
        &chars,
        Linearization::of(&none)
    ));
    assert!(silent(around("Quantity", slash(1, "unspoken"), "Quantity")));
    assert!(silent(around(
        "Identifier",
        slash(1, "unspoken"),
        "Quantity"
    )));
    assert!(!silent(around("Quantity", slash(1, "over"), "Quantity")));
    // Beside a clock time or a decade.
    assert!(!silent(around(
        "TemporalName",
        slash(14, "unspoken"),
        "TemporalName"
    )));
    assert!(!silent(around(
        "Quantity",
        slash(1, "unspoken"),
        "TemporalName"
    )));
    // After a digit, before a letter (`d20/Pathfinder`).
    assert!(silent(around(
        "Identifier",
        slash(34, "unspoken"),
        "Identifier"
    )));
    // A mark the grammar says between two bodies, read on its own by any
    // reading glued between two digits; beside a date it stays (`May
    // 6/19`), and after a digit before a letter it is said (`d20/P`).
    let tables = crate::testing::toy_grammar::tables("linearizer_table\tbetween_digit_marks\t/\n");
    let between =
        |tokens: Vec<ParsedToken>| glued_unspoken(&tokens, 1, &chars, Linearization::of(&tables));
    assert!(between(around("Quantity", slash(1, "slash"), "Quantity")));
    assert!(between(around("Quantity", slash(1, "per"), "Quantity")));
    assert!(!silent(around("Quantity", slash(1, "slash"), "Quantity")));
    assert!(!between(around(
        "TemporalName",
        slash(1, "slash"),
        "Quantity"
    )));
    assert!(!between(around(
        "Identifier",
        slash(34, "slash"),
        "Identifier"
    )));
}

#[test]
fn a_slash_before_a_decimal_s_leading_point_is_glued_after_a_digit() {
    let chars: Vec<char> = ".281/.347 1/. 2".chars().collect();
    assert!(glued_after_digit(
        CodepointRange { start: 4, end: 5 },
        &chars,
        '.'
    ));
    // A point that leads no digit is no decimal's.
    assert!(!glued_after_digit(
        CodepointRange { start: 11, end: 12 },
        &chars,
        '.'
    ));
    // Before a word of a script written without spaces it stays silent.
    let chars: Vec<char> = "¥4,500/人".chars().collect();
    assert!(!glued_after_digit(
        CodepointRange { start: 6, end: 7 },
        &chars,
        '.'
    ));
    let chars: Vec<char> = "２/16".chars().collect();
    assert!(!glued_after_digit(
        CodepointRange { start: 1, end: 2 },
        &chars,
        '.'
    ));
}

#[test]
fn a_word_is_never_cut_at_its_apostrophe() {
    let mut tables = crate::testing::toy_grammar::tables("");
    tables.insert(
        crate::normalize::LINEARIZER_TABLE,
        crate::normalize::POSSESSIVE_SUFFIX,
        "'s",
    );
    let chars: Vec<char> = "Haven't".chars().collect();
    let codepoints = |_: quark::ByteRange| CodepointRange::new(0, 0);
    let cut = ranked_path(
        0,
        vec![
            parsed(TokenKind::Word("Haven".into()), 0, 5),
            parsed(TokenKind::Mark("'".into()), 5, 6),
            parsed(TokenKind::Word("t".into()), 6, 7),
        ],
    );
    assert_eq!(
        word_cuts(
            &cut,
            &codepoints,
            Linearization::of(&tables),
            in_word(&chars, &tables),
            before_possessive(&chars, &tables)
        ),
        vec![5]
    );
    let whole = ranked_path(1, vec![parsed(TokenKind::Word("Haven't".into()), 0, 7)]);
    assert!(
        word_cuts(
            &whole,
            &codepoints,
            Linearization::of(&tables),
            in_word(&chars, &tables),
            before_possessive(&chars, &tables)
        )
        .is_empty()
    );
    // An apostrophe after a word's last letter ends the word (`students'`).
    let chars: Vec<char> = "students' books".chars().collect();
    let closing = ranked_path(
        0,
        vec![
            parsed(TokenKind::Word("students".into()), 0, 8),
            parsed(TokenKind::Mark("'".into()), 8, 9),
            parsed(TokenKind::Word("books".into()), 10, 15),
        ],
    );
    assert!(
        word_cuts(
            &closing,
            &codepoints,
            Linearization::of(&tables),
            in_word(&chars, &tables),
            before_possessive(&chars, &tables)
        )
        .is_empty()
    );
    // The possessive after a node is its suffix (`IV's` "the fourth's"),
    // after a word a cut.
    let possessive = |left: TokenKind| {
        ranked_path(
            0,
            vec![
                parsed(left, 0, 3),
                parsed(TokenKind::Mark("'".into()), 3, 4),
                parsed(TokenKind::Word("s".into()), 4, 5),
            ],
        )
    };
    let regnal = quark::Node::new("SequencePosition").field("value", "4");
    let chars: Vec<char> = "XIV's death".chars().collect();
    let read = possessive(TokenKind::Node(regnal));
    assert!(
        word_cuts(
            &read,
            &codepoints,
            Linearization::of(&tables),
            in_word(&chars, &tables),
            before_possessive(&chars, &tables)
        )
        .is_empty()
    );
    // In a language that names no possessive suffix the apostrophe is still
    // a letter of the word: the numeral and its `s` cut it.
    let none = crate::testing::toy_grammar::tables("");
    assert_eq!(
        word_cuts(
            &read,
            &codepoints,
            Linearization::of(&none),
            in_word(&chars, &none),
            before_possessive(&chars, &none)
        ),
        vec![3]
    );
    let chars: Vec<char> = "Haven't".chars().collect();
    let cut = ranked_path(
        0,
        vec![
            parsed(TokenKind::Word("Haven".into()), 0, 5),
            parsed(TokenKind::Mark("'".into()), 5, 6),
            parsed(TokenKind::Word("t".into()), 6, 7),
        ],
    );
    assert_eq!(
        word_cuts(
            &cut,
            &codepoints,
            Linearization::of(&none),
            in_word(&chars, &none),
            before_possessive(&chars, &none)
        ),
        vec![5]
    );
    let chars: Vec<char> = "Tim's".chars().collect();
    let word = possessive(TokenKind::Word("Tim".into()));
    assert_eq!(
        word_cuts(
            &word,
            &codepoints,
            Linearization::of(&tables),
            in_word(&chars, &tables),
            before_possessive(&chars, &tables)
        ),
        vec![3]
    );
    // Before more letters the apostrophe is no possessive's (`L'Oreal`).
    let chars: Vec<char> = "40L'Oreal".chars().collect();
    let measure = quark::Node::new("Quantity").field("unit", "liter");
    let cut = ranked_path(
        0,
        vec![
            parsed(TokenKind::Node(measure), 0, 3),
            parsed(TokenKind::Mark("'".into()), 3, 4),
            parsed(TokenKind::Word("Oreal".into()), 4, 9),
        ],
    );
    assert_eq!(
        word_cuts(
            &cut,
            &codepoints,
            Linearization::of(&tables),
            in_word(&chars, &tables),
            before_possessive(&chars, &tables)
        ),
        vec![3]
    );
}

/// An elided word parts the structure after it at its apostrophe where the
/// language writes it so (fr `l'OTAN`, it `dell'ONU`), and only there: a
/// word of two plain pieces (`aujourd'hui`) and a language without the
/// elision (en) keep the word whole.
#[test]
fn an_elided_word_parts_the_structure_after_it() {
    let mut french = crate::testing::toy_grammar::tables("");
    french.insert(
        crate::normalize::LINEARIZER_TABLE,
        crate::normalize::ELIDED_PREFIXES,
        "l' d' dell'",
    );
    let english = crate::testing::toy_grammar::tables("");
    let codepoints = |_: quark::ByteRange| CodepointRange::new(0, 0);
    let initialism = quark::Node::new("Text").field("spelled", "OTAN");
    let elided = |word: &str, text: &str| {
        let at = word.chars().count();
        let chars: Vec<char> = text.chars().collect();
        let path = ranked_path(
            0,
            vec![
                parsed(TokenKind::Word(word.into()), 0, at),
                parsed(TokenKind::Mark("'".into()), at, at + 1),
                parsed(TokenKind::Node(initialism.clone()), at + 1, chars.len()),
            ],
        );
        (chars, path)
    };
    for (word, text) in [("l", "l'OTAN"), ("L", "L’OTAN"), ("dell", "dell'ONU")] {
        let (chars, path) = elided(word, text);
        assert!(
            word_cuts(
                &path,
                &codepoints,
                Linearization::of(&french),
                in_word(&chars, &french),
                before_possessive(&chars, &french)
            )
            .is_empty(),
            "{text}"
        );
        assert_eq!(
            word_cuts(
                &path,
                &codepoints,
                Linearization::of(&english),
                in_word(&chars, &english),
                before_possessive(&chars, &english)
            ),
            vec![word.chars().count()],
            "{text}"
        );
    }
    let chars: Vec<char> = "aujourd'hui".chars().collect();
    let plain = ranked_path(
        0,
        vec![
            parsed(TokenKind::Word("aujourd".into()), 0, 7),
            parsed(TokenKind::Mark("'".into()), 7, 8),
            parsed(TokenKind::Word("hui".into()), 8, 11),
        ],
    );
    assert_eq!(
        word_cuts(
            &plain,
            &codepoints,
            Linearization::of(&french),
            in_word(&chars, &french),
            before_possessive(&chars, &french)
        ),
        vec![7]
    );
}

/// A long run of marks after a letter is read in one pass: a rescan of the
/// run for each mark would not finish.
#[test]
fn the_words_of_a_long_run_of_marks_are_read_in_one_pass() {
    let chars: Vec<char> = std::iter::once('a')
        .chain(std::iter::repeat_n('\u{301}', 1 << 20))
        .chain(" 1\u{301}\u{301} bc".chars())
        .collect();
    let length = chars.len();
    assert_eq!(
        words(&chars),
        [
            CodepointRange::new(0, (1 << 20) + 1),
            CodepointRange::new(length - 2, length)
        ]
    );
}

/// A candidate of `rendering` at `weight` and `rank`.
fn weighed(rendering: &str, weight: f64, rank: u32) -> Candidate {
    let node = node(rendering);
    Candidate {
        signature: signature(&node),
        node,
        source: CandidateSource {
            tier: CandidateTier::Analysis,
            grammar_weight: weight,
            grammar_weight_delta: 0.0,
            grammar_rank: rank,
            rows: Some(Vec::new()),
        },
        prior: 0.0,
        model_score: None,
    }
}

/// Of the candidates that say the same words, the cheapest alone stays,
/// wherever it stands, each dropped one a diagnostic and its prior the
/// cheapest's; those that say other words, or none, all stay.
#[test]
fn candidates_saying_the_same_words_merge_into_the_cheapest() {
    const CODE: &str = "<Identifier> @scheme unknown @separator none @segment 3 </>";
    const COUNT: &str = "<Quantity> @integer 3 </>";
    const YEAR: &str = "<TemporalName> @year 3 </>";
    const FOUR: &str = "<Quantity> @integer 4 </>";
    // The code's pause stands apart as the verbalizer writes it, which the
    // sentence joins as the count's.
    let speak = |node: &Node| match to_quark(node).to_string().as_str() {
        CODE => Some("three , four".to_string()),
        COUNT => Some("three, four".to_string()),
        YEAR => None,
        _ => Some("four".to_string()),
    };
    let mut candidates = vec![
        weighed(CODE, 2.0, 0),
        weighed(COUNT, 1.0, 1),
        weighed(YEAR, 3.0, 2),
        weighed(FOUR, 4.0, 3),
    ];
    for candidate in &mut candidates {
        candidate.prior = 0.25;
    }
    let mut diagnostics = Vec::new();
    let tables = crate::testing::toy_grammar::tables("");
    merge_same_spoken(
        &mut candidates,
        &mut diagnostics,
        Linearization::of(&tables),
        speak,
    );
    let kept: Vec<String> = candidates
        .iter()
        .map(|candidate| to_quark(&candidate.node).to_string())
        .collect();
    assert_eq!(kept, vec![COUNT, YEAR, FOUR]);
    let dropped: Vec<&str> = diagnostics
        .iter()
        .map(|diagnostic| match diagnostic {
            SpanDiagnostic::Refused {
                rendering, refusal, ..
            } => {
                assert_eq!(*refusal, Refusal::SameReading);
                rendering.as_str()
            }
            other => panic!("a twin is no grammar defect: {other:?}"),
        })
        .collect();
    assert_eq!(dropped, vec![CODE]);
    let priors: Vec<f64> = candidates.iter().map(|candidate| candidate.prior).collect();
    assert_eq!(priors, [0.5, 0.25, 0.25]);
}

/// In a language written without spaces two candidates whose words differ
/// only where the verbalizer spaces them say the same sentence and merge
/// (ja `2.5:1` a score and a ratio, "にてん ご たいいち"); in a spaced
/// language the same words spaced apart are other words and stay.
#[test]
fn an_unspaced_language_merges_words_that_differ_only_in_spacing() {
    const SCORE: &str = "<Quantity> @integer 2 </>";
    const RATIO: &str = "<Quantity> @integer 3 </>";
    let speak = |node: &Node| match to_quark(node).to_string().as_str() {
        SCORE => Some("にてん ご たいいち".to_string()),
        _ => Some("にてんご たいいち".to_string()),
    };
    let merged = |tables: &Catalogues| {
        let mut candidates = vec![weighed(SCORE, 1.0, 0), weighed(RATIO, 2.0, 1)];
        merge_same_spoken(
            &mut candidates,
            &mut Vec::new(),
            Linearization::of(tables),
            speak,
        );
        candidates.len()
    };
    let mut unspaced = crate::testing::toy_grammar::tables("");
    unspaced.insert(
        crate::normalize::LINEARIZER_TABLE,
        crate::normalize::WORD_SEPARATOR,
        "none",
    );
    assert_eq!(merged(&unspaced), 1);
    assert_eq!(merged(&crate::testing::toy_grammar::tables("")), 2);
}

/// A language whose group mark is a space as the classifier reads it (fr
/// U+202F) groups with spaces, which the weights and the scorer tell from a
/// space between two numbers: no mark of it is a glued point.
#[test]
fn a_group_mark_read_as_a_space_groups_with_spaces() {
    let rows = "linearizer_table\tdecimal_mark\t,\n\
              linearizer_table\tgroup_mark\t\u{202f}\n";
    let tables = crate::testing::toy_grammar::tables(rows);
    let format = NumberFormat::parse(&tables).unwrap();
    assert_eq!(format.group, Group::Spaced);
    assert!(!glued_under(rows, " ", "10 000km", 2));
    assert!(!glued_under(rows, "\u{202f}", "10\u{202f}000km", 2));
    assert!(glued_under(rows, ",", "M7,1", 2));
}

/// A mark is the bytes its path writes as it reads them after `<MARK>`: a
/// space the path deletes after it is no mark, and so nothing left unsaid
/// (`# 88.5`: the code `# 88` ends at the point; a decimal `88.5` after `#`
/// read as a mark and its space deleted leaves the `#` unsaid, not the
/// space).
#[test]
fn a_byte_deleted_after_a_mark_is_no_mark() {
    let symbols = quark::SymbolTable::from_pairs([
        (300, "<Identifier>"),
        (301, "</>"),
        (302, "<MARK>"),
        (303, "<WORD>"),
    ])
    .expect("symbols");
    let code = path_with_nodes("# 88.5", &[(0, 4)], &[4]);
    let arc = |ilabel: Label, olabel: Label| Arc {
        ilabel,
        olabel,
        weight: 0.0,
    };
    let copied = |byte: u8| arc(Label::from(byte), Label::from(byte));
    let decimal = Path {
        arcs: vec![
            arc(0, 302),
            copied(b'#'),
            arc(Label::from(b' '), 0),
            arc(0, 300),
            copied(b'8'),
            copied(b'8'),
            copied(b'.'),
            copied(b'5'),
            arc(0, 301),
        ],
        weight: 0.0,
    };
    assert_eq!(unsaid_marks(&code, &decimal, &[4], &[], &symbols), [0]);
}
