use super::*;

fn numerals() -> Numerals {
    Numerals::from_facts(&serde_json::json!({
      "numbering_systems": {
        "latn": "0123456789", "arab": "٠١٢٣٤٥٦٧٨٩", "olck": "᱐᱑᱒᱓᱔᱕᱖᱗᱘᱙"
      },
      "additive_systems": {"ethi": {
        "፩": 1, "፪": 2, "፫": 3, "፬": 4, "፭": 5, "፮": 6, "፯": 7, "፰": 8, "፱": 9,
        "፲": 10, "፳": 20, "፴": 30, "፵": 40, "፶": 50, "፷": 60, "፸": 70,
        "፹": 80, "፺": 90, "፻": 100, "፼": 10000
      }},
      "decimal_symbols": [".", ",", "٫"]
    }))
    .unwrap()
}

fn read(text: &str) -> Option<(String, String, bool)> {
    numerals()
        .read(text)
        .map(|reading| (reading.system, reading.digits, reading.fraction))
}

#[test]
fn decimal_digits_read_by_position() {
    assert_eq!(read("٠٥"), Some(("arab".into(), "05".into(), false)));
    assert_eq!(read("᱒᱐᱒᱕"), Some(("olck".into(), "2025".into(), false)));
    assert_eq!(read("1941"), Some(("latn".into(), "1941".into(), false)));
    assert_eq!(read("44.7"), Some(("latn".into(), "44".into(), true)));
    assert_eq!(read("٤٤٫٧"), Some(("arab".into(), "44".into(), true)));
}

#[test]
fn mixed_systems_and_other_characters_do_not_read() {
    assert_eq!(read("1٢"), None);
    assert_eq!(read("1x"), None);
    assert_eq!(read(""), None);
    assert_eq!(read("4.٧"), None);
    assert_eq!(read("+1"), None);
}

#[test]
fn ethiopic_numerals_read_by_value() {
    assert_eq!(read("፲፱፻፵፩"), Some(("ethi".into(), "1941".into(), false)));
    assert_eq!(read("፻፲፱"), Some(("ethi".into(), "119".into(), false)));
    assert_eq!(read("፲"), Some(("ethi".into(), "10".into(), false)));
    assert_eq!(read("፼"), Some(("ethi".into(), "10000".into(), false)));
    assert_eq!(
        read("፲፪፼፫፻፵፭"),
        Some(("ethi".into(), "120345".into(), false))
    );
    assert_eq!(read("፻፼"), Some(("ethi".into(), "1000000".into(), false)));
}

#[test]
fn ill_formed_ethiopic_numerals_do_not_read() {
    // Two units, units before tens, ascending terms.
    assert_eq!(read("፩፩"), None);
    assert_eq!(read("፩፲"), None);
    assert_eq!(read("፫፻፪፼"), None);
}
