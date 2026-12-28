use super::*;

#[test]
fn digits_helpers() {
    assert!(Digits::new("007").is_well_formed());
    assert!(!Digits::new("").is_well_formed());
    assert!(!Digits::new("1a").is_well_formed());
    assert_eq!(Digits::new("007").canonical(), "7");
    assert_eq!(Digits::new("000").canonical(), "0");
    assert_eq!(Digits::new("42").value(), Some(42));
}

#[test]
fn every_clock_field_is_a_clock_reading() {
    assert!(!TemporalName::default().has_clock());
    let clock_fields: [fn(&mut TemporalName); 8] = [
        |t| t.hour = Some(Digits::new("9")),
        |t| t.minute = Some(Digits::new("05")),
        |t| t.second = Some(Digits::new("30")),
        |t| t.meridiem = Some(Meridiem::Pm),
        |t| t.named_time = Some(NamedTime::Noon),
        |t| t.day_part = Some(DayPart::Morning),
        |t| t.zone = Some("EST".into()),
        |t| t.utc_offset = Some("+2".into()),
    ];
    for set in clock_fields {
        let mut reading = TemporalName::default();
        set(&mut reading);
        assert!(reading.has_clock(), "{reading:?}");
        assert!(!reading.has_calendar(), "{reading:?}");
    }
}

#[test]
fn text_variant_is_derived() {
    assert_eq!(Text::words("hi").variant(), Some(TextVariant::Words));
    assert_eq!(Text::symbol("+").variant(), Some(TextVariant::Symbol));
    let both = Text {
        words: Some("a".into()),
        symbol: Some("+".into()),
        ..Default::default()
    };
    assert_eq!(both.variant(), None);
    assert_eq!(Text::default().variant(), None);
}
