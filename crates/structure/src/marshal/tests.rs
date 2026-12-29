use super::*;

fn wire(text: &str) -> quark::Node {
    text.parse().unwrap()
}

#[test]
fn marshals_the_design_examples_and_round_trips() {
    let examples = [
        "<Quantity> @integer 4 @decimal_tail 2 @magnitude 6 @magnitude_written M @unit curr-usd @unit_written USD </>",
        "<Quantity> @part <Quantity> @integer 2 @unit hour @unit_written hour </> @part <Quantity> @integer 45 @unit minute @unit_written minute </> </>",
        "<TemporalName> @written_order md @month 5 @day 12 </>",
        "<Identifier> @scheme telephone @separator paren @segment 412 @separator space @segment 553 @separator hyphen @segment 7833 </>",
        "<DistributivePair> @role vitals @part <Quantity> @integer 120 </> @part <Quantity> @integer 80 </> </>",
        "<Interval> @from <Quantity> @integer 1 @numerator 1 @denominator 2 </> @to <Quantity> @integer 2 </> @unit hour @unit_written hour </>",
        "<TitledName> @title <Text> @written Dr. @expansion Doctor @expansion_class abbreviation </> @name <Text> @words Whitcomb </> </>",
        "<Text> @words hello </>",
        "<TemporalName> @written_order month_word_day_year @month 4 @day 21 @day_suffix_written st @year 2026 </>",
        "<Quantity> @integer 5 @approximation at_least @approximation_written + </>",
        "<Interval> @from <Quantity> @integer 5 </> @to <Quantity> @integer 10 </> @approximation approximately @approximation_written \\~ </>",
        "<Quantity> @integer 5 @proclitic ב @proclitic_function in ~grouping pairs ~grouping hundreds ~language he </>",
        "<Quantity> @integer 1991 @enclitic ን @enclitic_function and </>",
        // A rate, its denominators and the amount on the first, serialized
        // in schema order; a minor-unit amount; repeated locality members,
        // one per word.
        "<Quantity> @integer 250 @unit milligram @per_unit milliliter @unit_written mg/mL @unit_denominator_amount 5 </>",
        "<Quantity> @integer 5 @unit microgram @per_unit kilogram @per_unit minute @unit_written mcg/kg/min </>",
        "<Quantity> @integer 50 @unit curr-usd @denomination minor @unit_written ¢ </>",
        "<Address> @locality <Text> @words New </> @locality <Text> @words Orleans </> @region <Text> @written LA @expansion louisiana @expansion_class whitelist </> @postal_code <Identifier> @scheme postal @separator none @segment 70130 </> </>",
    ];
    for example in examples {
        let node = from_quark(&wire(example), Strictness::Strict)
            .unwrap_or_else(|e| panic!("{example}: {e}"));
        let again = from_quark(&to_quark(&node), Strictness::Strict).unwrap();
        assert_eq!(again, node, "{example}");
    }
    // Members come out in schema order, attachments then attributes last.
    let node = from_quark(&wire("<Quantity> ~grouping pairs @suffix s @unit curr-usd @unit_written USD @suffix_function plural @integer 1 </>"), Strictness::Strict).unwrap();
    assert_eq!(
        to_quark(&node).to_string(),
        "<Quantity> @integer 1 @unit curr-usd @unit_written USD @suffix s @suffix_function plural ~grouping pairs </>"
    );
}

#[test]
fn distributes_units_into_endpoints_and_factors_them_back() {
    let node = from_quark(
            &wire("<Interval> @from <Quantity> @integer 70 </> @to <Quantity> @integer 72 </> @unit kilometer @unit_written km </>"),
            Strictness::Strict,
        )
        .unwrap();
    let Core::Interval(interval) = &node.core else {
        panic!()
    };
    assert_eq!(
        quantity_of(&interval.from)
            .unwrap()
            .unit
            .as_ref()
            .unwrap()
            .key(),
        "kilometer"
    );
    assert_eq!(
        quantity_of(&interval.to)
            .unwrap()
            .unit
            .as_ref()
            .unwrap()
            .key(),
        "kilometer"
    );

    let mut twice = node.clone();
    twice.realization.unit_once = Hint::Prefer(UnitOnce::False);
    assert_eq!(
        to_quark(&twice).to_string(),
        "<Interval> @from <Quantity> @integer 70 @unit kilometer @unit_written km </> @to <Quantity> @integer 72 @unit kilometer @unit_written km </> ~unit_once false </>"
    );
    let conflict = from_quark(
        &wire(
            "<Interval> @from <Quantity> @integer 1 @unit meter @unit_written meter </> @to <Quantity> @integer 2 </> @unit hour @unit_written hour </>",
        ),
        Strictness::Strict,
    );
    assert!(matches!(
        conflict,
        Err(MarshalError::UnitDistributionConflict { .. })
    ));
    let not_a_quantity = from_quark(
        &wire(
            "<Interval> @from <Text> @words a </> @to <Text> @words b </> @unit hour @unit_written hour </>",
        ),
        Strictness::Strict,
    );
    assert!(matches!(
        not_a_quantity,
        Err(MarshalError::UnitDistributionConflict { .. })
    ));
}

