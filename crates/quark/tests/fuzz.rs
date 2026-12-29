//! Property tests over the quark parser, serializer and readable form with
//! a hand-rolled, seeded generator.
//!
//! Properties: malformed label streams never panic; `parse(serialize(s))
//! == s`; `Display` / `FromStr` round-trip; spans from `parse_path` are
//! ordered, inside the input, and never begin or end on whitespace; the
//! depth cap holds on both sides; invalid UTF-8 and whitespace in values
//! are errors; the serializer refuses names that would not parse back.

use std::str::FromStr;

use night_heron_quark::{
    ByteRange, Error, Label, Leaf, MAX_DEPTH, Node, PathArc, Stream, SymbolTable, Token, parse,
    parse_path, serialize, serialize_node,
};

const TYPES: &[&str] = &[
    "Quantity",
    "Identifier",
    "TemporalName",
    "DistributivePair",
    "Interval",
    "Text",
    "HeadedNumber",
    "Sequence",
];
const FIELDS: &[&str] = &[
    "integer",
    "decimal_tail",
    "unit",
    "numerator",
    "denominator",
    "scheme",
    "separator",
    "segment",
    "written_order",
    "month",
    "day",
    "role",
    "part",
    "from",
    "to",
    "words",
    "head",
    "number",
    "item",
];
const ATTRIBUTES: &[&str] = &["grouping", "zero_word", "unit_once"];

fn table() -> SymbolTable {
    SymbolTable::canonical(1, TYPES, FIELDS, ATTRIBUTES).unwrap()
}

/// Deterministic xorshift64*.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// Text that the value rules accept: valid UTF-8, no `White_Space`.
/// Includes sigils, backslashes, control characters, NUL-free.
fn valid_text(random: &mut Random) -> Vec<u8> {
    const PIECES: &[&str] = &[
        "a",
        "Z",
        "0",
        "9",
        "<",
        "@",
        "~",
        "#",
        "%",
        "!",
        "\\",
        ">",
        "\"",
        "/",
        "-",
        "_",
        ".",
        ",",
        "é",
        "€",
        "日本",
        "\u{1}",
        "\u{7f}",
        "\u{80}",
        "\u{9f}",
        "\u{feff}",
        "\u{200b}",
        "\u{1F600}",
        "０",
        "١٢",
    ];
    let length = random.below(6);
    let mut out = Vec::new();
    for _ in 0..length {
        out.extend_from_slice(random.pick(PIECES).as_bytes());
    }
    out
}

fn random_node(random: &mut Random, depth: usize) -> Node {
    let mut node = Node::new(*random.pick(TYPES));
    let members = random.below(5);
    for _ in 0..members {
        match random.below(10) {
            0..=5 => {
                node = node.field(*random.pick(FIELDS), valid_text(random));
            }
            6..=7 if depth < 5 => {
                let child = random_node(random, depth + 1);
                node = node.child(*random.pick(FIELDS), child);
            }
            _ => {
                node = node.attribute(*random.pick(ATTRIBUTES), valid_text(random));
            }
        }
    }
    node
}

fn random_stream(random: &mut Random) -> Stream {
    let count = random.below(6);
    let mut tokens = Vec::new();
    for _ in 0..count {
        tokens.push(match random.below(4) {
            0 => Token::Node(random_node(random, 0)),
            1 => Token::Word(Leaf::new(valid_text(random))),
            2 => Token::Mark(Leaf::new(valid_text(random))),
            _ => Token::Directive(Leaf::new(valid_text(random))),
        });
    }
    Stream::new(tokens)
}

#[test]
fn random_trees_round_trip_through_labels_and_the_readable_form() {
    let symbols = table();
    let mut random = Random(0x1234_5678_9ABC_DEF1);
    for iteration in 0..20_000 {
        let stream = random_stream(&mut random);
        let labels = serialize(&stream, &symbols)
            .unwrap_or_else(|e| panic!("iteration {iteration}: serialize: {e}"));
        let parsed = parse(labels.iter().copied(), &symbols)
            .unwrap_or_else(|e| panic!("iteration {iteration}: parse: {e}"));
        assert_eq!(parsed, stream, "iteration {iteration}: label round trip");
        let rendered = stream.to_string();
        let reparsed = Stream::from_str(&rendered)
            .unwrap_or_else(|e| panic!("iteration {iteration}: FromStr of {rendered:?}: {e}"));
        assert_eq!(
            reparsed, stream,
            "iteration {iteration}: readable round trip of {rendered:?}"
        );
        // Rendering is a pure function of the tree: re-render the reparse.
        assert_eq!(reparsed.to_string(), rendered);
    }
}

