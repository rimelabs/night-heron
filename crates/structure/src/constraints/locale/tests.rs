use super::*;

fn options(tag: &str, concept: Concept) -> Vec<String> {
    Locale::get(tag)
        .unwrap()
        .options(concept)
        .map(str::to_string)
        .collect()
}

/// The (tag, maximal tag) pairs the generator's `_maximal` is tested on
/// too.
const MAXIMAL_TAGS: &str = include_str!("../../../testdata/maximal_tags.tsv");

#[test]
fn a_language_maximizes_by_likely_subtags() {
    let parameters = Parameters::get();
    for line in MAXIMAL_TAGS.lines().skip(1) {
        let (tag, maximal) = line.split_once('\t').expect("tag<TAB>maximal");
        assert_eq!(parameters.maximal(tag).as_deref(), Ok(maximal), "{tag}");
    }
}

#[test]
fn a_tag_is_canonicalized_before_it_maximizes() {
    let parameters = Parameters::get();
    for (tag, maximal) in [
        ("sr-latn", "sr-Latn-RS"),
        ("en-gb", "en-Latn-GB"),
        ("EN-US", "en-Latn-US"),
        ("eng", "en-Latn-US"),
        ("en-x-Test", "en-Latn-US"),
    ] {
        assert_eq!(parameters.maximal(tag).as_deref(), Ok(maximal), "{tag}");
    }
    assert!(parameters.maximal("und").is_err());
    assert!(parameters.maximal("und-TW").is_err());
}

#[test]
fn a_tag_of_no_known_language_is_refused() {
    for tag in ["", "english", "en_US"] {
        assert!(Locale::get(tag).is_err(), "{tag:?}");
    }
}

#[test]
fn the_language_chain_follows_cldr() {
    let chain = |tag: &str| Locale::get(tag).unwrap().chains[&Level::Language].clone();
    // The likely script is dropped, then truncation.
    assert_eq!(chain("ar"), ["ar-EG", "ar", "und"]);
    // An unlikely script keeps the tag; bm-Nkoo's parent is und, not bm.
    assert_eq!(chain("bm-Nkoo"), ["bm-Nkoo", "und"]);
    assert_eq!(chain("yue"), ["yue-HK", "yue", "und"]);
    assert_eq!(
        Locale::get("sat").unwrap().chains[&Level::Script],
        ["und-Olck", "und"]
    );
    assert_eq!(
        Locale::get("sat").unwrap().chains[&Level::Region],
        ["und-IN", "und"]
    );
}

#[test]
fn a_parameter_comes_from_the_nearest_ancestor_that_sets_it() {
    // ar-EG writes arab by default; ar adds latn; Arabic script adds
    // arabext.
    let ar = options("ar", Concept::NumeralSystem);
    assert!(ar.contains(&"arab".to_string()), "{ar:?}");
    assert!(ar.contains(&"arabext".to_string()), "{ar:?}");
    let ar_eg = Locale::get("ar").unwrap();
    assert!(
        ar_eg
            .provenance
            .iter()
            .any(|p| p.parameter == "numeral_system.language"
                && p.option == "arab"
                && p.from == "ar-EG")
    );
    // Plains Cree has no CLDR data: language parameters come from und.
    assert!(
        Locale::get("crk-Cans")
            .unwrap()
            .provenance
            .iter()
            .filter(|p| p.parameter == "numeral_system.language")
            .all(|p| p.from == "und")
    );
    // English never licenses another numeral system than latn.
    assert_eq!(options("en", Concept::NumeralSystem), ["latn"]);
}

#[test]
fn weights_follow_the_evidence() {
    let hi = Locale::get("hi").unwrap();
    let weight = |concept, option: &str| hi.weights[&(concept, option.to_string())];
    // CLDR's default is latn; deva is native.
    assert_eq!(weight(Concept::NumeralSystem, "latn"), Weight(1000));
    assert_eq!(weight(Concept::NumeralSystem, "deva"), Weight(600));
    // India prefers the 12-hour clock.
    assert!(weight(Concept::Clock, "h") > weight(Concept::Clock, "H"));
    // A grouping of India's plan weighs more than one of another region's.
    assert_eq!(weight(Concept::TelephoneGrouping, "5,5"), Weight(1000));
}

#[test]
fn ordinal_categories_follow_cldr() {
    let parameters = Parameters::get();
    assert_eq!(parameters.ordinal_category("en", 22), "two");
    assert_eq!(parameters.ordinal_category("en", 12), "other");
    assert_eq!(parameters.ordinal_category("hi", 4), "few");
    assert_eq!(parameters.ordinal_category("kl", 4), "other");
}

#[test]
fn a_language_without_embedded_tables_reads_its_licensed_forms() {
    // German has no embedded language tables in this crate, so it reads the
    // forms licensed by CLDR and root; `Jhr.`, which CLDR does not list, is
    // absent.
    let german = Locale::get("de").unwrap();
    assert_eq!(german.units_read("Jhr."), None);
    for form in ["K", "kg", "€"] {
        assert_eq!(
            german.units_read(form).cloned().unwrap_or_default(),
            german.written_units(form),
            "{form}"
        );
    }
}