#[test]
fn the_unit_group_distributes_and_factors_only_whole() {
    // A node-level unit group (unit, per_unit, unit_written,
    // unit_denominator_amount) distributes into the endpoints and factors
    // back identically.
    let rate = from_quark(
      &wire(
        "<Interval> @from <Quantity> @integer 4 </> @to <Quantity> @integer 6 </> @unit liter @per_unit kilometer @unit_written L/km @unit_denominator_amount 100 </>",
      ),
      Strictness::Strict,
    )
    .unwrap();
    let Core::Interval(interval) = &rate.core else {
        panic!()
    };
    for endpoint in [&interval.from, &interval.to] {
        let quantity = quantity_of(endpoint).unwrap();
        assert_eq!(quantity.unit.as_ref().unwrap().key(), "liter");
        assert_eq!(
            quantity.per_unit.iter().map(Unit::key).collect::<Vec<_>>(),
            ["kilometer"]
        );
        assert_eq!(
            quantity.unit_denominator_amount.as_ref().unwrap().as_str(),
            "100"
        );
    }
    assert_eq!(
        to_quark(&rate).to_string(),
        "<Interval> @from <Quantity> @integer 4 </> @to <Quantity> @integer 6 </> @unit liter @per_unit kilometer @unit_written L/km @unit_denominator_amount 100 </>"
    );
    // Endpoints sharing unit and unit_written but differing in the amount
    // keep the whole group on every endpoint: nothing factors.
    let mixed = "<Interval> @from <Quantity> @integer 4 @unit liter @per_unit kilometer @unit_written L/km @unit_denominator_amount 100 </> @to <Quantity> @integer 6 @unit liter @per_unit kilometer @unit_written L/km </> </>";
    assert_eq!(
        to_quark(&from_quark(&wire(mixed), Strictness::Strict).unwrap()).to_string(),
        mixed
    );
    // A node-level amount conflicting with an endpoint's own is an error.
    let conflict = from_quark(
        &wire(
            "<Interval> @from <Quantity> @integer 4 @unit liter @per_unit kilometer @unit_written L/km @unit_denominator_amount 50 </> @to <Quantity> @integer 6 </> @unit liter @per_unit kilometer @unit_written L/km @unit_denominator_amount 100 </>",
        ),
        Strictness::Strict,
    );
    assert!(matches!(
        conflict,
        Err(MarshalError::UnitDistributionConflict { .. })
    ));
    // So do endpoints differing only in a denominator.
    let other_denominator = "<Interval> @from <Quantity> @integer 4 @unit curr-usd @per_unit hour @unit_written $/hr </> @to <Quantity> @integer 6 @unit curr-usd @per_unit day @unit_written $/hr </> </>";
    assert_eq!(
        to_quark(&from_quark(&wire(other_denominator), Strictness::Strict).unwrap()).to_string(),
        other_denominator
    );
    // A node-level denominator conflicting with an endpoint's own is an
    // error.
    let per_unit_conflict = from_quark(
        &wire(
            "<Interval> @from <Quantity> @integer 4 @unit curr-usd @per_unit day @unit_written $/hr </> @to <Quantity> @integer 6 </> @unit curr-usd @per_unit hour @unit_written $/hr </>",
        ),
        Strictness::Strict,
    );
    assert!(matches!(
      per_unit_conflict,
      Err(MarshalError::UnitDistributionConflict { field, .. }) if field == "per_unit"
    ));
    // A count per a unit (6-8/day) has denominators and no unit: the
    // group distributes and factors back the same way.
    let per_day = "<Interval> @from <Quantity> @integer 6 </> @to <Quantity> @integer 8 </> @per_unit day @unit_written /day </>";
    let parsed = from_quark(&wire(per_day), Strictness::Strict).unwrap();
    let Core::Interval(interval) = &parsed.core else {
        panic!()
    };
    for endpoint in [&interval.from, &interval.to] {
        let quantity = quantity_of(endpoint).unwrap();
        assert!(quantity.unit.is_none());
        assert_eq!(
            quantity.per_unit.iter().map(Unit::key).collect::<Vec<_>>(),
            ["day"]
        );
    }
    assert_eq!(to_quark(&parsed).to_string(), per_day);
    // A DistributivePair distributes the group the same way.
    let pair = "<DistributivePair> @role dimensions @part <Quantity> @integer 2 </> @part <Quantity> @integer 3 </> @unit curr-usd @denomination minor @per_unit square-foot @unit_written ¢/sqft </>";
    let parsed = from_quark(&wire(pair), Strictness::Strict).unwrap();
    let Core::DistributivePair(parts) = &parsed.core else {
        panic!()
    };
    for part in &parts.parts {
        let quantity = quantity_of(part).unwrap();
        assert_eq!(quantity.denomination, Some(Denomination::Minor));
        assert_eq!(quantity.per_unit.len(), 1);
    }
    assert_eq!(to_quark(&parsed).to_string(), pair);
    // A series distributes a magnitude into every part and factors it back.
    let series = "<DistributivePair> @role series @part <Quantity> @integer 1 </> @part <Quantity> @integer 2 </> @unit curr-usd @unit_written $ @magnitude 6 @magnitude_written M </>";
    let parsed = from_quark(&wire(series), Strictness::Strict).unwrap();
    let Core::DistributivePair(parts) = &parsed.core else {
        panic!()
    };
    for part in &parts.parts {
        let quantity = quantity_of(part).unwrap();
        assert_eq!(quantity.magnitude, Some(PowerOfTen::parse("6").unwrap()));
        assert_eq!(quantity.magnitude_written.as_deref(), Some("M"));
    }
    assert_eq!(to_quark(&parsed).to_string(), series);
    // A node-level amount over a non-Quantity endpoint is the same error.
    let not_a_quantity = from_quark(
        &wire(
            "<Interval> @from <Text> @words a </> @to <Text> @words b </> @unit_denominator_amount 5 </>",
        ),
        Strictness::Strict,
    );
    assert!(matches!(
        not_a_quantity,
        Err(MarshalError::UnitDistributionConflict { .. })
    ));
}

