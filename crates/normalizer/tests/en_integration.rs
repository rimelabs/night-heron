//! Curated English end-to-end integration tests against the English WFST
//! grammar and optional ONNX span scorer release bundles.
//!
//! Marked `#[ignore]` so offline `cargo test` runs without external release
//! artifacts. Point `NIGHT_HERON_EN_GRAMMAR_DIR` (and, with `--features scorer`,
//! `NIGHT_HERON_EN_SCORER_DIR`) at the unpacked English release directories and
//! run:
//!
//! ```text
//! NIGHT_HERON_EN_GRAMMAR_DIR=/path/to/en \
//! NIGHT_HERON_EN_SCORER_DIR=/path/to/en/scorer \
//!   cargo test -p night-heron-normalizer --features scorer --test en_integration -- --ignored
//! ```

use std::path::PathBuf;
use std::sync::Arc;

use night_heron_normalizer::directive::WrittenSpans;
use night_heron_normalizer::structure::MinorUnitReading;
use night_heron_normalizer::structure::envelope::{
    AnalysisStatus, CandidateTier, CodepointRange, DecisionStatus, Outcome, SentenceAnalysis,
};
use night_heron_normalizer::structure::marshal::{Strictness, from_quark};
use night_heron_normalizer::structure::node::{CoreKind, Node};
use night_heron_normalizer::{Grammar, LocaleTables, UnicodeFold, Verbalizer};

fn grammar_dir() -> PathBuf {
    PathBuf::from(
        std::env::var("NIGHT_HERON_EN_GRAMMAR_DIR")
            .expect("set NIGHT_HERON_EN_GRAMMAR_DIR to the unpacked en/ directory"),
    )
}

#[cfg(feature = "scorer")]
fn scorer_dir() -> PathBuf {
    PathBuf::from(
        std::env::var("NIGHT_HERON_EN_SCORER_DIR")
            .expect("set NIGHT_HERON_EN_SCORER_DIR to the unpacked en/scorer/ directory"),
    )
}

fn node_contains_kind(node: &Node, target: CoreKind) -> bool {
    node.kind() == Some(target)
        || node
            .children()
            .into_iter()
            .any(|child| node_contains_kind(child, target))
}

fn analysis_contains_kind(analysis: &SentenceAnalysis, target: CoreKind) -> bool {
    analysis.spans.iter().any(|span| {
        span.chosen()
            .is_some_and(|candidate| node_contains_kind(&candidate.node, target))
    })
}

fn assert_cleanly_spoken(sentence: &str, analysis: &SentenceAnalysis, text: &str) {
    assert_eq!(
        analysis.status,
        AnalysisStatus::Ok,
        "{sentence}: status {:?}, diagnostics {:?}",
        analysis.status,
        analysis.diagnostics
    );
    assert!(!text.trim().is_empty(), "{sentence}: empty spoken output");
    for span in &analysis.spans {
        assert!(
            matches!(&span.outcome, Outcome::Spoken { words } if !words.is_empty()),
            "{sentence}: span {:?} did not speak cleanly: {:?}",
            span.text(&analysis.input),
            span.outcome
        );
    }
}

