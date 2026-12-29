use super::*;

#[test]
fn the_embedded_export_loads() {
    let schema = Schema::get();
    assert!(!schema.digit_fields.is_empty());
    assert!(schema.is_digit_field("TemporalName", "hour"));
    assert!(!schema.is_digit_field("TemporalName", "month"));
    assert!(
        schema
            .accepts
            .contains(&("Street", "name", "SequencePosition"))
    );
    let md = schema
        .written_orders
        .iter()
        .find(|written| written.order == "md")
        .unwrap();
    assert_eq!(md.fields, ["day", "month"]);
    assert_eq!(md.statement, "written_order md assigns exactly day, month");
    // A role takes three parts or any number, never both.
    assert!(
        schema
            .three_part_roles
            .iter()
            .any(|role| role == "dimensions")
    );
    assert!(schema.open_part_roles.iter().any(|role| role == "series"));
    assert!(
        !schema
            .three_part_roles
            .iter()
            .any(|role| schema.open_part_roles.contains(role))
    );
    assert_eq!(
        schema.word_fields,
        [
            ("Identifier", "host"),
            ("Identifier", "segment"),
            ("Identifier", "username"),
        ]
    );
    assert_eq!(
        schema.labels_are_words,
        ["email", "url", "domain", "handle", "hashtag"]
    );
    assert_eq!(schema.vitals_ranges["millimeter-ofhg"], (30.0, 300.0));
    assert_eq!(schema.vitals_ranges["centimeter-ofhg"], (3.0, 30.0));
}

#[test]
fn refuses_a_field_the_typed_schema_does_not_know() {
    let json = r#"{"quark": {"types": {"Text": {"fields": {"wording": {"value": "text"}}}}, "chain_families": [], "identifier_separators": {"leading": [], "after_head": []}, "written_order_fields": {}, "three_part_roles": [], "open_part_roles": [], "labels_are_words": [], "vitals_ranges": {}}}"#;
    let error = Schema::from_export(json).unwrap_err();
    assert!(error.contains("wording"), "{error}");
}

#[test]
fn refuses_a_node_field_accepting_a_type_the_export_does_not_declare() {
    let json = r#"{"quark": {"types": {"Street": {"fields": {"name": {"value": "node:Text"}}}}, "chain_families": [], "ratio_units": [], "identifier_separators": {"leading": [], "after_head": []}, "written_order_fields": {}, "three_part_roles": [], "open_part_roles": [], "labels_are_words": [], "vitals_ranges": {}}}"#;
    let error = Schema::from_export(json).unwrap_err();
    assert!(error.contains("\"Text\""), "{error}");
}
