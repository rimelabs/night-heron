use super::*;
use crate::parse;
use crate::tree::Leaf;

fn table() -> SymbolTable {
    SymbolTable::canonical(
        1,
        &["Quantity", "Interval"],
        &["integer", "from", "to", "unit"],
        &["grouping"],
    )
    .unwrap()
}

#[test]
fn round_trips_through_parse() {
    let t = table();
    let stream = Stream::new(vec![
        Token::Word(Leaf::new("pay")),
        Token::Node(
            Node::new("Interval")
                .child(
                    "from",
                    Node::new("Quantity")
                        .field("integer", "1")
                        .attribute("grouping", "pairs"),
                )
                .child("to", Node::new("Quantity").field("integer", ""))
                .field("unit", "hour")
                .attribute("grouping", ""),
        ),
        Token::Mark(Leaf::new(".")),
        Token::Directive(Leaf::new("<500>")),
    ]);
    let labels = serialize(&stream, &t).unwrap();
    assert_eq!(parse(labels, &t).unwrap(), stream);
}

#[test]
fn unknown_names_and_nul_bytes_are_errors() {
    let t = table();
    let unknown_type = Stream::single(Node::new("Nope"));
    assert_eq!(
        serialize(&unknown_type, &t),
        Err(Error::UnknownName {
            name: "<Nope>".into()
        })
    );
    let unknown_field = Stream::single(Node::new("Quantity").field("nope", "1"));
    assert_eq!(
        serialize(&unknown_field, &t),
        Err(Error::UnknownName {
            name: "@nope".into()
        })
    );
    let nul = Stream::new(vec![Token::Word(Leaf::new(vec![b'a', 0]))]);
    assert_eq!(
        serialize(&nul, &t),
        Err(Error::InvalidContentByte { byte: 0, at: 1 })
    );
}

#[test]
fn reserved_names_are_refused() {
    let symbols = SymbolTable::from_pairs([
        (0u32, "<epsilon>"),
        (65, "<0x41>"),
        (0x1F0000, "<Quantity>"),
        (0x1F0FF0, "<WORD>"),
        (0x1F0FF3, "</>"),
    ])
    .unwrap();
    for name in ["WORD", "epsilon", "0x41"] {
        let stream = Stream::single(Node::new(name));
        assert!(
            matches!(
                serialize(&stream, &symbols),
                Err(Error::ReservedName { .. })
            ),
            "{name}"
        );
    }
}

#[test]
fn deepest_accepted_tree_round_trips() {
    let t = table();
    let mut node = Node::new("Quantity");
    for _ in 1..crate::MAX_DEPTH {
        node = Node::new("Quantity").child("from", node);
    }
    let labels = serialize_node(&node, &t).unwrap();
    assert_eq!(labels.len(), crate::MAX_DEPTH * 2 + (crate::MAX_DEPTH - 1));
    assert_eq!(parse(labels, &t).unwrap(), Stream::single(node));
}
