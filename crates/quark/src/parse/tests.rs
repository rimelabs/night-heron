use super::*;

fn table() -> SymbolTable {
    SymbolTable::canonical(
        1,
        &["Quantity", "Text", "Interval"],
        &["integer", "decimal_tail", "unit", "from", "to", "words"],
        &["grouping"],
    )
    .unwrap()
}

fn label(table: &SymbolTable, name: &str) -> Label {
    table.label(name).unwrap()
}

fn bytes(text: &str) -> Vec<Label> {
    text.bytes().map(Label::from).collect()
}

#[test]
fn parses_a_node_with_text_fields_and_an_attribute() {
    let t = table();
    let mut labels = vec![label(&t, "<Quantity>"), label(&t, "@integer")];
    labels.extend(bytes("4"));
    labels.push(label(&t, "@unit"));
    labels.extend(bytes("curr-usd"));
    labels.push(label(&t, "~grouping"));
    labels.extend(bytes("pairs"));
    labels.push(label(&t, "</>"));
    let stream = parse(labels, &t).unwrap();
    assert_eq!(
        stream,
        Stream::single(
            Node::new("Quantity")
                .field("integer", "4")
                .field("unit", "curr-usd")
                .attribute("grouping", "pairs")
        )
    );
}

#[test]
fn parses_nested_nodes_and_empty_values() {
    let t = table();
    let labels = vec![
        label(&t, "<Interval>"),
        label(&t, "@from"),
        label(&t, "<Quantity>"),
        label(&t, "@integer"),
        b'1' as Label,
        label(&t, "</>"),
        label(&t, "@to"),
        label(&t, "<Quantity>"),
        label(&t, "@integer"),
        label(&t, "</>"),
        label(&t, "@unit"),
        label(&t, "~grouping"),
        label(&t, "</>"),
    ];
    let stream = parse(labels, &t).unwrap();
    let expected = Node::new("Interval")
        .child("from", Node::new("Quantity").field("integer", "1"))
        .child("to", Node::new("Quantity").field("integer", ""))
        .field("unit", "")
        .attribute("grouping", "");
    assert_eq!(stream, Stream::single(expected));
}

#[test]
fn parses_single_label_tokens() {
    let t = table();
    let mut labels = vec![label(&t, "<WORD>")];
    labels.extend(bytes("hello"));
    labels.push(label(&t, "<MARK>"));
    labels.extend(bytes(","));
    labels.push(label(&t, "<DIRECTIVE>"));
    labels.extend(bytes("<500>"));
    labels.push(label(&t, "<WORD>"));
    let stream = parse(labels, &t).unwrap();
    assert_eq!(
        stream.tokens,
        vec![
            Token::Word(Leaf::new("hello")),
            Token::Mark(Leaf::new(",")),
            Token::Directive(Leaf::new("<500>")),
            Token::Word(Leaf::new("")),
        ]
    );
}

#[test]
fn every_malformation_is_an_error_value() {
    let t = table();
    let open = label(&t, "<Quantity>");
    let close = label(&t, "</>");
    let field = label(&t, "@integer");
    let attribute = label(&t, "~grouping");
    let word = label(&t, "<WORD>");
    assert_eq!(parse([close], &t), Err(Error::UnbalancedClose { at: 0 }));
    assert_eq!(
        parse([open], &t),
        Err(Error::UnterminatedNode { opened_at: 0 })
    );
    assert_eq!(
        parse([open, field, open, field, close], &t),
        Err(Error::UnterminatedNode { opened_at: 0 })
    );
    assert_eq!(parse([field], &t), Err(Error::MemberOutsideNode { at: 0 }));
    assert_eq!(
        parse([b'a' as Label], &t),
        Err(Error::BytesOutsideValue { at: 0 })
    );
    assert_eq!(
        parse([word, b'a' as Label, word], &t).unwrap().tokens.len(),
        2
    );
    assert_eq!(
        parse([open, word, close], &t),
        Err(Error::TokenInsideNode { at: 1 })
    );
    assert_eq!(
        parse([open, attribute, open, close, close], &t),
        Err(Error::NodeInAttr { at: 2 })
    );
    assert_eq!(
        parse([open, b'x' as Label, close], &t),
        Err(Error::BytesOutsideValue { at: 1 })
    );
    assert_eq!(
        parse([open, open, close, close], &t),
        Err(Error::BytesOutsideValue { at: 1 })
    );
    assert_eq!(
        parse([open, field, open, close, b'x' as Label, close], &t),
        Err(Error::BytesOutsideValue { at: 4 })
    );
    assert_eq!(
        parse([999_999], &t),
        Err(Error::UnknownLabel {
            label: 999_999,
            at: 0
        })
    );
    assert_eq!(
        parse([0x1F0FFF], &t),
        Err(Error::VersionSymbolInStream { at: 0 })
    );
    assert_eq!(parse([word, 0xFF], &t), Err(Error::InvalidUtf8 { at: 1 }));
    assert_eq!(
        parse([word, b'a' as Label, b' ' as Label], &t),
        Err(Error::WhitespaceInValue { at: 1 })
    );
    assert_eq!(
        parse_single([word, b'a' as Label], &t),
        Err(Error::RootNotNode)
    );
    assert_eq!(parse_single([], &t), Err(Error::EmptyStream));
    assert_eq!(
        parse_single([open, close, open, close], &t),
        Err(Error::MultipleRoots)
    );
    assert_eq!(parse_single([open, close], &t), Ok(Node::new("Quantity")));
}

