//! The constraint checker over the in-repo data: the quark conformance
//! corpus, the toy grammar's corpus, the hand-written cases (`testdata/constraint_cases.tsv`), and the mutations
//! generated from every valid structure among them. The corpora are checked
//! under `en`, with separate regressions for locale-specific rules.

mod common;

use night_heron_structure::constraints::Rule;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use common::split_quoted;
use night_heron_quark as quark;
use night_heron_structure::constraints::check_in;
use night_heron_structure::constraints::locale::Locale;
use night_heron_structure::constraints::mutation::{Donors, mutations};
use night_heron_structure::{Strictness, from_quark, to_quark};

/// The eras whose years count backward, as the English grammar's tables
/// name them (`linearizer_table` `backward_eras`).
const BACKWARD_ERAS: [&str; 2] = ["bc", "bce"];

fn read(variable: &str) -> String {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = match variable {
        "QUARK_CONFORMANCE_CORPUS" => manifest.join("../quark/testdata/conformance.txt"),
        "CONSTRAINT_CASES" => manifest.join("testdata/constraint_cases.tsv"),
        "NIGHT_HERON_TOY_CORPUS" => manifest.join("../../tests/fixtures/toy/toy_sentences.tsv"),
        other => panic!("unexpected corpus variable {other}"),
    };
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Every top-level node of a stream.
fn nodes(rendering: &str) -> Vec<quark::Node> {
    let stream: quark::Stream = rendering
        .parse()
        .unwrap_or_else(|error| panic!("{rendering}: {error}"));
    stream
        .tokens
        .into_iter()
        .filter_map(|token| match token {
            quark::Token::Node(node) => Some(node),
            _ => None,
        })
        .collect()
}

/// `(label, structure)` for every structure of the in-repo corpora.
fn corpora() -> Vec<(String, quark::Node)> {
    let mut out = Vec::new();
    let conformance = read("QUARK_CONFORMANCE_CORPUS");
    for (number, line) in conformance.lines().enumerate() {
        let cells: Vec<&str> = line.split('\t').collect();
        let rendering = match cells.as_slice() {
            ["parse" | "parse_v", _, expected, ..] if !expected.starts_with("ERROR") => expected,
            ["path" | "path_manual", _, _, _, expected, ..] => expected,
            _ => continue,
        };
        for node in nodes(rendering) {
            out.push((format!("conformance.txt:{}", number + 1), node));
        }
    }
    let toy = read("NIGHT_HERON_TOY_CORPUS");
    for line in toy.lines().skip(1) {
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() < 5 {
            continue;
        }
        for node in nodes(cells[2]) {
            out.push((format!("toy corpus {} one-best", cells[0]), node));
        }
        for structure in rivals(cells[4]) {
            out.push((
                format!("toy corpus {} rival", cells[0]),
                structure.parse().unwrap(),
            ));
        }
    }
    out
}

/// The structures of a toy corpus row's rivals, `"span" <node>;"span"
/// <node>`.
fn rivals(cell: &str) -> Vec<String> {
    cell.split(';')
        .filter(|rival| !rival.is_empty())
        .map(|rival| split_quoted(rival).1)
        .collect()
}

#[test]
fn a_rivals_span_text_may_hold_an_angle_bracket() {
    assert_eq!(
        rivals("\"<500>\" <Quantity> @integer 500 </>;\"7\" <Quantity> @integer 7 </>"),
        ["<Quantity> @integer 500 </>", "<Quantity> @integer 7 </>"]
    );
}

/// A hand-written case: its rule is `None` for a `valid` case.
struct Case {
    kind: String,
    code: Option<Rule>,
    rendering: String,
}

fn cases() -> Vec<Case> {
    read("CONSTRAINT_CASES")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            Case {
                kind: cells[0].to_string(),
                code: (!cells[1].is_empty()).then(|| {
                    cells[1]
                        .parse()
                        .unwrap_or_else(|error| panic!("{line}: {error}"))
                }),
                rendering: cells[2].to_string(),
            }
        })
        .collect()
}

/// The typed checker's codes for a wire structure, `None` when it does not
/// marshal.
fn typed_codes(wire: &quark::Node) -> Option<BTreeSet<Rule>> {
    let node = from_quark(wire, Strictness::Strict).ok()?;
    Some(
        check_in(&node, Locale::get("en").unwrap(), &BACKWARD_ERAS)
            .err()
            .unwrap_or_default()
            .iter()
            .map(|violation| violation.code)
            .collect(),
    )
}

