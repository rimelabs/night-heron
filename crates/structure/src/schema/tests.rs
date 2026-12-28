use super::*;

#[test]
fn symbol_table_carries_the_schema() {
    let table = symbol_table();
    assert_eq!(table.major_version(), Some(MAJOR));
    assert_eq!(table.type_names().len(), TYPES.len());
    assert_eq!(table.field_names().len(), field_names().len());
    assert_eq!(table.attribute_names().len(), ATTRIBUTES.len());
}

#[test]
fn by_value_fields_are_closed_and_attributes_are_declared() {
    for spec in TYPES {
        for field in spec.fields {
            if field.signature == ByValue {
                assert!(
                    matches!(field.value, ValueKind::Text(Closed(_) | Table(_))),
                    "{}.{} is by value but open",
                    spec.kind.type_name(),
                    field.name
                );
            }
            if let ValueKind::Node(_) = field.value {
                assert_eq!(field.signature, Recursive);
            }
        }
        for attribute in spec.attributes {
            assert!(
                attribute_spec(attribute).is_some(),
                "{attribute} undeclared"
            );
        }
    }
    assert!(is_signature_bearing_name("scheme"));
    assert!(
        field_spec(CoreKind::Quantity, "unit_class")
            .unwrap()
            .derived
    );
    assert!(!field_names().contains(&"unit_class"));
    assert!(!is_signature_bearing_name("integer"));
    assert!(!is_known_field_name("nope"));
}