#[test]
fn a_written_form_comes_from_the_tables_and_from_cldr() {
    let units = |tag: &str, form: &str| -> Vec<String> {
        Locale::get(tag)
            .unwrap()
            .written_units(form)
            .into_iter()
            .collect()
    };
    // English has tables: $ writes the US dollar and, as alternatives,
    // the other dollars and pesos.
    let dollar = units("en", "$");
    assert!(dollar.contains(&"curr-usd".to_string()), "{dollar:?}");
    assert!(dollar.contains(&"curr-cad".to_string()), "{dollar:?}");
    assert!(!dollar.contains(&"curr-eur".to_string()), "{dollar:?}");
    // A table's form is compared without its spaces.
    assert_eq!(units("en", "sqft"), ["square-foot"]);
    assert_eq!(units("en", "sq ft"), ["square-foot"]);
    // Australian English inherits the English tables and adds CLDR's
    // Australian forms, nearer than the tables.
    assert!(units("en-AU", "$").contains(&"curr-aud".to_string()));
    assert!(units("en-AU", "$").contains(&"curr-cad".to_string()));
    assert_eq!(units("en-AU", "km"), ["kilometer"]);
    // The code AFN is CLDR's everywhere: CLDR's forms stand beside a
    // language's own.
    assert_eq!(units("en", "AFN"), ["curr-afn"]);
    assert_eq!(units("fr", "AFN"), ["curr-afn"]);
    // French has no tables: CLDR's French forms, then the root's.
    let french_dollar = units("fr", "$");
    assert!(french_dollar.contains(&"curr-usd".to_string()));
    assert!(!french_dollar.contains(&"curr-eur".to_string()));
    assert_eq!(units("fr", "€"), ["curr-eur"]);
    assert_eq!(units("fr", "USD"), ["curr-usd"]);
    // Norwegian Bokmål writes kr for its krone.
    assert!(units("nb", "kr").contains(&"curr-nok".to_string()));
    // The root's table adds to the forms of a locale with no tables: K is
    // the kilometer of a 10K and the karat of gold as well as CLDR's kelvin.
    let k = units("nl", "K");
    for unit in ["kilometer", "karat", "kelvin"] {
        assert!(k.contains(&unit.to_string()), "{k:?}");
    }
    // Plains Cree has no CLDR data of its own: the root's table and CLDR's
    // root forms both apply.
    assert!(units("crk-Cans", "m").contains(&"minute".to_string()));
    assert!(units("crk-Cans", "km").contains(&"kilometer".to_string()));
    // English lists its own K (kelvin, and the karat of gold as an
    // alternative), which replaces the root's, beside CLDR's.
    let k = units("en", "K");
    assert!(k.contains(&"karat".to_string()), "{k:?}");
    assert!(!k.contains(&"kilometer".to_string()), "{k:?}");
    // A form only the root's table lists reaches English too.
    assert!(units("en", "w").contains(&"watt".to_string()));
    // The US layer's F is the fahrenheit of English, whose chain holds the
    // layer, and not of Spanish in Spain.
    assert!(units("en", "F").contains(&"fahrenheit".to_string()));
    assert!(!units("es", "F").contains(&"fahrenheit".to_string()));
}

#[test]
fn a_language_with_tables_reads_its_tables_units_and_one_without_its_licensed() {
    let read = |tag: &str, form: &str| -> Vec<String> {
        Locale::get(tag)
            .unwrap()
            .units_read(form)
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    };
    // English removes the root's K kilometer, whereas French (which has no
    // embedded tables) still reads the root's forms.
    assert!(!read("en", "K").contains(&"kilometer".to_string()));
    assert!(read("en", "K").contains(&"kelvin".to_string()));
    assert!(read("fr", "K").contains(&"kilometer".to_string()));
    // CLDR's lone P is the pula, which English does not read it as.
    assert!(!read("en", "P").contains(&"curr-bwp".to_string()));
}

#[test]
fn a_written_form_s_default_weighs_most() {
    let en = Locale::get("en").unwrap();
    let weight = |option: &str| en.weights[&(Concept::WrittenUnit, option.to_string())];
    assert_eq!(weight("$=curr-usd"), Weight::FULL);
    // The root's table has no defaults: its forms weigh as alternatives.
    assert!(weight("w=watt") < Weight::FULL);
    assert!(weight("$=curr-cad") < Weight::FULL);
    assert_eq!(weight("m=meter"), Weight::FULL);
    assert!(weight("m=minute") < weight("m=meter"));
}

#[test]
fn option_texts_parse() {
    assert_eq!(grouping("3,3..4,4"), Some(vec![(3, 3), (3, 4), (4, 4)]));
    assert_eq!(grouping("3,x"), None);
    assert_eq!(ordinal_suffix("en:one:st"), Some(("en", "one", "st")));
    assert_eq!(written_unit("$=curr-usd"), Some(("$", "curr-usd")));
    assert_eq!(written_unit("=x=xxx-times"), Some(("=x", "xxx-times")));
    assert_eq!(
        written_unit(&written_unit_option("km/h", "kilometer")),
        Some(("km/h", "kilometer"))
    );
}