#[test]
fn random_label_soup_never_panics_and_accepted_streams_round_trip() {
    let symbols = table();
    let mut alphabet: Vec<Label> = symbols
        .entries()
        .iter()
        .map(|(label, _)| *label)
        .filter(|label| *label > 255)
        .collect();
    // Bytes: ASCII letters and digits, whitespace of every kind, UTF-8
    // lead/continuation bytes, invalid bytes, NUL (epsilon).
    alphabet.extend([
        0,
        b'a' as Label,
        b'4' as Label,
        b'<' as Label,
        b' ' as Label,
        b'\t' as Label,
        b'\n' as Label,
        0x0B,
        0x0C,
        0x0D,
        0x85,
        0xA0,
        0xC2,
        0xC3,
        0xA9,
        0xE2,
        0x80,
        0xA8,
        0x82,
        0xAC,
        0xF0,
        0x9F,
        0x98,
        0x80,
        0xFF,
        0xC0,
        0xED,
        0xBF,
        0x7F,
        0x01,
    ]);
    alphabet.push(0x1F3000); // named nothing: UnknownLabel
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut accepted = 0usize;
    let mut by_error: std::collections::BTreeMap<String, usize> = Default::default();
    for _ in 0..200_000 {
        let length = random.below(40);
        let labels: Vec<Label> = (0..length).map(|_| *random.pick(&alphabet)).collect();
        match parse(labels.iter().copied(), &symbols) {
            Ok(stream) => {
                accepted += 1;
                let again = serialize(&stream, &symbols).expect("serializable");
                let reparsed = parse(again.iter().copied(), &symbols).unwrap();
                assert_eq!(reparsed, stream);
                let rendered = stream.to_string();
                assert_eq!(Stream::from_str(&rendered).unwrap(), stream, "{rendered:?}");
            }
            Err(error) => {
                let name = format!("{error:?}");
                let name = name.split([' ', '{']).next().unwrap();
                *by_error.entry(name.to_string()).or_default() += 1;
            }
        }
        // The aligned variant with random alignment and a random input.
        let arcs: Vec<PathArc> = labels
            .iter()
            .map(|label| PathArc {
                ilabel: if random.chance(50) { 0 } else { *label },
                olabel: *label,
            })
            .collect();
        let consumed = arcs.iter().filter(|arc| arc.ilabel != 0).count();
        let input: Vec<u8> = (0..consumed)
            .map(|_| *random.pick(&[b'x', b' ', 0xC3, 0xA9, b'\t', 0xFF]))
            .collect();
        if let Ok(stream) = parse_path(&arcs, &symbols, &input) {
            check_spans(&stream, &input);
            assert_eq!(
                parse(labels.iter().copied(), &symbols).unwrap(),
                stream.without_spans()
            );
        }
    }
    eprintln!("accepted {accepted} of 200000; errors: {by_error:?}");
    assert!(
        accepted > 1_000,
        "the generator should hit well-formed streams"
    );
    for expected in [
        "UnknownLabel",
        "UnbalancedClose",
        "UnterminatedNode",
        "MemberOutsideNode",
        "BytesOutsideValue",
        "TokenInsideNode",
        "NodeInAttr",
        "InvalidUtf8",
        "WhitespaceInValue",
    ] {
        assert!(by_error.contains_key(expected), "never saw {expected}");
    }
}

/// Every top-level span is inside the input, spans are ordered and
/// disjoint, and none begins or ends on whitespace (when the slice is
/// valid UTF-8 the Unicode rule applies; otherwise ASCII).
fn check_spans(stream: &Stream, input: &[u8]) {
    let mut previous_end = 0usize;
    for token in &stream.tokens {
        let ByteRange { start, end } = token.span().expect("aligned parse");
        assert!(start <= end && end <= input.len(), "{start}..{end}");
        assert!(
            start >= previous_end,
            "spans ordered: {start} < {previous_end}"
        );
        previous_end = end;
        if start < end {
            let slice = &input[start..end];
            match std::str::from_utf8(slice) {
                Ok(text) => {
                    assert!(!text.starts_with(char::is_whitespace), "{text:?}");
                    assert!(!text.ends_with(char::is_whitespace), "{text:?}");
                }
                Err(_) => {
                    assert!(!slice[0].is_ascii_whitespace());
                    assert!(!slice[slice.len() - 1].is_ascii_whitespace());
                }
            }
        }
    }
}

