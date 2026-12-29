use super::*;

const TOY: &str = "# quark ORDER v1\nQuantity\tunit_class=currency\tinteger unit decimal_tail\nQuantity\t-\tinteger numerator denominator magnitude magnitude_written unit decimal_tail\nTemporalName\twritten_order=md\tmonth day\nTemporalName\twritten_order=dm\tday month\nIdentifier\tscheme=telephone\tcountry_code separator+segment\nHeadedNumber\thead_position=before\thead number coordinator\nText\t-\twords\n";

fn no_derivation(_: &quark::Node) -> Vec<(&'static str, String)> {
    Vec::new()
}

fn currency(node: &quark::Node) -> Vec<(&'static str, String)> {
    if node.type_name == "Quantity" && node.fields("unit").next().is_some() {
        vec![("unit_class", "currency".to_string())]
    } else {
        Vec::new()
    }
}

#[test]
fn parses_and_prints() {
    let table = OrderTable::parse(TOY).unwrap();
    assert_eq!(table.entries.len(), 7);
    assert_eq!(
        table.entries[2].key,
        OrderKey::Value {
            field: "written_order".into(),
            value: "md".into()
        }
    );
    assert_eq!(
        table.entries[4].slots,
        vec![
            vec!["country_code".to_string()],
            vec!["separator".to_string(), "segment".to_string()]
        ]
    );
    assert_eq!(OrderTable::parse(&table.to_text()).unwrap(), table);
    assert!(OrderTable::parse(&format!("{HEADER}\nQuantity\t-")).is_err());
    // A fourth column would be ignored.
    assert!(OrderTable::parse(&format!("{HEADER}\nQuantity\t-\tinteger\tunit\n")).is_err());
}

#[test]
fn refuses_a_missing_or_other_header() {
    let entry = "Quantity\t-\tinteger";
    assert!(OrderTable::parse(&format!("{HEADER}\n{entry}\n")).is_ok());
    assert!(OrderTable::parse(&format!("{entry}\n")).is_err());
    assert!(OrderTable::parse(&format!("# quark ORDER v2\n{entry}\n")).is_err());
}

#[test]
fn applies_the_spoken_order() {
    let table = OrderTable::parse(TOY).unwrap();
    let mut node: quark::Node =
      "<Quantity> @decimal_tail 20 @unit curr-usd @unit_written USD @integer 4 ~grouping hundreds </>"
        .parse()
        .unwrap();
    table.apply(&mut node, &no_derivation).unwrap();
    assert_eq!(
        node.to_string(),
        "<Quantity> @integer 4 @unit curr-usd @decimal_tail 20 @unit_written USD ~grouping hundreds </>"
    );
    // A derived key selects the currency entry without being emitted.
    let mut money: quark::Node =
        "<Quantity> @decimal_tail 20 @unit curr-usd @unit_written USD @integer 4 </>"
            .parse()
            .unwrap();
    table.apply(&mut money, &currency).unwrap();
    assert_eq!(
        money.to_string(),
        "<Quantity> @integer 4 @unit curr-usd @decimal_tail 20 @unit_written USD </>"
    );

    let mut date: quark::Node = "<TemporalName> @day 20 @month 4 @written_order md </>"
        .parse()
        .unwrap();
    table.apply(&mut date, &no_derivation).unwrap();
    assert_eq!(
        date.to_string(),
        "<TemporalName> @written_order md @month 4 @day 20 </>"
    );

    let mut telephone: quark::Node =
            "<Identifier> @scheme telephone @separator paren @segment 412 @separator space @segment 553 </>".parse().unwrap();
    table.apply(&mut telephone, &no_derivation).unwrap();
    assert_eq!(
        telephone.to_string(),
        "<Identifier> @scheme telephone @separator paren @segment 412 @separator space @segment 553 </>"
    );

    let mut headed: quark::Node = "<HeadedNumber> @number <Quantity> @unit curr-usd @unit_written USD @integer 1 </> @head <Text> @words Flight </> @head_position before </>".parse().unwrap();
    table.apply(&mut headed, &no_derivation).unwrap();
    assert_eq!(
        headed.to_string(),
        "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Quantity> @integer 1 @unit curr-usd @unit_written USD </> </>"
    );

    let mut unknown: quark::Node =
        "<TemporalName> @written_order ymd @year 2026 @month 4 @day 20 </>"
            .parse()
            .unwrap();
    let error = table.apply(&mut unknown, &no_derivation).unwrap_err();
    assert_eq!(error.type_name, "TemporalName");
    assert_eq!(error.shape, "written_order year month day");
}
