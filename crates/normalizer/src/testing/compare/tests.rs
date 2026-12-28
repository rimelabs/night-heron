use super::*;

#[test]
fn single_fields_reorder_repeated_fields_do_not() {
    let a: quark::Node =
      "<Quantity> @unit curr-usd @unit_written USD @integer 4 @decimal_tail 20 ~grouping hundreds </>"
        .parse()
        .unwrap();
    let b: quark::Node =
      "<Quantity> @integer 4 @decimal_tail 20 ~grouping hundreds @unit curr-usd @unit_written USD </>"
        .parse()
        .unwrap();
    assert!(structurally_equal(&a, &b));
    let c: quark::Node = "<Identifier> @scheme telephone @separator none @segment 555 @separator hyphen @segment 0147 </>".parse().unwrap();
    let d: quark::Node = "<Identifier> @scheme telephone @separator hyphen @segment 0147 @separator none @segment 555 </>".parse().unwrap();
    assert!(!structurally_equal(&c, &d));
    let e: quark::Node = "<Identifier> @separator none @scheme telephone @segment 555 @separator hyphen @segment 0147 </>".parse().unwrap();
    assert!(structurally_equal(&c, &e));
}

#[test]
fn spoken_normalization() {
    assert_eq!(
        normalize_spoken("Flight four eighty-two is delayed."),
        "flight four eighty two is delayed ."
    );
    assert_eq!(
        normalize_spoken("The fee (four dollars) is due."),
        "the fee ( four dollars ) is due ."
    );
}