#[test]
fn refuses_a_rate_as_a_unit_key() {
    // A key names one unit; a rate is its unit over `per_unit` keys.
    for (text, field) in [
        (
            "<Quantity> @integer 78 @unit kilometer-per-hour @unit_written km/h </>",
            "unit",
        ),
        (
            "<Quantity> @integer 9 @unit curr-usd-per-night @unit_written $/night </>",
            "unit",
        ),
        (
            "<Quantity> @integer 5 @unit microgram @per_unit kilogram-per-minute @unit_written mcg/kg/min </>",
            "per_unit",
        ),
        (
            "<Interval> @from <Quantity> @integer 4 </> @to <Quantity> @integer 6 </> @unit liter-per-kilometer @unit_written L/km </>",
            "unit",
        ),
    ] {
        assert!(
            matches!(
              from_quark(&wire(text), Strictness::Strict),
              Err(MarshalError::ClosedValueNotInVocabulary { field: f, .. }) if f == field
            ),
            "{text}"
        );
    }
    assert!(
        from_quark(
            &wire("<Quantity> @integer 5 @unit part-per-1e6 @unit_written ppm </>"),
            Strictness::Strict
        )
        .is_ok()
    );
}

#[test]
fn completes_an_abbreviated_end() {
    let parse = |text: &str| {
        from_quark(&wire(text), Strictness::Strict).unwrap_or_else(|e| panic!("{text}: {e}"))
    };
    let interval = |node: &Node| match &node.core {
        Core::Interval(interval) => interval.clone(),
        other => panic!("not an Interval: {other:?}"),
    };
    // Years: "He served 1968-69 abroad" — the grammar emits the end as
    // written; the marshaller completes it (R4) and `to_quark` renders the
    // completed form with the flag kept.
    let years = parse(
        "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 69 </> @end_abbreviated true </>",
    );
    let Core::TemporalName(to) = &interval(&years).to.core else {
        panic!()
    };
    assert_eq!(to.year.as_ref().unwrap().0, "1969");
    assert_eq!(
        to_quark(&years).to_string(),
        "<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 1969 </> @end_abbreviated true </>"
    );
    // The completed wire re-parses to the same structure (idempotent).
    assert_eq!(parse(&to_quark(&years).to_string()), years);
    // Pages: "pp. 112-15" → 115.
    let pages = parse(
        "<Interval> @from <Quantity> @integer 112 </> @to <Quantity> @integer 15 </> @end_abbreviated true </>",
    );
    assert_eq!(
        quantity_of(&interval(&pages).to)
            .unwrap()
            .integer
            .as_ref()
            .unwrap()
            .0,
        "115"
    );
    // IndexVector components: "Romans 12:1-2" → [12, 2].
    let verses = parse(
        "<Interval> @from <IndexVector> @scheme chapter_verse @separator colon @component 12 @component 1 </> @to <IndexVector> @scheme chapter_verse @separator colon @component 2 </> @end_abbreviated true </>",
    );
    let Core::IndexVector(to) = &interval(&verses).to.core else {
        panic!()
    };
    assert_eq!(to.components, vec!["12".to_string(), "2".to_string()]);
    // Without the flag nothing is completed (the R3/R2 validators then
    // judge the raw endpoints).
    let unflagged =
        parse("<Interval> @from <TemporalName> @year 1968 </> @to <TemporalName> @year 69 </> </>");
    let Core::TemporalName(to) = &interval(&unflagged).to.core else {
        panic!()
    };
    assert_eq!(to.year.as_ref().unwrap().0, "69");
    // An end no shorter than the start is left as written.
    let longer = parse(
        "<Interval> @from <Quantity> @integer 112 </> @to <Quantity> @integer 1150 </> @end_abbreviated true </>",
    );
    assert_eq!(
        quantity_of(&interval(&longer).to)
            .unwrap()
            .integer
            .as_ref()
            .unwrap()
            .0,
        "1150"
    );
}

