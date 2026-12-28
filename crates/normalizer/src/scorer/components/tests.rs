use super::*;

fn quantity(members: Node) -> EncodedLabel {
    encode(&members).expect("encodes")
}

#[test]
fn value_presence_and_excluded_fields() {
    // On Quantity, sign is by value, integer by presence and
    // unit_written never in the signature.
    let encoded = quantity(
        Node::new("Quantity")
            .field("sign", "negative")
            .field("integer", "45")
            .field("unit_written", "$"),
    );
    assert_eq!(
        encoded.components,
        vec![
            (0, "class:Quantity".to_string()),
            (0, "field:Quantity.sign:negative".to_string()),
            (0, "field:Quantity.integer".to_string()),
            // unit_written contributes nothing.
        ],
    );
    assert_eq!(
        encoded.canonical,
        "<Quantity> @sign negative @integer _ </>"
    );
    assert!(encoded.unknown_fields.is_empty());
}

#[test]
fn wording_twin_is_not_a_distinct_label() {
    let dollar = quantity(
        Node::new("Quantity")
            .field("integer", "4")
            .field("unit", "USD")
            .field("unit_written", "$"),
    );
    let code = quantity(
        Node::new("Quantity")
            .field("integer", "4")
            .field("unit", "USD")
            .field("unit_written", "USD"),
    );
    assert_eq!(dollar.canonical, code.canonical);
    assert_eq!(dollar.components, code.components);
}

#[test]
fn open_values_do_not_split_labels() {
    let one = quantity(Node::new("Quantity").field("integer", "4"));
    let other = quantity(Node::new("Quantity").field("integer", "5"));
    assert_eq!(one.canonical, other.canonical);
}

#[test]
fn attributes_enter_by_value() {
    let plain = quantity(Node::new("Quantity").field("integer", "4"));
    let grouped = quantity(
        Node::new("Quantity")
            .field("integer", "4")
            .attribute("grouping", "pairs"),
    );
    assert_ne!(plain.canonical, grouped.canonical);
    assert!(
        grouped
            .components
            .contains(&(0, "attr:grouping:pairs".to_string()))
    );
    assert!(grouped.unknown_attributes.is_empty());
}

#[test]
fn nested_nodes_take_preorder_positions() {
    let encoded = quantity(
        Node::new("Quantity")
            .child("part", Node::new("Quantity").field("integer", "1"))
            .child("part", Node::new("Quantity").field("unit", "USD")),
    );
    assert_eq!(
        encoded.components,
        vec![
            (0, "class:Quantity".to_string()),
            (0, "field:Quantity.part".to_string()),
            (1, "class:Quantity".to_string()),
            (1, "field:Quantity.integer".to_string()),
            (0, "field:Quantity.part".to_string()),
            (2, "class:Quantity".to_string()),
            (2, "field:Quantity.unit:USD".to_string()),
        ],
    );
}

#[test]
fn sibling_order_is_positional() {
    let forward = quantity(
        Node::new("Quantity")
            .child("part", Node::new("Quantity").field("integer", "1"))
            .child("part", Node::new("Quantity").field("unit", "USD")),
    );
    let backward = quantity(
        Node::new("Quantity")
            .child("part", Node::new("Quantity").field("unit", "USD"))
            .child("part", Node::new("Quantity").field("integer", "1")),
    );
    assert_ne!(forward.canonical, backward.canonical);
    assert_ne!(forward.components, backward.components);
}

#[test]
fn position_clips() {
    let mut deep = Node::new("Quantity").field("integer", "1");
    for _ in 0..(MAXIMUM_NODE_INDEX + 4) {
        deep = Node::new("Quantity").child("part", deep);
    }
    let encoded = quantity(deep);
    let maximum = encoded
        .components
        .iter()
        .map(|(index, _)| *index)
        .max()
        .unwrap();
    assert_eq!(maximum, MAXIMUM_NODE_INDEX);
}

#[test]
fn unknown_names_are_counted_never_dropped() {
    let encoded = quantity(
        Node::new("Mystery")
            .field("gadget", "x")
            .attribute("mood", "calm"),
    );
    assert_eq!(encoded.unknown_types, vec!["Mystery"]);
    assert_eq!(encoded.unknown_fields, vec!["Mystery.gadget"]);
    assert_eq!(encoded.unknown_attributes, vec!["mood"]);
    assert!(
        encoded
            .components
            .contains(&(0, "field:Mystery.gadget".to_string()))
    );
}

#[test]
fn attachment_fields_are_undeclared_presence_fields() {
    // The global attachment fields are not in the per-type field maps, so
    // they encode by presence as undeclared fields, `suffix_function`
    // included despite its by-value entry in `schema::ATTACHMENT_FIELDS`.
    let encoded = quantity(
        Node::new("Quantity")
            .field("integer", "4")
            .field("suffix", "s")
            .field("suffix_function", "plural"),
    );
    assert!(
        encoded
            .components
            .contains(&(0, "field:Quantity.suffix".to_string()))
    );
    assert!(
        encoded
            .components
            .contains(&(0, "field:Quantity.suffix_function".to_string()))
    );
    assert_eq!(
        encoded.unknown_fields,
        vec!["Quantity.suffix", "Quantity.suffix_function"]
    );
    assert!(encoded.canonical.contains("@suffix_function _"));
}

#[test]
fn non_utf8_value_is_an_encoding_failure() {
    // Only values that are read can fail: a by-presence field's value
    // never enters the label, so only by-value fields and attributes
    // check.
    let value_field = Node::new("Quantity").field("sign", vec![0xff, 0xfe]);
    assert!(encode(&value_field).is_err());
    let attribute = Node::new("Quantity").attribute("grouping", vec![0xff, 0xfe]);
    assert!(encode(&attribute).is_err());
    let presence_field = Node::new("Quantity").field("integer", vec![0xff, 0xfe]);
    assert!(encode(&presence_field).is_ok());
}
