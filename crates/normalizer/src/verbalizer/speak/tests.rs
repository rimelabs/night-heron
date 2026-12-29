use night_heron_structure::node::{Core, Node, Sequence, Text};

use super::*;
use crate::backend::{Arc, Path};
use crate::testing::fake_backend::FakeTransducer;
use night_heron_structure::envelope::MarkRole;

fn said(bytes: &[u8]) -> Path {
    Path {
        arcs: bytes
            .iter()
            .map(|byte| Arc {
                ilabel: 0,
                olabel: i32::from(*byte),
                weight: 0.0,
            })
            .collect(),
        weight: 0.0,
    }
}

// `12` by the rule set of index 0, between two words.
const REFERENCE: &[u8] = b"a \x1c\x01\x11\x12\x1d b";

#[test]
fn a_number_word_reference_is_replaced_by_its_words() {
    let labels: Vec<i32> = REFERENCE.iter().map(|b| i32::from(*b)).collect();
    let entry = FakeTransducer::new().with_entry(labels, vec![said(b"a twelve b")]);
    assert_eq!(
        expand_held_words(Some(&entry), REFERENCE, "Quantity"),
        Ok(b"a twelve b".to_vec())
    );
}

#[test]
fn bytes_without_a_reference_are_left_as_they_are() {
    let entry = FakeTransducer::new();
    assert_eq!(
        expand_held_words(Some(&entry), b"a b", "Quantity"),
        Ok(b"a b".to_vec())
    );
}

#[test]
fn a_reference_the_entry_cannot_read_has_no_path() {
    let entry = FakeTransducer::new();
    assert!(matches!(
        expand_held_words(Some(&entry), REFERENCE, "Quantity"),
        Err(UnverbalizableReason::NoPath { .. })
    ));
}

#[test]
fn literal_labels_are_said_with_their_held_words() {
    let transducer = FakeTransducer::new()
        .with_symbols(
            night_heron_structure::schema::symbol_table()
                .entries()
                .into_iter()
                .map(|(label, name)| (label as crate::backend::Label, name.to_string()))
                .collect(),
        )
        .with_function(|_| vec![said(REFERENCE)]);
    let mut verbalizer = Verbalizer::from_parts(
        Box::new(transducer),
        crate::verbalizer::order::OrderTable::parse(crate::testing::toy_grammar::ORDER).unwrap(),
        std::sync::Arc::new(
            crate::tables::LocaleTables::from_bytes(crate::testing::toy_grammar::FAKE_TABLES)
                .unwrap(),
        ),
    )
    .unwrap();
    let labels: Vec<i32> = REFERENCE.iter().map(|b| i32::from(*b)).collect();
    verbalizer.held_words = Some(Box::new(
        FakeTransducer::new().with_entry(labels, vec![said(b"a twelve b")]),
    ));
    assert_eq!(
        verbalizer.speak_labels(&[1, 2]).unwrap(),
        Some("a twelve b".to_string())
    );
}

#[test]
fn a_reference_without_held_words_is_refused() {
    assert!(matches!(
        expand_held_words(None, REFERENCE, "Quantity"),
        Err(UnverbalizableReason::Marshal { .. })
    ));
    assert_eq!(
        expand_held_words(None, b"a b", "Quantity"),
        Ok(b"a b".to_vec())
    );
}

/// A verbalizer whose every input says `best` at weight 1 and `second`
/// at `second_weight`.
fn verbalizer_saying(best: &'static [u8], second: &'static [u8], second_weight: f32) -> Verbalizer {
    let pairs: Vec<(crate::backend::Label, String)> = night_heron_structure::schema::symbol_table()
        .entries()
        .into_iter()
        .map(|(label, name)| (label as crate::backend::Label, name.to_string()))
        .collect();
    let transducer = FakeTransducer::new()
        .with_symbols(pairs)
        .with_function(move |_| {
            let mut best = said(best);
            let mut second = said(second);
            best.weight = 1.0;
            second.weight = second_weight;
            vec![best, second]
        });
    Verbalizer::from_parts(
        Box::new(transducer),
        crate::verbalizer::order::OrderTable::parse(crate::testing::toy_grammar::ORDER).unwrap(),
        std::sync::Arc::new(
            crate::tables::LocaleTables::from_bytes(crate::testing::toy_grammar::FAKE_TABLES)
                .unwrap(),
        ),
    )
    .unwrap()
}