/// The corpus structures the checker rejects, by label, with their codes:
/// the conformance corpus's deliberately malformed structures. Every other
/// structure of the corpora that marshals is accepted.
const CORPUS_REJECTIONS: &[(&str, &[Rule])] = &[
    ("conformance.txt:47", &[Rule::DIGITS]),
    ("conformance.txt:48", &[Rule::DIGITS]),
    ("conformance.txt:51", &[Rule::N1]),
    ("conformance.txt:53", &[Rule::B45, Rule::N1]),
    ("conformance.txt:69", &[Rule::DIGITS]),
];

#[test]
fn the_checker_rejects_only_the_recorded_corpus_structures() {
    let mut checked = 0;
    let mut found: BTreeMap<String, BTreeSet<Rule>> = BTreeMap::new();
    for (label, node) in corpora() {
        let Some(codes) = typed_codes(&node) else {
            continue;
        };
        checked += 1;
        if !codes.is_empty() {
            found.entry(label).or_default().extend(codes);
        }
    }
    assert!(checked > 90, "{checked}");
    let expected: BTreeMap<String, BTreeSet<Rule>> = CORPUS_REJECTIONS
        .iter()
        .map(|(label, codes)| (label.to_string(), codes.iter().copied().collect()))
        .collect();
    assert_eq!(found, expected);
}

