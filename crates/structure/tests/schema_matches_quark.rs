//! The hand-transcribed `schema` module agrees with the embedded quark schema
//! export (`data/structures.json`) field by field: type order, count
//! and category, order discriminators, attributes per type, field order,
//! cardinality, signature class, derivation, value kind and vocabulary,
//! the attachments, the attribute vocabularies, the tables and the
//! single-label tokens, declaration order included: the export writes
//! keys in declaration order, which `KeyOrder` reads, since a
//! `serde_json::Value` sorts them.

use std::collections::HashMap;
use std::path::PathBuf;

use night_heron_quark::{SymbolKind, classify_symbol};
use night_heron_structure::schema::{
    self, Cardinality, ChildKind, SignatureClass, ValueKind, Vocabulary,
};

fn read(path: &PathBuf) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn strings(value: &serde_json::Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("array, got {value}"))
        .iter()
        .map(|entry| entry.as_str().expect("string"))
        .collect()
}

#[test]
fn rust_schema_matches_quark_schema() {
    let json = read(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/structures.json"));
    let exported: serde_json::Value = serde_json::from_str(&json).expect("json");
    let quark = &exported["quark"];
    let declared = DeclaredOrder::read(&json);

    assert_eq!(quark["major"].as_u64().unwrap() as u32, schema::MAJOR);

    let tokens = quark["tokens"].as_object().unwrap();
    assert_eq!(declared.tokens, ["WORD", "MARK", "DIRECTIVE", "CLOSE"]);
    assert_eq!(tokens.len(), declared.tokens.len(), "token count");
    for (name, kind) in [
        ("WORD", SymbolKind::Word),
        ("MARK", SymbolKind::Mark),
        ("DIRECTIVE", SymbolKind::Directive),
        ("CLOSE", SymbolKind::Close),
    ] {
        let symbol = tokens[name].as_str().unwrap();
        assert_eq!(classify_symbol(symbol), Some(kind), "token {name}");
    }

    let tables: Vec<&str> = quark["tables"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();

    let types = quark["types"].as_object().unwrap();
    let rust_type_names: Vec<&str> = schema::TYPES
        .iter()
        .map(|spec| spec.kind.type_name())
        .collect();
    assert_eq!(rust_type_names, declared.types, "type order");
    assert_eq!(types.len(), schema::TYPES.len(), "type count");

    for spec in schema::TYPES {
        let type_name = spec.kind.type_name();
        let exported_type = &types[type_name];
        let category = match exported_type["kind"].as_str().unwrap() {
            "core" => schema::TypeCategory::Core,
            "construction" => schema::TypeCategory::Construction,
            "sequence" => schema::TypeCategory::Sequence,
            other => panic!("{type_name}: kind {other}"),
        };
        assert_eq!(spec.category, category, "{type_name} kind");
        assert_eq!(
            spec.order_discriminator,
            exported_type["order_discriminator"].as_str(),
            "{type_name} order_discriminator"
        );
        assert_eq!(
            spec.attributes,
            strings(&exported_type["attributes"]).as_slice(),
            "{type_name} attributes"
        );
        let fields = exported_type["fields"].as_object().unwrap();
        let rust_field_names: Vec<&str> = spec.fields.iter().map(|field| field.name).collect();
        assert_eq!(
            rust_field_names, declared.fields[type_name],
            "{type_name} field order"
        );
        assert_eq!(fields.len(), spec.fields.len(), "{type_name} field count");
        for field in spec.fields {
            check_field(type_name, field, &fields[field.name], &tables);
        }
    }

    let attachments = quark["attachments"].as_object().unwrap();
    let rust_attachment_names: Vec<&str> = schema::ATTACHMENT_FIELDS
        .iter()
        .map(|field| field.name)
        .collect();
    assert_eq!(
        rust_attachment_names, declared.attachments,
        "attachment order"
    );
    assert_eq!(
        attachments.len(),
        schema::ATTACHMENT_FIELDS.len(),
        "attachment count"
    );
    for field in schema::ATTACHMENT_FIELDS {
        check_field("attachments", field, &attachments[field.name], &tables);
    }

    let attributes = quark["attributes"].as_object().unwrap();
    let rust_attribute_names: Vec<&str> = schema::ATTRIBUTES
        .iter()
        .map(|attribute| attribute.name)
        .collect();
    assert_eq!(rust_attribute_names, declared.attributes, "attribute order");
    assert_eq!(
        attributes.len(),
        schema::ATTRIBUTES.len(),
        "attribute count"
    );
    for attribute in schema::ATTRIBUTES {
        let exported_attribute = &attributes[attribute.name];
        match attribute.vocabulary {
            Vocabulary::Closed(rust_values) => assert_eq!(
                rust_values,
                strings(&exported_attribute["values"]).as_slice(),
                "~{}",
                attribute.name
            ),
            Vocabulary::Table(table) => {
                assert_eq!(
                    exported_attribute["table"].as_str(),
                    Some(table),
                    "~{} table",
                    attribute.name
                );
                assert!(
                    tables.contains(&table),
                    "~{}: table {table}",
                    attribute.name
                );
                assert!(exported_attribute.get("values").is_none());
            }
            Vocabulary::Open => {
                panic!(
                    "~{}: an attribute is closed or table-valued",
                    attribute.name
                )
            }
        }
    }
}

/// Declaration order: the export's key order.
struct DeclaredOrder {
    tokens: Vec<String>,
    types: Vec<String>,
    fields: HashMap<String, Vec<String>>,
    attachments: Vec<String>,
    attributes: Vec<String>,
}

impl DeclaredOrder {
    fn read(json: &str) -> DeclaredOrder {
        let root: KeyOrder = serde_json::from_str(json).expect("json");
        let quark = root.get("quark");
        let types = quark.get("types");
        DeclaredOrder {
            tokens: quark.get("tokens").keys(),
            types: types.keys(),
            fields: types
                .keys()
                .into_iter()
                .map(|name| {
                    let fields = types.get(&name).get("fields").keys();
                    (name, fields)
                })
                .collect(),
            attachments: quark.get("attachments").keys(),
            attributes: quark.get("attributes").keys(),
        }
    }
}

/// A JSON value's object keys in written order, nested objects included;
/// any other value is a leaf.
enum KeyOrder {
    Object(Vec<(String, KeyOrder)>),
    Leaf,
}

impl KeyOrder {
    fn get(&self, key: &str) -> &KeyOrder {
        match self {
            KeyOrder::Object(entries) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value)
                .unwrap_or_else(|| panic!("no key {key}")),
            KeyOrder::Leaf => panic!("{key}: not an object"),
        }
    }

    fn keys(&self) -> Vec<String> {
        match self {
            KeyOrder::Object(entries) => entries.iter().map(|(name, _)| name.clone()).collect(),
            KeyOrder::Leaf => panic!("not an object"),
        }
    }
}

impl<'de> serde::Deserialize<'de> for KeyOrder {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = KeyOrder;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a JSON value")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<KeyOrder, A::Error> {
                let mut entries = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, KeyOrder>()? {
                    entries.push((key, value));
                }
                Ok(KeyOrder::Object(entries))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut sequence: A,
            ) -> Result<KeyOrder, A::Error> {
                while sequence.next_element::<serde::de::IgnoredAny>()?.is_some() {}
                Ok(KeyOrder::Leaf)
            }

            fn visit_bool<E>(self, _: bool) -> Result<KeyOrder, E> {
                Ok(KeyOrder::Leaf)
            }

            fn visit_i64<E>(self, _: i64) -> Result<KeyOrder, E> {
                Ok(KeyOrder::Leaf)
            }

            fn visit_u64<E>(self, _: u64) -> Result<KeyOrder, E> {
                Ok(KeyOrder::Leaf)
            }

            fn visit_f64<E>(self, _: f64) -> Result<KeyOrder, E> {
                Ok(KeyOrder::Leaf)
            }

            fn visit_str<E>(self, _: &str) -> Result<KeyOrder, E> {
                Ok(KeyOrder::Leaf)
            }

            fn visit_unit<E>(self) -> Result<KeyOrder, E> {
                Ok(KeyOrder::Leaf)
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

fn check_field(
    type_name: &str,
    field: &schema::FieldSpec,
    exported: &serde_json::Value,
    tables: &[&str],
) {
    let context = format!("{type_name}.{}", field.name);
    let cardinality = match exported["cardinality"].as_str().unwrap() {
        "single" => Cardinality::Single,
        "repeated" => Cardinality::Repeated,
        other => panic!("{context}: cardinality {other}"),
    };
    assert_eq!(field.cardinality, cardinality, "{context} cardinality");
    let signature = match exported["signature"].as_str().unwrap() {
        "value" => SignatureClass::ByValue,
        "presence" => SignatureClass::ByPresence,
        "none" => SignatureClass::Never,
        "recursive" => SignatureClass::Recursive,
        other => panic!("{context}: signature {other}"),
    };
    assert_eq!(field.signature, signature, "{context} signature");
    let derived = exported
        .get("derived")
        .and_then(|derived| derived.as_bool())
        .unwrap_or(false);
    assert_eq!(field.derived, derived, "{context} derived");
    let value = exported["value"].as_str().unwrap();
    match field.value {
        ValueKind::Text(vocabulary) => {
            assert_eq!(value, "text", "{context} value");
            let exported_vocabulary = &exported["vocabulary"];
            match vocabulary {
                Vocabulary::Open => {
                    assert_eq!(exported_vocabulary["kind"], "open", "{context} vocabulary")
                }
                Vocabulary::Closed(values) => {
                    assert_eq!(
                        exported_vocabulary["kind"], "closed",
                        "{context} vocabulary"
                    );
                    assert_eq!(
                        values,
                        strings(&exported_vocabulary["values"]).as_slice(),
                        "{context} values"
                    );
                }
                Vocabulary::Table(table) => {
                    assert_eq!(exported_vocabulary["kind"], "table", "{context} vocabulary");
                    assert_eq!(exported_vocabulary["table"], table, "{context} table");
                    assert!(tables.contains(&table), "{context}: table {table}");
                }
            }
        }
        ValueKind::Node(kind) => {
            let expected = match kind {
                ChildKind::Any => "node:any".to_string(),
                ChildKind::Of(core) => format!("node:{}", core.type_name()),
                ChildKind::OneOf(cores) => format!(
                    "node:{}",
                    cores
                        .iter()
                        .map(|core| core.type_name())
                        .collect::<Vec<_>>()
                        .join("|")
                ),
            };
            assert_eq!(value, expected, "{context} value");
            assert!(exported.get("vocabulary").is_none(), "{context} vocabulary");
        }
    }
}