#[test]
#[ignore = "requires NIGHT_HERON_EN_GRAMMAR_DIR pointing at unpacked English grammar assets"]
fn english_grammar_open_dir_fingerprint_and_core_types() {
    let dir = grammar_dir();
    let grammar = Grammar::open_dir(&dir, "en").expect("open English grammar dir");
    assert!(
        grammar.load_warnings().is_empty(),
        "unexpected table load warnings: {:?}",
        grammar.load_warnings()
    );
    let dir_fingerprint = grammar
        .fingerprint()
        .expect("Grammar::open_dir must attach a fingerprint");

    // Confirm TOCTOU-free disk open produces the exact same fingerprint as
    // loading from memory bytes.
    let tables_bytes = std::fs::read(dir.join("tables.tsv")).expect("tables.tsv");
    let verbalize_bytes = std::fs::read(dir.join("verbalize.far")).expect("verbalize.far");
    let classify_bytes = std::fs::read(dir.join("classify.far")).expect("classify.far");
    let tables = Arc::new(LocaleTables::from_bytes(&tables_bytes).expect("tables"));
    let verbalizer =
        Arc::new(Verbalizer::from_bytes(&verbalize_bytes, tables).expect("verbalizer"));
    let from_bytes = Grammar::from_bytes(&classify_bytes, verbalizer, "en").expect("from_bytes");
    assert_eq!(from_bytes.fingerprint(), Some(dir_fingerprint));

    let cases: &[(&str, &[CoreKind])] = &[
        // 1. Money & minor digits
        (
            "The ticket costs $14.50, and the tax is €3.05.",
            &[CoreKind::Quantity],
        ),
        // 2. Compound & rate units
        (
            "Average fuel economy reached 6.4 L/100 km at 90 km/h.",
            &[CoreKind::Quantity],
        ),
        // 3. Temperature & quantity chains
        (
            "The oven hit 375°F after 1h 45m, and the shelf is 5'4\" tall.",
            &[CoreKind::Quantity],
        ),
        // 4. Scientific power & approximation
        (
            "Allow ~250 mg at 10² Hz or 10−6 mol.",
            &[CoreKind::Quantity],
        ),
        // 5. Dates, eras & decades
        (
            "On May 21st, 2026, they compared 44 BC with the 1990s.",
            &[CoreKind::TemporalName],
        ),
        // 6. Clock intervals & UTC offset
        (
            "The briefing runs from 9:00am–10:30am UTC-05:00.",
            &[CoreKind::TemporalName],
        ),
        // 7. Telephone & postal identifier
        (
            "Call +1-555-019-2834 x402 or mail Cambridge, MA 02139.",
            &[CoreKind::Identifier],
        ),
        // 8. Email & URL
        (
            "Email support@example.com or visit https://example.org:8080/v2.",
            &[CoreKind::Identifier],
        ),
        // 9. Ordinal, chapter & regnal
        (
            "Read Chapter 3 on King Henry VIII's 2nd decree.",
            &[CoreKind::HeadedNumber, CoreKind::SequencePosition],
        ),
        // 10. Semver, section & IPv4
        (
            "Upgrade to v2.4.1 before Section 3.1.12 on 192.168.0.1.",
            &[CoreKind::IndexVector],
        ),
        // 11. Vitals & win-loss record
        (
            "Her blood pressure was 120/80, and the team finished 14-3.",
            &[CoreKind::DistributivePair],
        ),
        // 12. Ranges & dimensions
        (
            "Expect $50–$75M over 2023-24 for 2x4 ft boards.",
            &[CoreKind::Interval, CoreKind::DistributivePair],
        ),
        // 13. Address & titled name
        (
            "Dr. Evelyn Park lives at 420 E. 8th St., Apt. 4B.",
            &[CoreKind::Address],
        ),
        // 14. Legal citation & arithmetic expression
        (
            "See 42 U.S.C. § 1983 and verify 12-5=7.",
            &[CoreKind::Identifier, CoreKind::Quantity],
        ),
    ];

    for (sentence, expected_kinds) in cases {
        let normalized = grammar
            .normalize(sentence)
            .unwrap_or_else(|error| panic!("{sentence}: {error}"));
        assert_cleanly_spoken(sentence, &normalized.analysis, &normalized.text);
        for &kind in *expected_kinds {
            assert!(
                analysis_contains_kind(&normalized.analysis, kind),
                "{sentence}: expected a span containing {kind:?}; spoken {:?}; spans: {:?}",
                normalized.text,
                normalized
                    .analysis
                    .spans
                    .iter()
                    .map(|s| (
                        s.text(&normalized.analysis.input),
                        s.chosen().map(|c| c.node.type_name())
                    ))
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
#[ignore = "requires NIGHT_HERON_EN_GRAMMAR_DIR pointing at unpacked English grammar assets"]
fn english_currency_minor_digits_invariants() {
    let grammar = Grammar::open_dir(grammar_dir(), "en").expect("open English grammar dir");
    let catalogues = grammar.catalogues();
    assert_eq!(
        catalogues.class_of("unit_catalogue", "curr-usd"),
        Some("currency")
    );
    assert_eq!(
        catalogues.attribute("unit_catalogue", "curr-usd", "minor_digits"),
        Some("2")
    );

    let parse = |wire: &str| {
        from_quark(&wire.parse().expect("quark node"), Strictness::Strict).expect("valid structure")
    };
    assert_eq!(
        grammar.minor_unit_reading(&parse(
            "<Quantity> @unit curr-usd @integer 14 @decimal_tail 50 </>"
        )),
        Some(MinorUnitReading::MinorUnit)
    );
    assert_eq!(
        grammar.minor_unit_reading(&parse(
            "<Quantity> @unit curr-usd @integer 3 @decimal_tail 456 </>"
        )),
        Some(MinorUnitReading::DecimalAmount)
    );
    assert_eq!(
        grammar.minor_unit_reading(&parse(
            "<Quantity> @unit curr-jpy @integer 3 @decimal_tail 5 </>"
        )),
        Some(MinorUnitReading::DecimalAmount)
    );
    assert_eq!(
        grammar.minor_unit_reading(&parse(
            "<Quantity> @unit curr-kwd @integer 3 @decimal_tail 125 </>"
        )),
        Some(MinorUnitReading::MinorUnit)
    );
    assert_eq!(
        grammar.minor_unit_reading(&parse(
            "<Quantity> @unit curr-kwd @integer 3 @decimal_tail 1250 </>"
        )),
        Some(MinorUnitReading::DecimalAmount)
    );
    assert_eq!(
        grammar.minor_unit_reading(&parse("<Quantity> @integer 3 </>")),
        None
    );
}

#[test]
#[ignore = "requires NIGHT_HERON_EN_GRAMMAR_DIR pointing at unpacked English grammar assets"]
fn english_unicode_fold_and_normalize_end_to_end() {
    let grammar = Grammar::open_dir(grammar_dir(), "en").expect("open English grammar dir");
    // 15. End-to-end UnicodeFold + Grammar::normalize
    let raw = "“Café” scored ２０２６…ﬁne at 50%.";
    let folded = UnicodeFold::default().fold(raw);
    assert!(folded.contains("Café"));
    assert!(folded.contains("2026...fine"));
    assert!(folded.contains("50%"));

    let normalized = grammar.normalize(&folded).expect("normalize folded text");
    assert_cleanly_spoken(&folded, &normalized.analysis, &normalized.text);
    assert!(analysis_contains_kind(
        &normalized.analysis,
        CoreKind::Quantity
    ));
}

#[test]
#[ignore = "requires NIGHT_HERON_EN_GRAMMAR_DIR pointing at unpacked English grammar assets"]
fn english_spell_and_written_spans_invariants() {
    let grammar = Grammar::open_dir(grammar_dir(), "en").expect("open English grammar dir");

    // 16. spell() directive bypasses classifier and preserves glued clitics
    let sentence = "Room 12 uses spell(NASA)'s code spell(12345).";
    let normalized = grammar.normalize(sentence).expect("normalize directives");
    assert_cleanly_spoken(sentence, &normalized.analysis, &normalized.text);

    let directives: Vec<_> = normalized
        .analysis
        .spans
        .iter()
        .filter(|span| {
            span.candidates
                .first()
                .is_some_and(|c| c.source.tier == CandidateTier::Directive)
        })
        .collect();
    assert_eq!(directives.len(), 2, "expected two spell() directive spans");
    for span in directives {
        assert_eq!(span.candidates.len(), 1);
        assert_eq!(span.decision.status, DecisionStatus::Uncontested);
        assert!(span.candidates[0].model_score.is_none());
    }
    assert!(
        normalized.text.contains("N-A-S-A's"),
        "expected possessive clitic glued to spell(NASA): {:?}",
        normalized.text
    );

    // WrittenSpans splits adjacent tokens so May[5] is never combined into a date.
    let marked = "May[5]";
    let written = WrittenSpans::new(
        marked,
        vec![CodepointRange::new(3, 4), CodepointRange::new(5, 6)],
    )
    .expect("valid written spans");
    let normalized = grammar
        .normalize_written(marked, &written)
        .expect("normalize written spans");
    assert_cleanly_spoken(marked, &normalized.analysis, &normalized.text);
    assert!(!analysis_contains_kind(
        &normalized.analysis,
        CoreKind::TemporalName
    ));
    assert!(
        normalized.text.contains('[') && normalized.text.contains(']'),
        "written brackets must be preserved: {:?}",
        normalized.text
    );
}

#[cfg(feature = "scorer")]
#[test]
#[ignore = "requires NIGHT_HERON_EN_GRAMMAR_DIR and NIGHT_HERON_EN_SCORER_DIR"]
fn english_onnx_scorer_pairing_and_disambiguation_pairs() {
    use night_heron_normalizer::scorer::onnx::{
        LoadOptions, OnnxScorer, UnspeakableGlyphs, check_pairing,
    };
    use night_heron_normalizer::structure::envelope::Decider;

    let g_dir = grammar_dir();
    let s_dir = scorer_dir();
    let grammar = Grammar::open_dir(&g_dir, "en").expect("open English grammar");
    let fingerprint = *grammar
        .fingerprint()
        .expect("disk-opened grammar carries a fingerprint");

    let contract = check_pairing(&s_dir, &fingerprint).expect("scorer paired with grammar");
    assert_eq!(contract.far_fingerprint, fingerprint.to_string());

    let glyphs = UnspeakableGlyphs::from_bytes(
        &std::fs::read(g_dir.join("unspeakable_glyphs.txt")).expect("read unspeakable_glyphs.txt"),
    )
    .expect("parse unspeakable_glyphs.txt");
    let scorer = OnnxScorer::load(&s_dir, &fingerprint, glyphs, LoadOptions::default())
        .expect("load English OnnxScorer on CPU");
    let scored_grammar = grammar.with_scorer(Box::new(scorer));

    let run = |sentence: &str| {
        let out = scored_grammar
            .normalize(sentence)
            .unwrap_or_else(|error| panic!("{sentence}: {error}"));
        assert!(
            out.scorer_failures.is_empty(),
            "{sentence}: scorer failures {:?}",
            out.scorer_failures
        );
        assert_cleanly_spoken(sentence, &out.analysis, &out.text);
        out
    };

    let mut saw_model_decision = false;
    let mut record_model = |analysis: &SentenceAnalysis| {
        if analysis
            .spans
            .iter()
            .any(|span| matches!(span.decision.decider, Decider::Model { .. }))
        {
            saw_model_decision = true;
        }
    };

    // Pair 1 (17): Date vs Fraction ("3/4")
    let date_out = run("The clinic reopens on 3/4 after holidays.");
    let frac_out = run("Add 3/4 cup of warm milk.");
    record_model(&date_out.analysis);
    record_model(&frac_out.analysis);
    assert!(
        analysis_contains_kind(&date_out.analysis, CoreKind::TemporalName),
        "expected date reading for 3/4: {:?}",
        date_out.text
    );
    assert!(
        analysis_contains_kind(&frac_out.analysis, CoreKind::Quantity),
        "expected fraction reading for 3/4: {:?}",
        frac_out.text
    );

    // Pair 2 (18): Year vs Count ("1984")
    let year_out = run("She graduated in 1984 with honors.");
    let count_out = run("The warehouse stocks 1984 replacement parts.");
    record_model(&year_out.analysis);
    record_model(&count_out.analysis);
    assert!(
        analysis_contains_kind(&year_out.analysis, CoreKind::TemporalName),
        "expected year reading for 1984: {:?}",
        year_out.text
    );
    assert!(
        analysis_contains_kind(&count_out.analysis, CoreKind::Quantity),
        "expected quantity reading for 1984: {:?}",
        count_out.text
    );

    // Pair 3 (19a): Title vs Street Drive ("Dr.")
    let doctor_out = run("Dr. Patel spoke at the seminar.");
    let drive_out = run("They moved to 18 Oak Dr. yesterday.");
    record_model(&doctor_out.analysis);
    record_model(&drive_out.analysis);
    assert_ne!(
        doctor_out.text.to_lowercase().contains("doctor"),
        drive_out.text.to_lowercase().contains("doctor"),
        "expected Dr. to disambiguate between doctor ({:?}) and drive ({:?})",
        doctor_out.text,
        drive_out.text
    );

    // Pair 4 (19b): Saint vs Street ("St.")
    let saint_out = run("St. Jude Hospital opened a new wing.");
    let street_out = run("Turn left on 8th St. at the light.");
    record_model(&saint_out.analysis);
    record_model(&street_out.analysis);
    assert_ne!(
        saint_out.text.to_lowercase().contains("saint"),
        street_out.text.to_lowercase().contains("saint"),
        "expected St. to disambiguate between saint ({:?}) and street ({:?})",
        saint_out.text,
        street_out.text
    );

    // Pair 5 (20): Score vs Clock Time ("21-17" and "10:15")
    let score_time_out = run("The final score was 21-17 after a 10:15 marathon finish.");
    record_model(&score_time_out.analysis);
    assert!(
        analysis_contains_kind(&score_time_out.analysis, CoreKind::DistributivePair),
        "expected score reading for 21-17: {:?}",
        score_time_out.text
    );
    assert!(
        analysis_contains_kind(&score_time_out.analysis, CoreKind::TemporalName),
        "expected time reading for 10:15: {:?}",
        score_time_out.text
    );

    assert!(
        saw_model_decision,
        "expected the ONNX scorer to render at least one Decider::Model judgement"
    );
}