fn forty_eight() -> Node {
    night_heron_structure::marshal::from_quark(
        &"<Quantity> @integer 48 </>".parse().unwrap(),
        night_heron_structure::marshal::Strictness::Strict,
    )
    .unwrap()
}

#[test]
fn a_second_spoken_form_at_the_best_weight_is_a_tie() {
    let verbalizer_with =
        |second_weight| verbalizer_saying(b"forty-eight", b"four eight", second_weight);
    assert_eq!(
        tied_spoken(&verbalizer_with(1.0), &forty_eight()),
        Ok(Some("four eight".to_string()))
    );
    assert_eq!(tied_spoken(&verbalizer_with(2.0), &forty_eight()), Ok(None));
}

#[test]
fn a_tied_form_writes_its_spelled_letters_hyphenated() {
    let verbalizer = verbalizer_saying(b"six \x1eA\x1f\x1eM", b"six \x1eP\x1f\x1eM", 1.0);
    assert_eq!(
        tied_spoken(&verbalizer, &forty_eight()),
        Ok(Some("six P-M".to_string()))
    );
}

#[test]
fn a_silent_sequence_item_leaves_no_double_space() {
    // A Sequence whose middle item speaks to nothing must not leave
    // "five  six": the sentence path collapses the gap and the candidate
    // path must match it byte for byte.
    let grammar = crate::testing::toy_grammar::fake_grammar();
    let node = Node::new(Core::Sequence(Sequence {
        items: vec![
            Node::new(Core::Text(Text::words("five"))),
            Node::new(Core::Text(Text::words(""))),
            Node::new(Core::Text(Text::words("six"))),
        ],
    }));
    assert_eq!(verbalize(&grammar.verbalizer, &node).unwrap(), "five six");
}

/// What a grammar with the fake tables and `rows` says for `quark`.
fn said_with(rows: &[u8], quark: &str) -> String {
    let tables = [crate::testing::toy_grammar::FAKE_TABLES, rows].concat();
    let grammar = crate::testing::toy_grammar::fake_grammar_with_tables(&tables);
    let node = night_heron_structure::marshal::from_quark(
        &quark.parse().unwrap(),
        night_heron_structure::marshal::Strictness::Strict,
    )
    .unwrap();
    verbalize(&grammar.verbalizer, &node).unwrap()
}

fn sequence_said(quark: &str) -> String {
    said_with(b"", quark)
}

#[test]
fn a_compound_mark_before_a_word_joins_it_where_the_grammar_says_so() {
    let joining = |quark| {
        said_with(
            b"linearizer_table\tcompound_hyphen\t-\nlinearizer_table\twritten_compound\t-\n",
            quark,
        )
    };
    let hand = "<Sequence> @item <Text> @words hand </> @item <Text> @symbol - </> @item <Text> @words colored </> </>";
    let price = "<Sequence> @item <Quantity> @integer 2 </> @item <Text> @symbol - </> @item <Text> @words price </> </>";
    assert_eq!(joining(hand), "hand-colored");
    assert_eq!(joining(price), "two-price");
    // A grammar that joins written words alone (ja) keeps the pause after
    // a read item.
    let written = |quark| said_with(b"linearizer_table\twritten_compound\t-\n", quark);
    assert_eq!(written(hand), "hand-colored");
    // A word that ends with a combining mark ends with the letter it marks.
    assert_eq!(
        written(
            "<Sequence> @item <Text> @words cafe\u{301} </> @item <Text> @symbol - </> @item <Text> @words colored </> </>"
        ),
        "cafe\u{301}-colored"
    );
    assert_eq!(written(price), "two , price");
    // A grammar that names no such mark says the pause.
    assert_eq!(sequence_said(hand), "hand , colored");
    assert_eq!(sequence_said(price), "two , price");
    // Before a number, it stays the pause.
    assert_eq!(
        joining(
            "<Sequence> @item <Quantity> @integer 2 </> @item <Text> @symbol - </> @item <Quantity> @integer 4 </> </>"
        ),
        "two , four"
    );
    assert_eq!(
        joining(
            "<Sequence> @item <Text> @words pre </> @item <Text> @symbol - </> @item <Quantity> @integer 4 </> </>"
        ),
        "pre , four"
    );
}

