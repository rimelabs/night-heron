use super::*;

#[test]
fn round_trips_the_catalogue_examples() {
    for key in [
        "milligram",
        "permyriad",
        "part-per-1e9",
        "xxx-person",
        "xxx-beat",
        "xxx-frame",
    ] {
        let unit = Unit::parse(key).unwrap_or_else(|| panic!("{key}"));
        assert_eq!(unit.key(), key);
    }
}

#[test]
fn splits_currencies_and_private_use_units_from_cldr_runs() {
    assert_eq!(
        Unit::parse("kilometer").unwrap().factors,
        [UnitFactor::Cldr("kilometer".into())]
    );
    assert_eq!(
        Unit::parse("part-per-1e6").unwrap(),
        Unit {
            factors: vec![UnitFactor::Cldr("part".into())],
            per_constant: Some("1e6".into()),
        }
    );
    // A dimensionality prefix attaches to the factor after it; inside a
    // run of CLDR units it stays in the run's text.
    assert_eq!(
        Unit::parse("kilogram-square-xxx-angstrom-curr-usd")
            .unwrap()
            .factors,
        [
            UnitFactor::Cldr("kilogram".into()),
            UnitFactor::PrivateUse {
                name: "angstrom".into(),
                power: 2
            },
            UnitFactor::Currency {
                code: "usd".into(),
                power: 1
            },
        ]
    );
    assert_eq!(
        Unit::parse("square-meter").unwrap().single_factor(),
        Some(&UnitFactor::Cldr("square-meter".into()))
    );
    assert_eq!(Unit::parse("part-per-1e6").unwrap().single_factor(), None);
    assert!(Unit::parse("curr-usd").unwrap().is_currency());
    assert!(!Unit::parse("xxx-person").unwrap().is_currency());
}

#[test]
fn refuses_a_rate() {
    // A key never divides by a unit: a rate is its unit over `per_unit`
    // keys. Only a unit constant may follow `-per-`.
    for rate in [
        "curr-usd-per-curr-eur",
        "percent-per-year",
        "microgram-per-kilogram-minute",
        "part-per-million",
        "part-per-1e6-meter",
        "part-per-01",
        "part-per-1e",
        "part-per-1e06",
        "meter-per-1e3-per-1e3",
    ] {
        assert!(Unit::parse(rate).is_none(), "{rate}");
    }
}

#[test]
fn refuses_what_is_not_a_core_unit_identifier() {
    for bad in [
        // Empty, whitespace, case, and empty tokens.
        "",
        "a b",
        "-meter",
        "meter-",
        "kilo--meter",
        // The old catalogue syntax.
        "kilo:meter/hour",
        "meter^2",
        "USD:minor",
        "counter:本",
        "var:x",
        // `-per-` at either end, or twice.
        "per-1e6",
        "meter-per",
        "per",
        "meter-per-second-per-second",
        // `curr-` and `xxx-` need what follows them.
        "curr",
        "curr-usdx",
        "curr-123",
        "xxx",
        // A dimensionality prefix needs a unit.
        "square-per-hour",
    ] {
        assert!(Unit::parse(bad).is_none(), "{bad}");
    }
}

/// The unit key cases the tables' identifier grammar reads too
/// (`testdata/unit_keys.tsv`): each `key` parses and writes itself back,
/// each `refused` does not parse.
#[test]
fn judges_the_shared_unit_key_cases() {
    let cases = include_str!("../../testdata/unit_keys.tsv");
    let mut judged = 0;
    for line in cases.lines().filter(|line| !line.starts_with('#')) {
        let mut cells = line.split('\t');
        let (key, verdict) = (cells.next().unwrap(), cells.next().unwrap());
        match verdict {
            "key" => assert_eq!(
                Unit::parse(key).map(|unit| unit.key()).as_deref(),
                Some(key),
                "{key}"
            ),
            "refused" => assert!(Unit::parse(key).is_none(), "{key}"),
            other => panic!("{key}: unknown verdict {other:?}"),
        }
        judged += 1;
    }
    assert!(judged > 0, "no unit key cases");
}