fn nested(t: &SymbolTable, depth: usize) -> Vec<Label> {
    let open = label(t, "<Quantity>");
    let close = label(t, "</>");
    let field = label(t, "@integer");
    let mut labels = Vec::new();
    for _ in 0..depth - 1 {
        labels.push(open);
        labels.push(field);
    }
    labels.push(open);
    for _ in 0..depth {
        labels.push(close);
    }
    labels
}

#[test]
fn nesting_is_capped_not_overflowed() {
    let t = table();
    let stream = parse(nested(&t, crate::MAX_DEPTH), &t).unwrap();
    assert_eq!(stream.single_node().unwrap().depth(), crate::MAX_DEPTH);
    let too_deep = parse(nested(&t, crate::MAX_DEPTH + 1), &t);
    assert_eq!(
        too_deep,
        Err(Error::NestingTooDeep {
            at: 2 * crate::MAX_DEPTH,
            limit: crate::MAX_DEPTH
        })
    );
    let million: Vec<Label> = std::iter::repeat_n(label(&t, "<Quantity>"), 1_000_000).collect();
    assert!(matches!(
        parse(million, &t),
        Err(Error::BytesOutsideValue { at: 1 })
    ));
}

/// Random label soup never panics (the smoke version of `tests/fuzz.rs`):
/// a deterministic xorshift over the table's labels.
#[test]
fn random_label_streams_never_panic() {
    let t = table();
    let mut alphabet: Vec<Label> = t.entries().iter().map(|(label, _)| *label).collect();
    alphabet.extend([0, b'a' as Label, b' ' as Label, 0xFF, 0xC3, 999_999]);
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..2_000 {
        let mut labels = Vec::new();
        let length = (state % 24) as usize;
        for _ in 0..length {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            labels.push(alphabet[(state % alphabet.len() as u64) as usize]);
        }
        let _ = parse(labels.iter().copied(), &t);
        let arcs: Vec<PathArc> = labels
            .iter()
            .map(|l| PathArc {
                ilabel: *l % 2,
                olabel: *l,
            })
            .collect();
        let consumed = arcs.iter().filter(|a| a.ilabel != 0).count();
        let _ = parse_path(&arcs, &t, &vec![b'x'; consumed]);
    }
}

/// The `$4.20` case: `OPEN` rides the arc that consumes `$`, the unit is
/// inserted, the digits are copied; the span must be `$4.20`, and the
/// trailing space consumed by a stray arc is trimmed.
#[test]
fn span_rule_keeps_the_consuming_arc_under_open() {
    let t = table();
    let input = b"pay $4.20 now";
    let word = label(&t, "<WORD>");
    let open = label(&t, "<Quantity>");
    let close = label(&t, "</>");
    let unit = label(&t, "@unit");
    let integer = label(&t, "@integer");
    let tail = label(&t, "@decimal_tail");
    let consume = |b: u8, o: Label| PathArc {
        ilabel: b as Label,
        olabel: o,
    };
    let insert = |o: Label| PathArc {
        ilabel: 0,
        olabel: o,
    };
    let copy = |b: u8| PathArc {
        ilabel: b as Label,
        olabel: b as Label,
    };
    let arcs = vec![
        insert(word),
        copy(b'p'),
        copy(b'a'),
        copy(b'y'),
        consume(b' ', 0),
        consume(b'$', open),
        insert(unit),
        insert(b'c' as Label),
        insert(b'u' as Label),
        insert(b'r' as Label),
        insert(b'r' as Label),
        insert(b'-' as Label),
        insert(b'u' as Label),
        insert(b's' as Label),
        insert(b'd' as Label),
        insert(integer),
        copy(b'4'),
        consume(b'.', tail),
        copy(b'2'),
        copy(b'0'),
        consume(b' ', close),
        insert(word),
        copy(b'n'),
        copy(b'o'),
        copy(b'w'),
    ];
    let stream = parse_path(&arcs, &t, input).unwrap();
    let spans: Vec<_> = stream
        .tokens
        .iter()
        .map(|token| token.span().unwrap())
        .collect();
    assert_eq!(
        spans,
        vec![
            ByteRange { start: 0, end: 3 },
            ByteRange { start: 4, end: 9 },
            ByteRange { start: 10, end: 13 },
        ]
    );
    assert_eq!(&input[4..9], b"$4.20");
    match &stream.tokens[1] {
        Token::Node(node) => assert_eq!(
            node.fields("unit").next().unwrap().text(),
            Some(&b"curr-usd"[..])
        ),
        other => panic!("expected a node, got {other:?}"),
    }
}