/// A full stop the classifier let end the sentence before a word domain
/// (MarkRole::SentenceStop on the reading's mark) is written onto the word
/// before it, after a closing bracket too with no pause; a stop without
/// that role is not written so.
#[test]
fn a_full_stop_the_classifier_lets_end_the_sentence_is_its_stop() {
    let grammar = crate::testing::toy_grammar::fake_grammar();
    let said = |items: &str, stop: Option<usize>| {
        let mut node = night_heron_structure::marshal::from_quark(
            &format!("<Sequence> {items}</>").parse().unwrap(),
            night_heron_structure::marshal::Strictness::Strict,
        )
        .unwrap();
        if let (Core::Sequence(sequence), Some(at)) = (&mut node.core, stop)
            && let Core::Text(text) = &mut sequence.items[at].core
        {
            text.role = Some(MarkRole::SentenceStop);
        }
        verbalize(&grammar.verbalizer, &node).unwrap()
    };
    let word = |words: &str| format!("@item <Text> @words {words} </> ");
    let mark = |symbol: &str| format!("@item <Text> @symbol {symbol} </> ");
    let home_it = word("home") + &mark(".") + &word("it");
    assert_eq!(said(&home_it, Some(1)), "home. it");
    assert_eq!(
        said(
            &(mark("(") + &word("home") + &mark(")") + &mark(".") + &word("it")),
            Some(3)
        ),
        "home. it"
    );
    assert_eq!(said(&home_it, None), "home it");
    assert_eq!(said(&(word("U") + &mark(".") + &word("S")), None), "U S");
}

/// A mark the classifier decided something of ([`MarkRole`]) is written as
/// it decided: a word's apostrophe joins the item before it to the word
/// after (`4` `'` `s` "four's", after a closing bracket with no pause), a
/// paired quotation mark hugs what it quotes; a mark with no role is not
/// joined so (`6’3` "six three").
#[test]
fn a_mark_the_classifier_decided_is_written_as_it_decided() {
    let grammar = crate::testing::toy_grammar::fake_grammar();
    let said = |items: &[(&str, Option<MarkRole>)]| {
        let quark: String = items
            .iter()
            .map(|(item, _)| format!("@item {item} "))
            .collect();
        let mut node = night_heron_structure::marshal::from_quark(
            &format!("<Sequence> {quark}</>").parse().unwrap(),
            night_heron_structure::marshal::Strictness::Strict,
        )
        .unwrap();
        if let Core::Sequence(sequence) = &mut node.core {
            for (item, (_, role)) in sequence.items.iter_mut().zip(items) {
                if let Core::Text(text) = &mut item.core {
                    text.role = *role;
                }
            }
        }
        verbalize(&grammar.verbalizer, &node).unwrap()
    };
    let four = ("<Quantity> @integer 4 </>", None);
    let mark = |symbol: &'static str, role| {
        (
            Box::leak(format!("<Text> @symbol {symbol} </>").into_boxed_str()) as &str,
            role,
        )
    };
    let s = ("<Text> @words s </>", None);
    assert_eq!(
        said(&[four, mark("'", Some(MarkRole::Apostrophe)), s]),
        "four's"
    );
    assert_eq!(said(&[four, mark("'", None), s]), "four s");
    assert_eq!(
        said(&[
            mark("(", None),
            four,
            mark(")", None),
            mark("'", Some(MarkRole::Apostrophe)),
            s
        ]),
        "four's"
    );
    assert_eq!(
        said(&[
            ("<Quantity> @integer 6 </>", None),
            mark("\u{2019}", None),
            ("<Quantity> @integer 3 </>", None)
        ]),
        "six three"
    );
    assert_eq!(
        said(&[
            mark("\"", Some(MarkRole::OpensQuotation)),
            ("<Quantity> @integer 5 </>", None),
            mark("\"", Some(MarkRole::ClosesQuotation)),
        ]),
        "\"five\""
    );
}

