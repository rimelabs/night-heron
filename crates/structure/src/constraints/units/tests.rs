use super::*;

fn quantity(key: &str) -> String {
    let facts = UnitFacts::get();
    let mut base = BaseUnit::default();
    for single in facts.single_units(key).unwrap() {
        base.multiply(&single.base, 1);
    }
    facts.quantity(&base)
}

#[test]
fn a_key_splits_into_its_single_units() {
    let facts = UnitFacts::get();
    let names = |key: &str| -> Option<Vec<(String, i32)>> {
        facts.single_units(key).map(|singles| {
            singles
                .into_iter()
                .map(|single| (single.name, single.power))
                .collect()
        })
    };
    assert_eq!(
        names("square-kilometer-hour"),
        Some(vec![("kilometer".into(), 2), ("hour".into(), 1)])
    );
    assert_eq!(
        names("pound-force-foot"),
        Some(vec![("pound-force".into(), 1), ("foot".into(), 1)])
    );
    assert_eq!(names("part-per-1e6"), Some(vec![("part".into(), 1)]));
    assert_eq!(
        names("kilogram-square-xxx-angstrom-curr-usd"),
        Some(vec![
            ("kilogram".into(), 1),
            ("xxx-angstrom".into(), 2),
            ("curr-usd".into(), 1)
        ])
    );
    // CLDR has no flurb, no ZZZ and the list no xxx-flurb.
    assert_eq!(names("flurb"), None);
    assert_eq!(names("kilo-flurb"), None);
    assert_eq!(names("curr-zzz"), None);
    assert_eq!(names("xxx-flurb"), None);
}

#[test]
fn a_long_key_splits_or_fails_fast() {
    let facts = UnitFacts::get();
    let started = std::time::Instant::now();
    // 25 single units, near the bound.
    let long = vec!["kilometer"; 22].join("-") + "-meter-hour-second";
    assert!(long.len() <= MAX_KEY_LENGTH, "{}", long.len());
    assert_eq!(facts.single_units(&long).map(|units| units.len()), Some(25));
    // A long run that fails only at its end: every position is tried
    // once.
    let failing = vec!["meter"; 40].join("-") + "-flurb";
    assert_eq!(facts.single_units(&failing), None);
    // Beyond the bound, no key is read at all.
    assert_eq!(facts.single_units(&vec!["meter"; 200].join("-")), None);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn a_compound_measures_cldr_s_quantity() {
    assert_eq!(quantity("kilowatt-hour"), "energy");
    assert_eq!(quantity("square-foot"), "area");
    assert_eq!(quantity("percent"), RATIO_QUANTITY);
    assert_eq!(quantity("square-xxx-angstrom"), "area");
    assert_eq!(quantity("curr-usd"), "currency");
    assert_eq!(quantity("xxx-beat"), "beat");
    // A month and an hour are both durations.
    assert_eq!(quantity("month"), "duration");
    assert_eq!(quantity("hour"), "duration");
}

#[test]
fn a_rate_measures_its_quantity_by_reciprocal_or_cancelling() {
    let facts = UnitFacts::get();
    let rate = |unit: &str, per_units: &[&str]| {
        let mut base = BaseUnit::default();
        for single in facts.single_units(unit).unwrap() {
            base.multiply(&single.base, 1);
        }
        for per_unit in per_units {
            for single in facts.single_units(per_unit).unwrap() {
                base.multiply(&single.base, -1);
            }
        }
        facts.quantity(&base)
    };
    assert_eq!(rate("kilometer", &["hour"]), "speed");
    // Miles per gallon is the reciprocal of a consumption.
    assert_eq!(rate("mile", &["gallon"]), "consumption");
    assert_eq!(rate("liter", &["kilometer"]), "consumption");
    assert_eq!(rate("curr-usd", &["xxx-person"]), "currency-per-person");
    assert_eq!(rate("kilometer", &["meter"]), DIMENSIONLESS);
}

#[test]
fn every_simple_unit_derives_the_quantity_the_generator_recorded() {
    let facts = UnitFacts::get();
    let mut checked = 0;
    for (name, recorded) in facts.simple_quantities() {
        let single = facts.single_units(name).unwrap();
        assert_eq!(single.len(), 1, "{name}");
        assert_eq!(Some(facts.quantity(&single[0].base).as_str()), recorded);
        checked += 1;
    }
    assert!(checked > 100, "{checked}");
}

#[test]
fn unit_facts_omits_dead_table_units_and_parses_unit_keys() {
    let raw: serde_json::Value = serde_json::from_str(UNIT_FACTS).unwrap();
    assert!(raw.get("table_units").is_none());
    let facts = UnitFacts::get();
    let cases = include_str!("../../../testdata/unit_keys.tsv");
    let mut checked = 0;
    for line in cases
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
    {
        let mut cells = line.split('\t');
        let (key, verdict) = (cells.next().unwrap(), cells.next().unwrap());
        if verdict == "key" {
            assert!(facts.single_units(key).is_some(), "{key}");
            checked += 1;
        }
    }
    assert!(checked > 0);
}
