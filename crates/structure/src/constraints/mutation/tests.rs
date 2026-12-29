use super::*;

fn operators(rendering: &str, locale: &str) -> Vec<(Rule, String)> {
    let wire: quark::Node = rendering.parse().unwrap();
    parameter_mutations(&wire, Locale::get(locale).unwrap())
        .into_iter()
        .map(|mutation| (mutation.code, mutation.operator))
        .collect()
}

#[test]
fn a_minute_and_a_second_without_an_hour_are_pushed_to_60() {
    let found = operators("<TemporalName> @minute 30 @second 15 </>", "en");
    assert!(found.contains(&(Rule::T4, "minute 60".into())), "{found:?}");
    assert!(found.contains(&(Rule::T4, "second 60".into())), "{found:?}");
}

#[test]
fn a_suffix_after_a_cldr_ordinal_is_made_to_disagree() {
    let found = operators(
        "<SequencePosition> @value 1 @construction plain @written_form arabic_suffixed @suffix_written st </>",
        "en",
    );
    assert!(
        found.contains(&(Rule::S4, "a disagreeing suffix".into())),
        "{found:?}"
    );
}