#[test]
fn errors_name_the_type_and_field() {
    let strict = |text: &str| from_quark(&wire(text), Strictness::Strict);
    assert!(matches!(
        strict("<Quantity> @scheme telephone </>"),
        Err(MarshalError::UnknownField {
            signature_bearing: true,
            ..
        })
    ));
    assert!(matches!(
        strict("<Quantity> @nope 1 </>"),
        Err(MarshalError::UnknownField {
            signature_bearing: false,
            ..
        })
    ));
    assert!(matches!(
        strict("<Quantity> @integer 1 @unit_class none </>"),
        Err(MarshalError::DerivedFieldEmitted { .. })
    ));
    assert!(matches!(
        strict("<Quantity> @integer 1 @integer 2 </>"),
        Err(MarshalError::RepeatedSingular { .. })
    ));
    assert!(matches!(
        strict("<Quantity> @sign maybe </>"),
        Err(MarshalError::ClosedValueNotInVocabulary { .. })
    ));
    assert!(matches!(
        strict("<Quantity> @unit kilo:meter @unit_written km </>"),
        Err(MarshalError::ClosedValueNotInVocabulary { .. })
    ));
    assert!(matches!(
        strict("<Quantity> @integer <Quantity> </> </>"),
        Err(MarshalError::WrongValueKind {
            expected: "text",
            ..
        })
    ));
    assert!(matches!(
        strict("<Interval> @from 1 </>"),
        Err(MarshalError::WrongValueKind {
            expected: "node",
            ..
        })
    ));
    assert!(matches!(
        strict("<Interval> @from <Quantity> </> </>"),
        Err(MarshalError::MissingField { .. })
    ));
    assert!(matches!(
        strict("<TitledName> @title <Quantity> </> </>"),
        Err(MarshalError::WrongChildType { .. })
    ));
    assert!(matches!(
        strict("<Quantity> ~nope x </>"),
        Err(MarshalError::UnknownAttribute { .. })
    ));
    assert!(matches!(
        strict("<Quantity> ~connector to </>"),
        Err(MarshalError::AttributeNotDeclaredForType { .. })
    ));
    assert!(matches!(
        strict("<Quantity> ~grouping sometimes </>"),
        Err(MarshalError::ClosedValueNotInVocabulary { .. })
    ));
    let invalid_utf8 = quark::Node::new("Quantity").field("integer", vec![0xFF]);
    assert!(matches!(
        from_quark(&invalid_utf8, Strictness::Strict),
        Err(MarshalError::InvalidUtf8 { .. })
    ));
    let whitespace = quark::Node::new("Text").field("words", "a b");
    assert!(matches!(
        from_quark(&whitespace, Strictness::Strict),
        Err(MarshalError::WhitespaceInValue { .. })
    ));
    // A hand-built tree may hold a NUL the wire cannot carry; it stops
    // here, in a field or an attribute, rather than at serialization.
    let nul_field = quark::Node::new("Text").field("words", "a\0b");
    assert!(matches!(
      from_quark(&nul_field, Strictness::Strict),
      Err(MarshalError::NulInValue { field, .. }) if field == "words"
    ));
    let nul_attribute = quark::Node::new("Quantity")
        .field("integer", "1")
        .attribute("language", "e\0n");
    assert!(matches!(
      from_quark(&nul_attribute, Strictness::Strict),
      Err(MarshalError::NulInValue { field, .. }) if field == "language"
    ));
}

