use super::Number;

fn number(text: &str) -> Number {
    Number::from_decimal(text).unwrap()
}

#[test]
fn a_magnitude_scales_the_whole_mixed_number() {
    let quantity = |text: &str| match crate::marshal::from_quark(
        &text.parse().unwrap(),
        crate::marshal::Strictness::Strict,
    )
    .unwrap()
    .core
    {
        crate::node::Core::Quantity(quantity) => quantity,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        Number::of_quantity(&quantity(
            "<Quantity> @integer 1 @numerator 1 @denominator 2 @magnitude 6 @magnitude_written M </>"
        )),
        Some(Number::from(1_500_000))
    );
    assert_eq!(
        Number::of_quantity(&quantity(
            "<Quantity> @numerator 3 @denominator 4 @magnitude 3 @magnitude_written K </>"
        )),
        Some(Number::from(750))
    );
}

#[test]
fn a_negative_power_raises_the_reciprocal() {
    let value = |text: &str| {
        let core =
            crate::marshal::from_quark(&text.parse().unwrap(), crate::marshal::Strictness::Strict)
                .unwrap()
                .core;
        match core {
            crate::node::Core::Quantity(quantity) => Number::of_quantity(&quantity),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        value("<Quantity> @integer 10 @power -2 </>"),
        Some(number("0.01"))
    );
    assert_eq!(
        value("<Quantity> @integer 2 @decimal_tail 5 @power -1 </>"),
        Some(number("0.4"))
    );
    assert_eq!(value("<Quantity> @integer 0 @power -1 </>"), None);
}

#[test]
fn adjacent_values_past_a_floats_precision_are_ordered() {
    assert!(number("9007199254740992") < number("9007199254740993"));
    assert!(number("0.30000000000000001") > number("0.3"));
}

#[test]
fn equal_values_written_differently_are_equal() {
    assert_eq!(number("2.50"), number("2.5"));
    assert_eq!(number("-0"), number("0"));
    assert_eq!(number("100"), Number::from(100));
}

#[test]
fn negative_values_order_below_positive_ones() {
    assert!(number("-3") < number("-2.5"));
    assert!(number("-0.1") < number("0"));
    assert!(!number("0").is_positive());
    assert!(number("0.001").is_positive());
}

#[test]
fn a_natural_value_is_a_natural_number() {
    assert_eq!(number("2.0").natural(), Some(2));
    assert_eq!(number("0").natural(), Some(0));
    assert_eq!(number("2.5").natural(), None);
    assert_eq!(number("-2").natural(), None);
    assert!(number("-0.5").is_negative());
    assert!(!number("-0").is_negative());
}