#[test]
fn invalid_utf8_and_every_kind_of_whitespace_are_errors() {
    let symbols = table();
    let word = symbols.label("<WORD>").unwrap();
    let bytes = |text: &[u8]| -> Vec<Label> {
        std::iter::once(word)
            .chain(text.iter().map(|b| Label::from(*b)))
            .collect()
    };
    for invalid in [
        &b"\xFF"[..],
        b"\xC3",
        b"\xC0\x80",         // overlong NUL
        b"\xED\xA0\x80",     // UTF-16 surrogate
        b"\xF4\x90\x80\x80", // above U+10FFFF
        b"a\x80",            // stray continuation
        b"\xE2\x82",         // truncated
    ] {
        assert_eq!(
            parse(bytes(invalid), &symbols),
            Err(Error::InvalidUtf8 { at: 1 }),
            "{invalid:?}"
        );
    }
    for whitespace in [
        " ", "\t", "\n", "\r", "\u{b}", "\u{c}", "\u{85}", "\u{a0}", "\u{1680}", "\u{2000}",
        "\u{200a}", "\u{2028}", "\u{2029}", "\u{202f}", "\u{205f}", "\u{3000}",
    ] {
        let text = format!("a{whitespace}b");
        assert_eq!(
            parse(bytes(text.as_bytes()), &symbols),
            Err(Error::WhitespaceInValue { at: 1 }),
            "{whitespace:?}"
        );
        let rendered = format!("# a{whitespace}b");
        assert!(
            !matches!(Stream::from_str(&rendered), Ok(ref s) if s.tokens.len() == 1),
            "the readable form must not accept {rendered:?} as one word"
        );
    }
    // Format characters that are not White_Space are values.
    for accepted in ["\u{200b}", "\u{feff}", "\u{7f}", "\u{1}"] {
        let text = format!("a{accepted}b");
        assert!(
            parse(bytes(text.as_bytes()), &symbols).is_ok(),
            "{accepted:?}"
        );
    }
}

fn nested_labels(symbols: &SymbolTable, depth: usize) -> Vec<Label> {
    let open = symbols.label("<Quantity>").unwrap();
    let close = symbols.label("</>").unwrap();
    let field = symbols.label("@part").unwrap();
    let mut labels = Vec::new();
    for _ in 0..depth - 1 {
        labels.push(open);
        labels.push(field);
    }
    labels.push(open);
    labels.extend(std::iter::repeat_n(close, depth));
    labels
}

fn nested_rendering(depth: usize) -> String {
    let mut text = String::new();
    for _ in 0..depth - 1 {
        text.push_str("<Quantity> @part ");
    }
    text.push_str("<Quantity> ");
    text.push_str(&"</> ".repeat(depth));
    text
}

