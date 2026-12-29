use super::*;

#[test]
fn renders_the_notation_examples() {
    let node = Node::new("Quantity")
        .field("integer", "4")
        .field("decimal_tail", "2")
        .field("magnitude", "6")
        .field("magnitude_written", "M")
        .field("unit", "curr-usd");
    assert_eq!(
        node.to_string(),
        "<Quantity> @integer 4 @decimal_tail 2 @magnitude 6 @magnitude_written M @unit curr-usd </>"
    );
    let chain = Node::new("Quantity")
        .child(
            "part",
            Node::new("Quantity")
                .field("integer", "2")
                .field("unit", "hour"),
        )
        .child(
            "part",
            Node::new("Quantity")
                .field("integer", "45")
                .field("unit", "minute"),
        );
    assert_eq!(
        chain.to_string(),
        "<Quantity> @part <Quantity> @integer 2 @unit hour </> @part <Quantity> @integer 45 @unit minute </> </>"
    );
    let stream = Stream::new(vec![
        Token::Word(Leaf::new("hello")),
        Token::Mark(Leaf::new(",")),
        Token::Directive(Leaf::new("<500>")),
    ]);
    assert_eq!(stream.to_string(), "# hello % , ! \\<500>");
}

#[test]
fn round_trips_escapes_and_empty_values() {
    let stream = Stream::new(vec![
        Token::Node(
            Node::new("Text")
                .field("words", "a\u{1}b")
                .field("written", "<@~#%!\\")
                .field("empty", "")
                .attribute("grouping", "")
                .attribute("case_style", "x>y\"z"),
        ),
        Token::Word(Leaf::new("")),
        Token::Word(Leaf::new("Café")),
        Token::Mark(Leaf::new("#")),
    ]);
    let rendered = stream.to_string();
    assert_eq!(
        rendered,
        "<Text> @words a\\x01b @written \\<\\@\\~\\#\\%\\!\\\\ @empty ~grouping ~case_style x>y\"z </> # # Café % \\#"
    );
    let parsed: Stream = rendered.parse().unwrap();
    assert_eq!(parsed, stream);
    // Whitespace and invalid UTF-8 render injectively but do not parse
    // back: the parser enforces the value rules.
    assert_eq!(escape_text(b"a b\xFF"), "\\x61\\x20\\x62\\xff");
    assert_eq!(escape_text(b"a b"), "a\\x20b");
    assert_eq!(
        "# a\\x20b".parse::<Stream>(),
        Err(Error::WhitespaceInValue { at: 2 })
    );
    assert_eq!(
        "# \\xff".parse::<Stream>(),
        Err(Error::InvalidUtf8 { at: 2 })
    );
}

#[test]
fn parses_loosely_spaced_input_and_glued_markers() {
    let parsed: Stream = "  <Quantity>\n@integer\t4 </>   #hello %. !<500>"
        .parse()
        .unwrap();
    assert_eq!(
        parsed,
        Stream::new(vec![
            Token::Node(Node::new("Quantity").field("integer", "4")),
            Token::Word(Leaf::new("hello")),
            Token::Mark(Leaf::new(".")),
            Token::Directive(Leaf::new("<500>")),
        ])
    );
}

#[test]
fn lexing_errors_are_values() {
    assert_eq!(
        "# a\\".parse::<Stream>(),
        Err(Error::Render(RenderError::IncompleteEscape { at: 3 }))
    );
    assert_eq!(
        "# \\xZZ".parse::<Stream>(),
        Err(Error::Render(RenderError::IncompleteEscape { at: 2 }))
    );
    assert!(matches!(
        "<Quantity".parse::<Stream>(),
        Err(Error::Render(RenderError::MalformedItem { .. }))
    ));
    assert!(matches!(
        "<a b>".parse::<Stream>(),
        Err(Error::Render(RenderError::MalformedItem { .. }))
    ));
    assert!(matches!(
        "@".parse::<Stream>(),
        Err(Error::Render(RenderError::MalformedItem { .. }))
    ));
    assert_eq!(
        "</>".parse::<Stream>(),
        Err(Error::UnbalancedClose { at: 0 })
    );
    assert_eq!(
        "<Quantity> @x <T> </>".parse::<Stream>(),
        Err(Error::UnterminatedNode { opened_at: 0 })
    );
}

#[test]
fn node_from_str_requires_exactly_one_node() {
    let node: Node = "<Quantity> @integer 4 </>".parse().unwrap();
    assert_eq!(node, Node::new("Quantity").field("integer", "4"));
    assert!("<Quantity> </> # x".parse::<Node>().is_err());
    assert!("# x".parse::<Node>().is_err());
}
