//! The toy corpus against the fake grammar: exercises the pipeline end to
//! end without FST archives.

mod common;

#[test]
fn fake_grammar_passes_the_toy_corpus() {
    let grammar = common::toy_grammar::fake_grammar();
    common::harness::run_corpus(&grammar, &[]);
}

/// TSV readers must not do CSV-style quoting: unit tables carry `"` and
/// `'` as written forms, and a quoting reader silently swallows every row
/// from the first `"` on. `read_rows` splits on tabs only.
#[test]
fn corpus_reader_treats_quotes_as_bytes() {
    let text = "id\tsentence\texpected_one_best_structure\texpected_spoken\tother_candidates\tdistance_of_alternatives\tforbidden\texpected_spans\tnotes\n\
    Q1\tIt's 5\"4 wide.\t# x\tx\t\"5\"4\" <Quantity> @integer 5 </>\tDifferentType\t\t5-8 5\"4\tquote in sentence and span text\n\
    Q2\tAfter the quote row.\t# y\ty\t\t\t\t\tstill parsed\n";
    let rows = common::harness::read_rows(text);
    assert_eq!(
        rows.len(),
        2,
        "the row after a quote-bearing row must survive"
    );
    assert_eq!(rows[0].sentence, "It's 5\"4 wide.");
    assert_eq!(rows[0].expected_spans, "5-8 5\"4");
    assert_eq!(rows[1].id, "Q2");
}

/// A span text may hold a `;`, the cell's separator: only a `;` before the
/// next entry's `start-end ` splits.
#[test]
fn a_semicolon_inside_a_span_text_does_not_split_it() {
    assert_eq!(
        common::harness::expected_spans("6-25 example.com/a=b;c=d;30-33 now"),
        vec![
            (6, 25, "example.com/a=b;c=d".to_string()),
            (30, 33, "now".to_string()),
        ]
    );
    assert_eq!(common::harness::expected_spans(""), vec![]);
}

/// The `"span text" <node>` cell holds span texts that themselves contain
/// quotes, escaped as the quark notation escapes them (`\"`, `\\`): a span
/// text that is exactly `"Hello,"`.
#[test]
fn quoted_span_text_uses_the_quark_escape_convention() {
    let entries = common::harness::quoted_entries(
        r#""\"Hello,\"" <Sequence> @item <Text> @symbol \" </> </>;"a\\b" <Text> @words x </>"#,
    );
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].0, "\"Hello,\"");
    assert_eq!(
        entries[0].1,
        r#"<Sequence> @item <Text> @symbol \" </> </>"#
    );
    assert_eq!(entries[1].0, "a\\b");
    assert_eq!(entries[1].1, "<Text> @words x </>");
    // `\xNN` escapes are bytes, decoded as UTF-8 together: U+00A0 is two.
    let entries = common::harness::quoted_entries(r#""a\xc2\xa0b" <Text> @words x </>"#);
    assert_eq!(entries[0].0, "a\u{a0}b");
}