/// A non-whitespace byte deleted on an output-epsilon arc right after
/// CLOSE stays outside the node (the segment ends at CLOSE).
#[test]
fn node_span_ends_at_close() {
    let t = table();
    let word = label(&t, "<WORD>");
    let open = label(&t, "<Quantity>");
    let close = label(&t, "</>");
    let unit = label(&t, "@unit");
    let integer = label(&t, "@integer");
    let arc = |ilabel: Label, olabel: Label| PathArc { ilabel, olabel };
    let input = b"$4, x";
    let arcs = vec![
        arc(b'$' as Label, open),
        arc(0, unit),
        arc(0, b'U' as Label),
        arc(0, integer),
        arc(b'4' as Label, b'4' as Label),
        arc(0, close),
        arc(b',' as Label, 0),
        arc(b' ' as Label, 0),
        arc(0, word),
        arc(b'x' as Label, b'x' as Label),
    ];
    let stream = parse_path(&arcs, &t, input).unwrap();
    assert_eq!(
        stream.tokens[0].span(),
        Some(ByteRange { start: 0, end: 2 })
    );
    assert_eq!(
        stream.tokens[1].span(),
        Some(ByteRange { start: 4, end: 5 })
    );
}

#[test]
fn path_must_carry_the_input_bytes() {
    let t = table();
    let word = label(&t, "<WORD>");
    let arcs = vec![
        PathArc {
            ilabel: 0,
            olabel: word,
        },
        PathArc {
            ilabel: b'a' as Label,
            olabel: b'a' as Label,
        },
        PathArc {
            ilabel: b'b' as Label,
            olabel: b'b' as Label,
        },
    ];
    assert_eq!(parse_path(&arcs, &t, b"ab").unwrap().tokens.len(), 1);
    assert_eq!(
        parse_path(&arcs, &t, b"ax"),
        Err(Error::InputMismatch {
            at: 2,
            expected: b'x',
            found: b'b' as Label
        })
    );
}

#[test]
fn pure_insertion_node_has_an_empty_span() {
    let t = table();
    let open = label(&t, "<Quantity>");
    let close = label(&t, "</>");
    let arcs = vec![
        PathArc {
            ilabel: 0,
            olabel: open,
        },
        PathArc {
            ilabel: 0,
            olabel: close,
        },
    ];
    let stream = parse_path(&arcs, &t, b"").unwrap();
    assert_eq!(
        stream.tokens[0].span(),
        Some(ByteRange { start: 0, end: 0 })
    );
}

#[test]
fn path_must_consume_exactly_the_input() {
    let t = table();
    let arcs = vec![
        PathArc {
            ilabel: b'a' as Label,
            olabel: 0
        };
        4
    ];
    assert_eq!(
        parse_path(&arcs, &t, b"abc"),
        Err(Error::AlignmentMismatch {
            consumed: 4,
            input_length: 3
        })
    );
    assert_eq!(
        parse_path(&arcs[..2], &t, b"abc"),
        Err(Error::AlignmentMismatch {
            consumed: 2,
            input_length: 3
        })
    );
}

#[test]
fn trims_unicode_whitespace_and_survives_invalid_utf8() {
    let input = "\u{00A0}x\u{3000}".as_bytes();
    assert_eq!(
        trim_whitespace(
            input,
            ByteRange {
                start: 0,
                end: input.len()
            }
        ),
        ByteRange { start: 2, end: 3 }
    );
    let bad = b" \xFF ";
    assert_eq!(
        trim_whitespace(bad, ByteRange { start: 0, end: 3 }),
        ByteRange { start: 1, end: 2 }
    );
    assert_eq!(
        trim_whitespace(b"ab", ByteRange { start: 5, end: 9 }),
        ByteRange { start: 2, end: 2 }
    );
}