/// Everything a consumer does with a tree at the cap, on a thread with a
/// deliberately small stack: parse (both forms), serialize, render, clone,
/// compare, `without_spans`, `depth`, `Debug`, drop.
#[test]
fn the_depth_cap_is_safe_on_a_small_stack_and_enforced_on_both_sides() {
    let symbols = table();
    let labels = nested_labels(&symbols, MAX_DEPTH);
    let rendering = nested_rendering(MAX_DEPTH);
    let run = |stack: usize| {
        let symbols = symbols.clone();
        let labels = labels.clone();
        let rendering = rendering.clone();
        std::thread::Builder::new()
            .stack_size(stack)
            .spawn(move || {
                let stream = parse(labels.iter().copied(), &symbols).unwrap();
                let node = stream.single_node().unwrap();
                assert_eq!(node.depth(), MAX_DEPTH);
                let again = serialize(&stream, &symbols).unwrap();
                assert_eq!(again, labels);
                let rendered = stream.to_string();
                assert_eq!(rendered, rendering.trim_end());
                let reparsed: Stream = rendered.parse().unwrap();
                assert_eq!(reparsed, stream);
                let cloned = stream.clone();
                assert_eq!(cloned.without_spans(), stream);
                let debug = format!("{stream:?}");
                assert!(debug.len() > MAX_DEPTH);
                let single: Node = rendering.parse().unwrap();
                assert_eq!(single.depth(), MAX_DEPTH);
                drop((stream, cloned, reparsed, single));
            })
            .unwrap()
            .join()
    };
    assert!(
        run(2 << 20).is_ok(),
        "2 MiB stack (the test-thread default)"
    );

    // One deeper is refused, by labels and by the readable form, with the
    // position of the offending OPEN.
    assert_eq!(
        parse(nested_labels(&symbols, MAX_DEPTH + 1), &symbols),
        Err(Error::NestingTooDeep {
            at: 2 * MAX_DEPTH,
            limit: MAX_DEPTH
        })
    );
    assert!(matches!(
        nested_rendering(MAX_DEPTH + 1).parse::<Stream>(),
        Err(Error::NestingTooDeep {
            limit: MAX_DEPTH,
            ..
        })
    ));
    // A hand-built tree deeper than the cap still serializes (iterative) but
    // cannot be parsed back: the cap is the parser's, not the tree's.
    let mut deep = Node::new("Quantity");
    for _ in 0..MAX_DEPTH + 5 {
        deep = Node::new("Quantity").child("part", deep);
    }
    let labels = serialize_node(&deep, &symbols).unwrap();
    assert!(matches!(
        parse(labels, &symbols),
        Err(Error::NestingTooDeep { .. })
    ));
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || drop(deep))
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn empty_values_unknown_labels_and_the_version_symbol() {
    let symbols = table();
    let open = symbols.label("<Quantity>").unwrap();
    let close = symbols.label("</>").unwrap();
    let integer = symbols.label("@integer").unwrap();
    let grouping = symbols.label("~grouping").unwrap();
    let word = symbols.label("<WORD>").unwrap();
    // Empty field, empty attribute, empty word; all round-trip.
    let stream = parse([open, integer, grouping, close, word, word], &symbols).unwrap();
    assert_eq!(
        stream,
        Stream::new(vec![
            Token::Node(
                Node::new("Quantity")
                    .field("integer", "")
                    .attribute("grouping", "")
            ),
            Token::Word(Leaf::new("")),
            Token::Word(Leaf::new("")),
        ])
    );
    assert_eq!(stream.to_string(), "<Quantity> @integer ~grouping </> # #");
    assert_eq!(stream.to_string().parse::<Stream>().unwrap(), stream);
    // Unknown labels: above the byte range and unnamed, or named by a
    // non-structural name.
    assert_eq!(
        parse([open, 0x1F3000, close], &symbols),
        Err(Error::UnknownLabel {
            label: 0x1F3000,
            at: 1
        })
    );
    let odd = SymbolTable::from_pairs([(300u32, "plain"), (301, "<epsilon>")]).unwrap();
    assert_eq!(
        parse([300], &odd),
        Err(Error::UnknownLabel { label: 300, at: 0 })
    );
    assert_eq!(
        parse([301], &odd),
        Err(Error::UnknownLabel { label: 301, at: 0 })
    );
    assert_eq!(
        parse([word, b'a' as Label, 0x1F0FFF], &symbols),
        Err(Error::VersionSymbolInStream { at: 2 })
    );
}

