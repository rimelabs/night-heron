use super::*;

#[test]
fn spellings_round_trip() {
    for value in PairRole::ALL {
        assert_eq!(PairRole::parse(value.as_str()), Some(*value));
    }
    assert_eq!(PairRole::VALUES.len(), PairRole::ALL.len());
    assert_eq!(Month::parse("12"), Some(Month::December));
    assert_eq!(Month::December.number(), 12);
    assert_eq!(Month::February.days(Some(2024)), 29);
    assert_eq!(Month::February.days(Some(1900)), 28);
    assert_eq!(Month::February.days(None), 29);
    assert_eq!(PowerOfTen::Eighteen.exponent(), 18);
    assert_eq!(PowerOfTen::parse("15").map(PowerOfTen::exponent), Some(15));
    assert_eq!(Sign::parse("positive"), None);
}
