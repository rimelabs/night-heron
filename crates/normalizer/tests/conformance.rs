//! The `verbalize` rows of the quark conformance corpus through the toy
//! verbalizer: each raw stream goes to the verbalizer as written, and says
//! the row's words or, for `FAIL`, nothing.

mod common;

use night_heron_normalizer::testing::compare::normalize_spoken;

#[test]
fn the_verbalize_rows_say_their_words() {
    let grammar = common::harness::toy_grammar();
    let path = common::harness::conformance_path();
    let conformance = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let symbols = grammar.verbalizer_symbols();
    let mut report = String::new();
    let mut rows = 0;
    for line in conformance.lines() {
        let Some(rest) = line.strip_prefix("verbalize\t") else {
            continue;
        };
        rows += 1;
        let (input, expected) = rest.split_once('\t').expect("two columns");
        let labels: Vec<i32> = input
            .split(' ')
            .filter(|name| !name.is_empty())
            .map(|name| {
                if let Some(hex) = name.strip_prefix("<0x").and_then(|r| r.strip_suffix('>')) {
                    i32::from_str_radix(hex, 16).unwrap()
                } else if let Some(label) = symbols.label(name) {
                    label as i32
                } else {
                    name.chars().next().unwrap() as i32
                }
            })
            .collect();
        // The raw stream goes to the verbalizer as is: these rows check the
        // ORDER contract, which re-serializing would repair.
        match (expected, grammar.speak_labels(&labels).expect("compose")) {
            ("FAIL", None) => {}
            ("FAIL", Some(spoken)) => {
                report.push_str(&format!("{input}: expected no path, spoke {spoken:?}\n"))
            }
            (expected, Some(spoken)) if normalize_spoken(expected) == normalize_spoken(&spoken) => {
            }
            (expected, actual) => {
                report.push_str(&format!("{input}: expected {expected:?}, got {actual:?}\n"))
            }
        }
    }
    assert!(rows > 0, "no verbalize rows in {}", path.display());
    assert!(report.is_empty(), "verbalize rows failed:\n{report}");
}