#[test]
fn a_stop_between_two_structures_is_the_pause() {
    let said = |items: &str| sequence_said(&format!("<Sequence> {items} </>"));
    let count = |digits: &str| format!("@item <Quantity> @integer {digits} </>");
    let mark = |mark: &str| format!("@item <Text> @symbol {mark} </>");
    // `10:5-6.11-14`: the dot between two ranges is the pause, as any mark
    // that ends a sentence is (`。`).
    assert_eq!(
        said(&[count("6"), mark("."), count("11")].join(" ")),
        "six , eleven"
    );
    assert_eq!(
        said(&[count("6"), mark("\u{3002}"), count("11")].join(" ")),
        "six , eleven"
    );
    // A mark that ends no sentence stays silent (`13:2`).
    assert_eq!(
        said(&[count("6"), mark(":"), count("11")].join(" ")),
        "six eleven"
    );
    // Beside a word, on either side (`Mt. 7`, `7. Mt`), it stays silent.
    assert_eq!(
        said(&["@item <Text> @words Mt </>".into(), mark("."), count("7")].join(" ")),
        "Mt seven"
    );
    assert_eq!(
        said(&[count("7"), mark("."), "@item <Text> @words Mt </>".into()].join(" ")),
        "seven Mt"
    );
    // Beside a number with a decimal fraction it is one of the numeral's
    // points (`$3.17.9`), and stays silent (the fake grammar says no
    // fraction).
    assert_eq!(
        said(
            &[
                count("3"),
                mark("."),
                "@item <Quantity> @integer 17 @decimal_tail 9 </>".into(),
            ]
            .join(" ")
        ),
        "three seventeen"
    );
}

#[test]
fn an_attachment_on_a_sequence_is_never_dropped() {
    // The items alone would read "Flight four hundred eighty-two"; the
    // possessive suffix on the whole Sequence goes to the verbalizer, which
    // has no reader for it, rather than vanishing.
    let grammar = crate::testing::toy_grammar::fake_grammar();
    let node = night_heron_structure::marshal::from_quark(
    &"<Sequence> @item <Text> @words Flight </> @item <Quantity> @integer 482 </> @suffix 's @suffix_function possessive </>"
      .parse()
      .unwrap(),
    night_heron_structure::marshal::Strictness::Strict,
  )
  .unwrap();
    assert!(!node.attachments.is_empty());
    assert!(verbalize(&grammar.verbalizer, &node).is_err());
}

/// A verbalizer that says `bytes` for every input.
fn saying(bytes: &'static [u8]) -> Verbalizer {
    let transducer = FakeTransducer::new()
        .with_symbols(
            night_heron_structure::schema::symbol_table()
                .entries()
                .into_iter()
                .map(|(label, name)| (label as crate::backend::Label, name.to_string()))
                .collect(),
        )
        .with_function(move |_| vec![said(bytes)]);
    Verbalizer::from_parts(
        Box::new(transducer),
        crate::verbalizer::order::OrderTable::parse(crate::testing::toy_grammar::ORDER).unwrap(),
        std::sync::Arc::new(
            crate::tables::LocaleTables::from_bytes(crate::testing::toy_grammar::FAKE_TABLES)
                .unwrap(),
        ),
    )
    .unwrap()
}

/// Words cut inside a character (the first two of `ご`'s three bytes) are
/// refused, never said with a replacement character; whole characters are
/// said.
#[test]
fn a_verbalizer_s_bytes_that_are_not_utf8_are_refused() {
    let quantity = night_heron_structure::marshal::from_quark(
        &"<Quantity> @integer 5 </>".parse().unwrap(),
        night_heron_structure::marshal::Strictness::Strict,
    )
    .unwrap();
    assert!(matches!(
        verbalize(&saying(b"\xe3\x81"), &quantity),
        Err(UnverbalizableReason::Marshal { .. })
    ));
    assert!(saying(b"\xe3\x81").speak_labels(&[1, 2]).is_err());
    assert_eq!(
        verbalize(&saying("\u{3054}".as_bytes()), &quantity).unwrap(),
        "\u{3054}"
    );
    assert_eq!(
        saying("\u{3054}".as_bytes()).speak_labels(&[1, 2]).unwrap(),
        Some("\u{3054}".to_string())
    );
}

/// A unit the tables do not class is a reason, never said as a count of no
/// unit.
#[test]
fn a_unit_the_catalogue_lacks_is_refused() {
    let grammar = crate::testing::toy_grammar::fake_grammar();
    let said = |unit: &str| {
        let node = night_heron_structure::marshal::from_quark(
            &format!("<Quantity> @integer 5 @unit {unit} </>")
                .parse()
                .unwrap(),
            night_heron_structure::marshal::Strictness::Strict,
        )
        .unwrap();
        verbalize(&grammar.verbalizer, &node)
    };
    assert!(said("curr-usd").is_ok());
    assert!(matches!(
      said("meter"),
      Err(UnverbalizableReason::Marshal { message }) if message.contains("meter")
    ));
}