#[test]
fn a_shared_field_needs_an_endpoint_to_carry_it() {
    let strict = |text: &str| from_quark(&wire(text), Strictness::Strict);
    // A pair without parts would drop its unit.
    assert!(matches!(
      strict("<DistributivePair> @role dimensions @unit meter @unit_written m </>"),
      Err(MarshalError::MissingField { field, .. }) if field == "part"
    ));
    assert!(strict("<DistributivePair> @role dimensions </>").is_ok());
    // The conflict names the field being distributed, written forms too.
    let conflict_field = |text: &str| match strict(text) {
        Err(MarshalError::UnitDistributionConflict { field, .. }) => field,
        other => panic!("{text}: {other:?}"),
    };
    let text_endpoints = "@from <TemporalName> @hour 3 </> @to <TemporalName> @hour 5 </>";
    assert_eq!(
        conflict_field(&format!(
            "<Interval> {text_endpoints} @magnitude_written M </>"
        )),
        "magnitude_written"
    );
    assert_eq!(
        conflict_field(&format!(
            "<Interval> {text_endpoints} @magnitude 6 @magnitude_written M </>"
        )),
        "magnitude"
    );
    assert_eq!(
        conflict_field(&format!("<Interval> {text_endpoints} @unit_written m </>")),
        "unit_written"
    );
}

#[test]
fn each_meaning_has_one_spelling() {
    let strict = |text: &str| from_quark(&wire(text), Strictness::Strict);
    for accepted in [
        "<Identifier> @scheme id_number @separator none @segment 1850315123456 </>",
        "<Identifier> @scheme model @separator none @segment 747 </>",
        "<TemporalName> @hour 12 @day_part daytime </>",
        "<Quantity> @integer 20 @suffix ዶ @suffix_function particle </>",
        "<Quantity> @integer 60 @suffix inngorpoq @suffix_function derivation </>",
        "<Quantity> @integer 5 @proclitic ב @proclitic_function in </>",
        "<Quantity> @integer 1991 @enclitic ን @enclitic_function and </>",
        "<Quantity> @integer 1991 @enclitic ውን @enclitic_function also </>",
    ] {
        assert!(strict(accepted).is_ok(), "{accepted}");
    }
    for refused in [
        "<Identifier> @scheme personal_id @separator none @segment 1 </>",
        "<Identifier> @scheme designation @separator none @segment 1 </>",
        "<TemporalName> @hour 12 @day_part day </>",
        "<Quantity> @integer 20 @suffix ዶ @suffix_function topic_particle </>",
        "<Quantity> @integer 60 @suffix x @suffix_function derivational </>",
        "<Quantity> @integer 1991 @suffix ን @suffix_function conjunction </>",
    ] {
        assert!(
            matches!(
                strict(refused),
                Err(MarshalError::ClosedValueNotInVocabulary { .. })
            ),
            "{refused}"
        );
    }
    assert!(matches!(
        strict("<Quantity> @integer 5 @clitic ב </>"),
        Err(MarshalError::UnknownField { .. })
    ));
}

#[test]
fn lenient_mode_keeps_unknown_non_signature_members() {
    let node = from_quark(
        &wire("<Quantity> @integer 1 @nope x ~nope y ~connector to </>"),
        Strictness::Lenient,
    )
    .unwrap();
    assert_eq!(node.extra.len(), 3);
    assert_eq!(
        to_quark(&node).to_string(),
        "<Quantity> @integer 1 @nope x ~nope y ~connector to </>"
    );
    // Signature-bearing unknowns stay hard errors.
    assert!(matches!(
        from_quark(&wire("<Quantity> @role score </>"), Strictness::Lenient),
        Err(MarshalError::UnknownField {
            signature_bearing: true,
            ..
        })
    ));
}

#[test]
fn unknown_types_are_carried_through() {
    let node = from_quark(&wire("<Mystery> @anything 1 </>"), Strictness::Strict).unwrap();
    assert!(matches!(node.core, Core::Unknown(_)));
    assert_eq!(to_quark(&node).to_string(), "<Mystery> @anything 1 </>");
}
