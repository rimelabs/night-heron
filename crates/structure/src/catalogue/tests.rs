use super::*;

#[test]
fn fourth_column_attributes_and_the_minor_unit_reading() {
    let catalogues = Catalogues::parse(
      "# quark TABLES v1\nunit_catalogue\tcurr-usd\tcurrency\tminor_digits=2\nunit_catalogue\tcurr-jpy\tcurrency\tminor_digits=0\nunit_catalogue\tcurr-bhd\tcurrency\tminor_digits=3;position=prefix\nunit_catalogue\tcurr-xxx\tcurrency\nunit_catalogue\tmeter\tmeasurement\tdimension=length\n",
    )
    .unwrap();
    assert_eq!(
        catalogues.attribute("unit_catalogue", "curr-usd", "minor_digits"),
        Some("2")
    );
    // `dimension` is a known name: no warning.
    assert_eq!(
        catalogues.attribute("unit_catalogue", "meter", "dimension"),
        Some("length")
    );
    assert_eq!(
        catalogues.attribute("unit_catalogue", "curr-bhd", "position"),
        Some("prefix")
    );
    assert_eq!(
        catalogues.attribute("unit_catalogue", "meter", "minor_digits"),
        None
    );
    assert_eq!(
        catalogues.warnings().len(),
        1,
        "{:?}",
        catalogues.warnings()
    );
    assert!(catalogues.warnings()[0].contains("position"));
    let reading =
        |text: &str| minor_unit_reading(&text.parse::<quark::Node>().unwrap(), &catalogues);
    assert_eq!(
        reading("<Quantity> @unit curr-usd @integer 4 @decimal_tail 20 </>"),
        Some(MinorUnitReading::MinorUnit)
    );
    assert_eq!(
        reading("<Quantity> @unit curr-usd @integer 3 @decimal_tail 456 </>"),
        Some(MinorUnitReading::DecimalAmount)
    );
    assert_eq!(
        reading("<Quantity> @unit curr-jpy @integer 3 @decimal_tail 5 </>"),
        Some(MinorUnitReading::DecimalAmount)
    );
    assert_eq!(
        reading("<Quantity> @unit curr-xxx @integer 3 @decimal_tail 5 </>"),
        Some(MinorUnitReading::NoMinorUnit)
    );
    assert_eq!(reading("<Quantity> @unit curr-usd @integer 4 </>"), None);
    assert_eq!(
        reading("<Quantity> @unit meter @integer 4 @decimal_tail 5 </>"),
        None
    );
    assert!(
        Catalogues::parse("# quark TABLES v1\nunit_catalogue\tcurr-usd\tcurrency\tminor_digits")
            .is_err()
    );
}

#[test]
fn derives_unit_class_from_the_catalogue() {
    let catalogues = Catalogues::parse("# quark TABLES v1\nunit_catalogue\tcurr-usd\tcurrency\nunit_catalogue\tmeter\tmeasurement\n").unwrap();
    let money: quark::Node = "<Quantity> @unit curr-usd @integer 4 </>".parse().unwrap();
    assert_eq!(
        derived_fields(&money, &catalogues),
        vec![("unit_class", "currency".to_string())]
    );
    let bare: quark::Node = "<Quantity> @integer 4 </>".parse().unwrap();
    assert_eq!(
        derived_fields(&bare, &catalogues),
        vec![("unit_class", "none".to_string())]
    );
    let unknown: quark::Node = "<Quantity> @unit furlong @integer 4 </>".parse().unwrap();
    assert_eq!(
        derived_fields(&unknown, &catalogues),
        vec![("unit_class", "none".to_string())]
    );
    // The unit that is no key is found at any depth; a key is not.
    assert_eq!(unknown_unit(&unknown, &catalogues), Some("furlong".into()));
    let range: quark::Node =
    "<Interval> @from <Quantity> @unit meter @integer 2 </> @to <Quantity> @unit furlong @integer 4 </> </>"
      .parse()
      .unwrap();
    assert_eq!(unknown_unit(&range, &catalogues), Some("furlong".into()));
    assert_eq!(unknown_unit(&money, &catalogues), None);
    assert_eq!(unknown_unit(&bare, &catalogues), None);
    let text: quark::Node = "<Text> @words a </>".parse().unwrap();
    assert!(derived_fields(&text, &catalogues).is_empty());
    // Quote characters are ordinary bytes, never CSV quoting: a key of
    // `"` (an inch mark written form) survives, and rows after it load.
    let quoted = Catalogues::parse(
      "# quark TABLES v1\nwritten_forms\t\"\tinch_mark\nwritten_forms\t'\tfoot_mark\nunit_catalogue\tcurr-eur\tcurrency\n",
    )
    .unwrap();
    assert_eq!(quoted.class_of("written_forms", "\""), Some("inch_mark"));
    assert_eq!(quoted.class_of("written_forms", "'"), Some("foot_mark"));
    assert_eq!(
        quoted.class_of("unit_catalogue", "curr-eur"),
        Some("currency")
    );
    assert!(Catalogues::parse("# quark TABLES v1\nunit_catalogue\tcurr-usd").is_err());
}

#[test]
fn refuses_what_it_cannot_read_whole() {
    let rows = "unit_catalogue\tcurr-usd\tcurrency\n";
    assert!(Catalogues::parse(&format!("{TABLES_HEADER}\n{rows}")).is_ok());
    // No header, or another version's.
    assert!(Catalogues::parse(rows).is_err());
    assert!(Catalogues::parse(&format!("# quark TABLES v2\n{rows}")).is_err());
    // A fifth column would be dropped.
    assert!(
        Catalogues::parse(&format!(
            "{TABLES_HEADER}\nunit_catalogue\tcurr-usd\tcurrency\tminor_digits=2\textra\n"
        ))
        .is_err()
    );
    // A unit class outside the vocabulary would be derived as unit_class;
    // an empty class is a key without one, derived as none.
    assert!(
        Catalogues::parse(&format!("{TABLES_HEADER}\nunit_catalogue\tmeter\tlength\n")).is_err()
    );
    let keys_only =
        Catalogues::parse(&format!("{TABLES_HEADER}\nunit_catalogue\tmeter\t\n")).unwrap();
    let meter: quark::Node = "<Quantity> @unit meter @integer 4 </>".parse().unwrap();
    assert_eq!(
        derived_fields(&meter, &keys_only),
        vec![("unit_class", "none".to_string())]
    );
    // Another table's classes are its own.
    assert!(Catalogues::parse(&format!("{TABLES_HEADER}\nwritten_forms\t\"\tinch_mark\n")).is_ok());
}