#[test]
fn the_checker_judges_each_case_as_written() {
    let mut failures = Vec::new();
    for case in cases() {
        let node: quark::Node = case
            .rendering
            .parse()
            .unwrap_or_else(|error| panic!("{}: {error}", case.rendering));
        let Some(codes) = typed_codes(&node) else {
            failures.push(format!("{}: does not marshal", case.rendering));
            continue;
        };
        let expected = match (case.kind.as_str(), case.code) {
            ("valid", None) => codes.is_empty(),
            ("breaks", Some(code)) => codes.contains(&code),
            ("breaks_only", Some(code)) => codes.len() == 1 && codes.contains(&code),
            (kind, code) => panic!("{kind} with rule {code:?}: {}", case.rendering),
        };
        if !expected {
            failures.push(format!(
                "{} {:?} {}: {codes:?}",
                case.kind, case.code, case.rendering
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn raised_ordinal_suffixes_keep_their_spelling_and_agreement() {
    for (value, suffix, accepted) in [
        (1, "ˢᵗ", true),
        (2, "ⁿᵈ", true),
        (3, "ʳᵈ", true),
        (4, "ᵗʰ", true),
        (11, "ᵗʰ", true),
        (21, "ˢᵗ", true),
        (22, "ⁿᵈ", true),
        (1, "ST", true),
        (1, "sᵗ", true),
        (1, "ˢᵀ", true),
        (1, "꟱ᵀ", true),
        (2, "ᴺᴰ", true),
        (3, "ᴿᴰ", true),
        (4, "ᵀᴴ", true),
        (11, "ˢᵗ", false),
        (11, "꟱ᵀ", false),
        (22, "ᵗʰ", false),
        (3, "ⁿᵈ", false),
        (3, "ᴺᴰ", false),
        (1, "ˢᵗᵉ", false),
        (1, "ｓｔ", false),
        (1, "ⓢⓣ", false),
        (1, "ₛₜ", false),
    ] {
        for (rendering, code) in [
            (
                format!(
                    "<SequencePosition> @value {value} @construction plain @written_form arabic_suffixed @suffix_written {suffix} </>"
                ),
                Rule::S4,
            ),
            (
                format!(
                    "<TemporalName> @written_order md @day {value} @day_suffix_written {suffix} @month 5 </>"
                ),
                Rule::N9,
            ),
        ] {
            let expected = if accepted {
                BTreeSet::new()
            } else {
                BTreeSet::from([code])
            };
            let wire: quark::Node = rendering.parse().unwrap();
            assert_eq!(typed_codes(&wire), Some(expected), "{rendering}");
            let structure = from_quark(&wire, Strictness::Strict).unwrap();
            assert_eq!(to_quark(&structure), wire, "{rendering}");
        }
    }
}

#[test]
fn raised_ordinal_suffixes_still_require_the_locale_to_license_them() {
    for (rendering, code) in [
        (
            "<SequencePosition> @value 1 @construction plain @written_form arabic_suffixed @suffix_written ˢᵗ </>",
            Rule::S4,
        ),
        (
            "<TemporalName> @written_order md @day 1 @day_suffix_written ˢᵗ @month 5 </>",
            Rule::N9,
        ),
    ] {
        let wire: quark::Node = rendering.parse().unwrap();
        let structure = from_quark(&wire, Strictness::Strict).unwrap();
        assert_eq!(
            check_in(&structure, Locale::get("en").unwrap(), &BACKWARD_ERAS),
            Ok(())
        );
        let violations =
            check_in(&structure, Locale::get("fr").unwrap(), &BACKWARD_ERAS).unwrap_err();
        let codes: Vec<_> = violations.iter().map(|violation| violation.code).collect();
        assert_eq!(codes, [code], "{rendering}");
    }
}

#[test]
fn dutch_raised_ordinal_suffixes_keep_their_written_spelling() {
    for rendering in [
        "<SequencePosition> @value 2 @construction plain @written_form arabic_suffixed @suffix_written ᵉ </>",
        "<TemporalName> @written_order md @day 2 @day_suffix_written ᵉ @month 5 </>",
        "<SequencePosition> @value 2 @construction plain @written_form arabic_suffixed @suffix_written ᴱ </>",
        "<TemporalName> @written_order md @day 2 @day_suffix_written ᴱ @month 5 </>",
    ] {
        let wire: quark::Node = rendering.parse().unwrap();
        let structure = from_quark(&wire, Strictness::Strict).unwrap();
        assert_eq!(
            check_in(&structure, Locale::get("nl").unwrap(), &BACKWARD_ERAS),
            Ok(())
        );
        assert_eq!(to_quark(&structure), wire, "{rendering}");
    }
}

#[test]
fn undated_month_intervals_accept_every_month_pair() {
    for from in 1..=12 {
        for to in 1..=12 {
            let rendering = format!(
                "<Interval> @from <TemporalName> @month {from} </> @to <TemporalName> @month {to} </> </>"
            );
            let wire: quark::Node = rendering.parse().unwrap();
            assert_eq!(typed_codes(&wire), Some(BTreeSet::new()), "{rendering}");
        }
    }
}

#[test]
fn the_checker_refuses_every_generated_mutation() {
    let mut seeds: Vec<quark::Node> = corpora().into_iter().map(|(_, node)| node).collect();
    seeds.extend(
        cases()
            .into_iter()
            .filter(|case| case.kind == "valid")
            .map(|case| case.rendering.parse().unwrap()),
    );
    seeds.retain(|seed| typed_codes(seed).is_some_and(|codes| codes.is_empty()));
    let mut donors = Donors::default();
    for seed in &seeds {
        donors.add(seed);
    }
    // Per code: mutations, unmarshalled, refused under the code.
    let mut tallies: BTreeMap<Rule, [usize; 3]> = BTreeMap::new();
    let mut misses = Vec::new();
    let mut seen = BTreeSet::new();
    for seed in &seeds {
        for mutation in mutations(seed, &donors, Locale::get("en").unwrap()) {
            if !seen.insert((mutation.code, mutation.wire.to_string())) {
                continue;
            }
            let tally = tallies.entry(mutation.code).or_default();
            tally[0] += 1;
            let Some(codes) = typed_codes(&mutation.wire) else {
                tally[1] += 1;
                continue;
            };
            if codes.contains(&mutation.code) {
                tally[2] += 1;
            } else {
                misses.push(format!(
                    "{} ({}): {}",
                    mutation.code, mutation.operator, mutation.wire
                ));
            }
        }
    }
    eprintln!("code\tmutations\tunmarshalled\trefused");
    for (code, [total, unmarshalled, refused]) in &tallies {
        eprintln!("{code}\t{total}\t{unmarshalled}\t{refused}");
    }
    assert!(tallies.values().map(|tally| tally[2]).sum::<usize>() > 500);
    assert!(misses.is_empty(), "{misses:#?}");
}

#[test]
fn a_locale_licenses_the_ordinal_suffixes_it_writes() {
    for (tag, rendering) in [
        (
            "fr",
            "<SequencePosition> @value 2 @construction plain @written_form arabic_suffixed @suffix_written e </>",
        ),
        (
            "fr",
            "<SequencePosition> @value 1 @construction plain @written_form arabic_suffixed @suffix_written er ~gender masculine ~agreement_provenance written_evidence </>",
        ),
    ] {
        for wire in nodes(rendering) {
            let node = from_quark(&wire, Strictness::Strict)
                .unwrap_or_else(|error| panic!("{rendering}: {error:?}"));
            assert_eq!(
                check_in(&node, Locale::get(tag).unwrap(), &BACKWARD_ERAS),
                Ok(()),
                "{tag}: {rendering}"
            );
            let codes: Vec<Rule> = check_in(&node, Locale::get("en").unwrap(), &BACKWARD_ERAS)
                .err()
                .unwrap_or_default()
                .iter()
                .map(|violation| violation.code)
                .collect();
            assert!(codes.contains(&Rule::S4), "en: {rendering}: {codes:?}");
        }
    }
}