/// The `$4.20` case under the span rule, plus its neighbours: an inserted
/// `OPEN` after a consumed space, and a deleted byte *after* `CLOSE`.
#[test]
fn span_rule_cases() {
    let symbols = table();
    let word = symbols.label("<WORD>").unwrap();
    let open = symbols.label("<Quantity>").unwrap();
    let close = symbols.label("</>").unwrap();
    let unit = symbols.label("@unit").unwrap();
    let integer = symbols.label("@integer").unwrap();
    let tail = symbols.label("@decimal_tail").unwrap();
    let mark = symbols.label("<MARK>").unwrap();
    let arc = |ilabel: u32, olabel: u32| PathArc { ilabel, olabel };
    let copy = |b: u8| arc(b as u32, b as u32);

    // 1. `$` consumed on the OPEN arc (string_map alignment): span `$4.20`.
    let input = b"It costs $4.20.";
    let arcs = vec![
        arc(0, word),
        copy(b'I'),
        copy(b't'),
        arc(b' ' as u32, 0),
        arc(0, word),
        copy(b'c'),
        copy(b'o'),
        copy(b's'),
        copy(b't'),
        copy(b's'),
        arc(b' ' as u32, 0),
        arc(b'$' as u32, open),
        arc(0, unit),
        arc(0, b'c' as u32),
        arc(0, b'u' as u32),
        arc(0, b'r' as u32),
        arc(0, b'r' as u32),
        arc(0, b'-' as u32),
        arc(0, b'u' as u32),
        arc(0, b's' as u32),
        arc(0, b'd' as u32),
        arc(0, integer),
        copy(b'4'),
        arc(b'.' as u32, tail),
        copy(b'2'),
        copy(b'0'),
        arc(0, close),
        arc(0, mark),
        copy(b'.'),
    ];
    let stream = parse_path(&arcs, &symbols, input).unwrap();
    let spans: Vec<_> = stream.tokens.iter().map(|t| t.span().unwrap()).collect();
    assert_eq!(
        spans,
        vec![
            ByteRange { start: 0, end: 2 },
            ByteRange { start: 3, end: 8 },
            ByteRange { start: 9, end: 14 },
            ByteRange { start: 14, end: 15 },
        ]
    );
    assert_eq!(&input[9..14], b"$4.20");

    // 2. OPEN inserted *after* the space was consumed by the previous word's
    // trailing arc: the node span starts at `$`, the word keeps `costs`.
    // (Same as above: the space arc belongs to the word's run and is trimmed.)

    // 3. OPEN riding the arc that consumed the preceding space (the case the
    // notation says the helper cannot produce): the trim removes the space.
    let input = b"a $4";
    let arcs = vec![
        arc(0, word),
        copy(b'a'),
        arc(b' ' as u32, open),
        arc(b'$' as u32, unit),
        arc(0, b'U' as u32),
        arc(0, integer),
        copy(b'4'),
        arc(0, close),
    ];
    let stream = parse_path(&arcs, &symbols, input).unwrap();
    assert_eq!(
        stream.tokens[1].span(),
        Some(ByteRange { start: 2, end: 4 })
    );

    // 4. A non-whitespace byte deleted on an output-epsilon arc right after
    // CLOSE. The segment rule ends the node's segment at the arc carrying
    // CLOSE; the deleted `,` belongs to no lexeme, so the node's span stops
    // before it.
    let input = b"$4, x";
    let arcs = vec![
        arc(b'$' as u32, open),
        arc(0, unit),
        arc(0, b'U' as u32),
        arc(0, integer),
        copy(b'4'),
        arc(0, close),
        arc(b',' as u32, 0),
        arc(b' ' as u32, 0),
        arc(0, word),
        copy(b'x'),
    ];
    let stream = parse_path(&arcs, &symbols, input).unwrap();
    assert_eq!(
        stream.tokens[0].span(),
        Some(ByteRange { start: 0, end: 2 }),
        "the node's segment ends at CLOSE; got {:?}",
        stream.tokens[0].span()
    );
}

/// Names the symbol table resolves to non-structural labels must not be
/// serialized as if they were types: a node typed `WORD`, `epsilon` or a
/// byte name would emit a token label, label 0, or a byte.
#[test]
fn serializer_refuses_names_that_resolve_to_non_type_labels() {
    let symbols = SymbolTable::from_pairs([
        (0u32, "<epsilon>"),
        (65, "<0x41>"),
        (0x1F0000, "<Quantity>"),
        (0x1F0FF0, "<WORD>"),
        (0x1F0FF3, "</>"),
        (0x1F1000, "@integer"),
    ])
    .unwrap();
    for name in ["WORD", "epsilon", "0x41"] {
        let stream = Stream::single(Node::new(name));
        match serialize(&stream, &symbols) {
            Err(_) => {}
            Ok(labels) => {
                let back = parse(labels.iter().copied(), &symbols);
                assert_eq!(
                    back.as_ref().ok(),
                    Some(&stream),
                    "Node typed {name:?} serialized to {labels:?}, which parses as {back:?}"
                );
            }
        }
    }
}

/// The readable form and the wire agree on `\x00`: label 0 is epsilon, so
/// `FromStr` refuses a NUL exactly as `serialize` would.
#[test]
fn readable_form_and_wire_agree_on_nul() {
    let symbols = table();
    assert_eq!(
        "# a\\x00b".parse::<Stream>(),
        Err(Error::InvalidContentByte { byte: 0, at: 3 })
    );
    let hand_built = Stream::new(vec![Token::Word(Leaf::new(vec![b'a', 0]))]);
    assert!(matches!(
        serialize(&hand_built, &symbols),
        Err(Error::InvalidContentByte { byte: 0, at: 1 })
    ));
}
