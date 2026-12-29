use super::linearize::one_word;
use super::outcome::span_tokens;
use super::*;
use crate::letters::LetterStyle;
use crate::scorer::{Deferral, ModelJudgement, Scored, Scorer, SpanContext, grammar_weight_scores};
use crate::testing::toy_grammar::{FAKE_TABLES, fake_grammar, fake_grammar_with};
use night_heron_structure::catalogue::Catalogues;
use night_heron_structure::envelope::Candidate;

/// A model that always picks the last candidate of a contested span.
struct OverridingModel;

impl Scorer for OverridingModel {
    fn score(&self, context: SpanContext<'_>, candidates: &[Candidate]) -> Vec<f64> {
        self.judge(context, candidates).scores
    }

    fn judge(&self, _context: SpanContext<'_>, candidates: &[Candidate]) -> Scored {
        if candidates.len() < 2 {
            return Scored {
                scores: grammar_weight_scores(candidates),
                model: None,
                failure: None,
            };
        }
        let target = candidates.len() - 1;
        Scored {
            scores: (0..candidates.len())
                .map(|index| if index == target { 1.0 } else { 0.0 })
                .collect(),
            model: Some(ModelJudgement {
                version: "fake-model".to_string(),
                probabilities: vec![Some(0.9); candidates.len()],
                accepted: Some(target),
                probability: 0.9,
                deferral: None,
            }),
            failure: None,
        }
    }

    fn name(&self) -> &str {
        "fake-model"
    }
}

/// A model that always defers (below tau): grammar scores stand.
struct DeferringModel;

impl Scorer for DeferringModel {
    fn score(&self, context: SpanContext<'_>, candidates: &[Candidate]) -> Vec<f64> {
        self.judge(context, candidates).scores
    }

    fn judge(&self, _context: SpanContext<'_>, candidates: &[Candidate]) -> Scored {
        Scored {
            scores: grammar_weight_scores(candidates),
            model: Some(ModelJudgement {
                version: "fake-model".to_string(),
                probabilities: vec![Some(0.4); candidates.len()],
                accepted: None,
                probability: 0.4,
                deferral: Some(Deferral::BelowTau),
            }),
            failure: None,
        }
    }

    fn name(&self) -> &str {
        "fake-model"
    }
}

#[test]
fn model_scorer_overrides_and_grammar_respeak_restores() {
    let grammar = fake_grammar();
    let sentence = "Café seats 48."; // T04: Quantity chosen, Identifier rival
    let baseline = grammar.normalize(sentence).expect("baseline");
    assert!(matches!(
        baseline.analysis.spans[0].decision.decider,
        Decider::GrammarDefault
    ));

    let mut timings = crate::classify::Timings::default();
    let scored =
        normalize_timed_with_scorer(&grammar, sentence, &mut timings, Some(&OverridingModel))
            .expect("model-scored normalize");
    assert_ne!(scored.text, baseline.text, "the override must be audible");
    let span = &scored.analysis.spans[0];
    assert!(matches!(
      span.decision.decider,
      Decider::Model { ref version, probability }
        if version == "fake-model" && probability == 0.9
    ));
    assert!(
        span.candidates
            .iter()
            .all(|candidate| candidate.model_score == Some(0.9))
    );
    assert_eq!(
        scored.analysis.provenance.model_version.as_deref(),
        Some("fake-model")
    );

    // The grammar respeak restores the baseline text exactly, counts
    // the override, and leaves the model-scored analysis untouched.
    let respoken = grammar_choice_respoken(&grammar, &scored.analysis, &mut timings).unwrap();
    assert_eq!(respoken.text, baseline.text);
    assert_eq!(respoken.overridden_spans, 1);
    // The whole decision is the grammar's, margin and nearest rival
    // included, not the model's left behind.
    assert_eq!(
        respoken.analysis.spans[0].decision,
        baseline.analysis.spans[0].decision
    );
    assert_ne!(
        scored.analysis.spans[0].decision.nearest_rival,
        baseline.analysis.spans[0].decision.nearest_rival
    );
}

/// The grammar respeak never refuses: a grammar choice it cannot speak
/// keeps its written form, recorded as shipped whatever the grammar's
/// fallback policy.
#[test]
fn the_grammar_respeak_ships_the_written_form_it_cannot_speak() {
    let mut grammar = fake_grammar();
    grammar.config.fallback = FallbackPolicy::RefuseSentence;
    let sentence = "Café seats 48.";
    let mut timings = crate::classify::Timings::default();
    let mut scored =
        normalize_timed_with_scorer(&grammar, sentence, &mut timings, Some(&OverridingModel))
            .expect("model-scored normalize");
    let span = &mut scored.analysis.spans[0];
    let scores = grammar_weight_scores(&span.candidates);
    let grammar_choice = crate::scorer::choose(&span.candidates, &scores).expect("a choice");
    span.candidates[grammar_choice].node = night_heron_structure::marshal::from_quark(
        &"<Quantity> @integer x </>".parse().expect("a structure"),
        night_heron_structure::marshal::Strictness::Lenient,
    )
    .expect("a node");
    let respoken = grammar_choice_respoken(&grammar, &scored.analysis, &mut timings).unwrap();
    assert!(matches!(
        respoken.analysis.spans[0].outcome,
        Outcome::Unverbalizable {
            policy_applied: FallbackPolicy::ShipWrittenForm,
            ..
        }
    ));
    assert!(respoken.text.contains("48"), "{}", respoken.text);
}

#[test]
fn a_sentence_without_analysis_follows_the_fallback_policy() {
    // A NUL byte is Unsupported, an all-space sentence NoPath: neither has
    // tokens, so the written form ships rather than nothing.
    let grammar = fake_grammar();
    for (sentence, status) in [
        ("a\0b", AnalysisStatus::Unsupported),
        ("   ", AnalysisStatus::NoPath),
    ] {
        let normalized = grammar.normalize(sentence).unwrap();
        assert_eq!(normalized.analysis.status, status);
        assert_eq!(normalized.text, sentence);
    }
    let mut refusing = fake_grammar();
    refusing.config.fallback = FallbackPolicy::RefuseSentence;
    assert_eq!(
        refusing.normalize("a\0b"),
        Err(Error::SentenceNotAnalyzed {
            status: AnalysisStatus::Unsupported
        })
    );
}

#[test]
fn the_pieces_concatenate_to_the_spoken_sentence() {
    let grammar = fake_grammar();
    for sentence in ["Café seats 48.", "Café seats.", "a\0b", "   "] {
        let normalized = grammar.normalize(sentence).unwrap();
        let pieces = normalized.pieces();
        let text: String = pieces.iter().map(|piece| piece.text.as_str()).collect();
        assert_eq!(text, normalized.text, "{sentence:?}");
    }
    // "48" is code points 11..13, spoken as one piece over them.
    let pieces = grammar.normalize("Café seats 48.").unwrap().pieces();
    assert!(pieces.contains(&SpokenPiece {
        text: "forty-eight".to_string(),
        range: Some(CodepointRange::new(11, 13)),
    }));
    // A sentence with nothing analyzed is one piece over all of it.
    assert_eq!(
        grammar.normalize("a\0b").unwrap().pieces(),
        [SpokenPiece {
            text: "a\0b".to_string(),
            range: Some(CodepointRange::new(0, 3)),
        }]
    );
}

#[test]
fn a_span_that_ends_the_sentence_with_its_dot_ends_it_with_a_full_stop() {
    // `Café seats 48.` with the dot read inside the span, as `Maple Ave.`
    // reads its abbreviation's.
    let normalized = fake_grammar().normalize("Café seats 48.").unwrap();
    let mut analysis = normalized.analysis.clone();
    analysis.tokens.pop();
    let Some(SentenceToken::Span { range, .. }) = analysis.tokens.last_mut() else {
        panic!("{:?}", analysis.tokens);
    };
    range.end += 1;
    analysis.spans[0].range.end += 1;
    let english = crate::testing::toy_grammar::tables("");
    let spoken = |analysis: &SentenceAnalysis| linearize(analysis, Linearization::of(&english));
    assert_eq!(spoken(&analysis), "Café seats forty-eight.");
    // Words that already end with it, or a sentence that goes on, add none.
    let mut said = analysis.clone();
    if let Outcome::Spoken { words } = &mut said.spans[0].outcome {
        words.last_mut().unwrap().text.push('.');
    }
    assert_eq!(spoken(&said), "Café seats forty-eight.");
    let mut goes_on = analysis.clone();
    goes_on.input.push_str(" Then");
    assert_eq!(spoken(&goes_on), "Café seats forty-eight");
}

#[test]
fn a_region_read_as_written_is_written_with_its_last_mark() {
    // `Café seats 48` with its span re-read over a written form, `after`
    // the text after it (no token of the sentence).
    let normalized = fake_grammar().normalize("Café seats 48.").unwrap();
    let english = crate::testing::toy_grammar::tables("");
    let unspaced = crate::testing::toy_grammar::tables("linearizer_table\tword_separator\tnone\n");
    let read_with =
        |catalogues: &Catalogues, written: &str, after: &str, quark: &str, said: &[&str]| {
            let mut analysis = normalized.analysis.clone();
            analysis.tokens.pop();
            analysis.input = format!("Café seats {written}{after}");
            let end = 11 + written.chars().count();
            let Some(SentenceToken::Span { range, .. }) = analysis.tokens.last_mut() else {
                panic!("{:?}", analysis.tokens);
            };
            range.end = end;
            let span = &mut analysis.spans[0];
            span.range.end = end;
            let chosen = span.decision.chosen.unwrap();
            span.candidates[chosen].node = night_heron_structure::marshal::from_quark(
                &quark.parse().unwrap(),
                night_heron_structure::marshal::Strictness::Strict,
            )
            .unwrap();
            span.outcome = Outcome::Spoken {
                words: said
                    .iter()
                    .map(|word| SpokenWord {
                        text: word.to_string(),
                        source_token: 2,
                        pause_after: PauseHint::None,
                    })
                    .collect(),
            };
            linearize(&analysis, Linearization::of(catalogues))
        };
    let read = |written: &str, after: &str, quark: &str, said: &[&str]| {
        read_with(&english, written, after, quark, said)
    };
    let text = |words: &str| format!("<Text> @words {words} </>");
    let symbol = |mark: &str| format!("<Text> @symbol {mark} </>");
    let sequence = |items: &[String]| {
        let items: Vec<String> = items.iter().map(|item| format!("@item {item}")).collect();
        format!("<Sequence> {} </>", items.join(" "))
    };
    let p = sequence(&[text("p"), symbol(".")]);
    // Before a space and a letter, or at the end, the last mark is written.
    assert_eq!(read("p.", " pyromelana", &p, &["p"]), "Café seats p.");
    assert_eq!(read("p.", " Then", &p, &["p"]), "Café seats p.");
    assert_eq!(read("p.", " (4 pts.)", &p, &["p"]), "Café seats p.");
    assert_eq!(read("p.", "\u{201d}", &p, &["p"]), "Café seats p.");
    // Glued to a mark the text goes on after (`Inc.,`), it stays silent.
    assert_eq!(read("p.", ", Army", &p, &["p"]), "Café seats p");
    // Before a number, or after several letters, it stays silent.
    assert_eq!(read("p.", " 830", &p, &["p"]), "Café seats p");
    assert_eq!(
        read(
            "U.S.",
            " citizens",
            &sequence(&[text("U"), symbol("."), text("S"), symbol(".")]),
            &["U", "S"]
        ),
        "Café seats U S"
    );
    // A reading that says anything else says the words alone.
    assert_eq!(read("p.", " Then", &p, &["page"]), "Café seats page");
    // A language written without spaces writes the mark as well, but one whose
    // sentences end with another full stop (ja `。`) leaves it silent.
    assert_eq!(
        read_with(&unspaced, "p.", " Then", &p, &["p"]),
        "Café seats p."
    );
    let japanese = crate::testing::toy_grammar::tables("mark_sound_table\t\u{2424}\t。\n");
    assert_eq!(
        read_with(&japanese, "p.", " Then", &p, &["p"]),
        "Café seats p"
    );
}

#[test]
fn a_span_that_ends_the_text_with_a_sentence_mark_ends_it_with_that_mark() {
    // The fake grammar's one region, over `text` from its twelfth code
    // point to its end, read `said`.
    let ended = |text: &str, said: &str| {
        let normalized = fake_grammar().normalize("Café seats 48.").unwrap();
        let mut analysis = normalized.analysis.clone();
        analysis.tokens.pop();
        analysis.input = text.to_string();
        let end = text.chars().count();
        let Some(SentenceToken::Span { range, .. }) = analysis.tokens.last_mut() else {
            panic!("{:?}", analysis.tokens);
        };
        *range = CodepointRange::new(11, end);
        analysis.spans[0].range = *range;
        if let Outcome::Spoken { words } = &mut analysis.spans[0].outcome {
            words.last_mut().unwrap().text = said.to_string();
        }
        analysis
    };
    let tables = crate::testing::toy_grammar::tables("");
    let spoken = |analysis: &SentenceAnalysis| linearize(analysis, Linearization::of(&tables));
    // en `Acme Inc.` at the end of the text; de `usw.`; ja `。` and `？`,
    // which the marks table writes as themselves.
    let inc = ended("Café seats Inc.", "incorporated");
    assert_eq!(spoken(&inc), "Café seats incorporated.");
    let usw = ended("Café seats usw.", "und so weiter");
    assert_eq!(spoken(&usw), "Café seats und so weiter.");
    let ja = ended("Café seats 株式会社。", "かぶしきがいしゃ");
    assert!(spoken(&ja).ends_with("かぶしきがいしゃ。"));
    let asked = ended("Café seats 48？", "forty-eight");
    assert_eq!(spoken(&asked), "Café seats forty-eight？");
    // Whatever quotation mark or bracket trails, the text ends.
    for trailing in ["”", "'", "’", "“", "]"] {
        let mut quoted = ended("Café seats Inc.", "incorporated");
        quoted.input.push_str(trailing);
        assert_eq!(spoken(&quoted), "Café seats incorporated.", "{trailing}");
    }
    // Inside the text the mark stays the span's (`Mr. Smith`); a mark that
    // ends no sentence is never written again (`5%` "five percent").
    let mut inside = ended("Café seats Mr.", "mister");
    inside.input.push_str(" Smith");
    assert_eq!(spoken(&inside), "Café seats mister");
    let percent = ended("Café seats 5%", "five percent");
    assert_eq!(spoken(&percent), "Café seats five percent");
    // Where the language ends its sentences with another full stop (ja `。`),
    // the abbreviation's own is not the sentence's; a question mark is.
    let japanese = crate::testing::toy_grammar::tables("mark_sound_table\t\u{2424}\t。\n");
    let spoken = |analysis: &SentenceAnalysis| linearize(analysis, Linearization::of(&japanese));
    assert_eq!(spoken(&inc), "Café seats incorporated");
    assert!(spoken(&ja).ends_with("かぶしきがいしゃ。"));
    assert_eq!(spoken(&asked), "Café seats forty-eight？");
}

#[test]
fn an_unspaced_grammar_joins_its_words_but_those_of_a_spaced_script() {
    let tables = [
        crate::testing::toy_grammar::FAKE_TABLES,
        b"linearizer_table\tword_separator\tnone\n",
    ]
    .concat();
    let grammar = crate::testing::toy_grammar::fake_grammar_with_tables(&tables);
    // "Café" ends with a letter of a script written with spaces, so it
    // keeps its space before "seats", as two ASCII words do.
    let normalized = grammar.normalize("Café seats 48.").unwrap();
    assert_eq!(normalized.text, "Café seats forty-eight.");
    let text: String = normalized
        .pieces()
        .iter()
        .map(|piece| piece.text.as_str())
        .collect();
    assert_eq!(text, normalized.text);
    assert_eq!(
        fake_grammar().normalize("Café seats 48.").unwrap().text,
        "Café seats forty-eight."
    );
    assert_eq!(
        fake_grammar()
            .normalize("Café said \"hi\" 48.")
            .unwrap()
            .text,
        "Café said \"hi\" forty-eight."
    );
    // A mark glued to the word before it and spaced after closes, paired
    // or not.
    assert_eq!(
        fake_grammar().normalize("Café said hi\" 48.").unwrap().text,
        "Café said hi\" forty-eight."
    );

    let tables = crate::testing::toy_grammar::tables("");
    let unspaced = Linearization {
        word_separator: WordSeparator::None,
        meridiem_once: MeridiemOnce::Last,
        mark_sounds: &tables,
        silent_marks: None,
        compound_marks: None,
        written_compound_marks: None,
        pause_mark: None,
        possessive_suffix: None,
        elided_prefixes: None,
        apostrophes: "",
        row_numbers: None,
        meridiem_unsaid: None,
        number_format: crate::number_format::NumberFormat {
            decimal: '.',
            group: crate::number_format::Group::Glued(','),
            primary: 3,
            secondary: 3,
        },
        between_digit_marks: None,
        unspoken_reading: None,
        backward_eras: "",
    };
    assert_eq!(
        unspaced.join(["にじゅうじ", "から", "ろくじ"]),
        "にじゅうじからろくじ"
    );
    assert_eq!(unspaced.join(["Office", "365", "の"]), "Office 365の");
    assert_eq!(unspaced.join(["Café", "Latte", "を"]), "Café Latteを");
    // A word that ends with a combining mark ends with the letter it marks.
    assert_eq!(unspaced.join(["Cafe\u{301}", "Latte"]), "Cafe\u{301} Latte");
    assert_eq!(unspaced.join(["café", "au", "lait"]), "café au lait");
    assert_eq!(unspaced.join(["東京", "Ａ"]), "東京Ａ");
    // Between pieces of the sentence, never a space its writing has not
    // (`(;^ω^)`, its `^` silent: "(;ω)"), and in a spaced grammar always one.
    assert_eq!(unspaced.separator("(;", "\u{3c9}", false, || false), "");
    assert_eq!(
        unspaced.separator("Caf\u{e9}", "seats", false, || false),
        ""
    );
    assert_eq!(
        unspaced.separator("Caf\u{e9}", "seats", true, || false),
        " "
    );
    assert_eq!(
        Linearization::of(&tables).separator("(;", "\u{3c9}", false, || false),
        " "
    );
    // The pieces of a word the reading cut join as the sentence writes it,
    // its letters outside ASCII too; letters said otherwise stay apart.
    for (written, words, said) in [
        ("@münchen.de", ["m", "ü", "nchen"], "münchen"),
        ("café au lait", ["café", "au", "lait"], "café au lait"),
        ("index.html", ["index", "H-T", "ml"], "index H-T ml"),
        ("x.JPTokyo", ["x", "J-P", "Tokyo"], "x J-P Tokyo"),
        ("ab a b", ["ab", "a", "b"], "ab a b"),
    ] {
        let cut = |before: &str, after: &str| one_word(written, before, after);
        assert_eq!(unspaced.join_pieces(words, written, cut), said);
    }
    let spaced = Linearization {
        word_separator: WordSeparator::Space,
        meridiem_once: MeridiemOnce::Last,
        mark_sounds: &tables,
        silent_marks: None,
        compound_marks: None,
        written_compound_marks: None,
        pause_mark: None,
        possessive_suffix: None,
        elided_prefixes: None,
        apostrophes: "",
        row_numbers: None,
        meridiem_unsaid: None,
        number_format: crate::number_format::NumberFormat {
            decimal: '.',
            group: crate::number_format::Group::Glued(','),
            primary: 3,
            secondary: 3,
        },
        between_digit_marks: None,
        unspoken_reading: None,
        backward_eras: "",
    };
    assert_eq!(
        spaced.join(["june", "third", ",", "sixty-six", "."]),
        "june third, sixty-six."
    );
    // A quotation mark keeps the spacing the region writes it with.
    assert_eq!(
        spaced.join_pieces(
            ["\"", "Hello", "\"", "she", "said", "\"", "hi", "\""],
            "\"Hello\" she said \" hi \"",
            |_, _| false
        ),
        "\"Hello\" she said \" hi \""
    );
    assert_eq!(unspaced.join(["plata,", "el", "、"]), "plata, el、");
    assert_eq!(unspaced.join(["\"", "F", "\"を"]), "\"F\"を");
}

#[test]
fn a_span_speaks_from_its_own_sentence_token() {
    // T04: the span is the third token ("Café", "seats", the span, ".").
    let normalized = fake_grammar().normalize("Café seats 48.").unwrap();
    let Outcome::Spoken { words } = &normalized.analysis.spans[0].outcome else {
        panic!("{:?}", normalized.analysis.spans[0].outcome);
    };
    assert!(words.iter().all(|word| word.source_token == 2), "{words:?}");
    // An analysis whose span no token names, or whose token names no span,
    // is malformed.
    let mut unnamed = normalized.analysis.clone();
    unnamed.tokens.remove(2);
    assert!(matches!(
        span_tokens(&unnamed),
        Err(Error::MalformedAnalysis(_))
    ));
    let mut dangling = normalized.analysis.clone();
    if let SentenceToken::Span { span_index, .. } = &mut dangling.tokens[2] {
        *span_index = 1;
    }
    assert!(matches!(
        span_tokens(&dangling),
        Err(Error::MalformedAnalysis(_))
    ));
}

/// A model that defers below its threshold leaves `3/4` to the grammar's
/// choice, the date, though the fraction infers less from the text.
#[test]
fn a_deferral_keeps_the_grammars_choice() {
    let grammar = fake_grammar();
    let (analysis, _) = crate::classify::classify_timed_with_scorer(
        &grammar,
        "3/4",
        &grammar.config().n_best,
        &mut crate::classify::Timings::default(),
        Some(&DeferringModel),
    )
    .expect("classified");
    let span = &analysis.spans[0];
    let chosen = span.decision.chosen.expect("a choice");
    assert_eq!(span.candidates[chosen].node.type_name(), "TemporalName");
    assert!(
        span.candidates
            .iter()
            .any(|candidate| candidate.node.type_name() == "Quantity")
    );
}

#[test]
fn deferring_model_changes_nothing() {
    let grammar = fake_grammar();
    let sentence = "Café seats 48.";
    let baseline = grammar.normalize(sentence).expect("baseline");
    let mut timings = crate::classify::Timings::default();
    let deferred =
        normalize_timed_with_scorer(&grammar, sentence, &mut timings, Some(&DeferringModel))
            .expect("deferred normalize");
    assert_eq!(deferred.text, baseline.text);
    // The deferral policy decided, keeping the grammar's choice; the
    // model's probabilities are still recorded.
    assert!(matches!(
        deferred.analysis.spans[0].decision.decider,
        Decider::DeferralPolicy {
            policy: DeferralPolicy::Model(Deferral::BelowTau)
        }
    ));
    assert!(
        deferred.analysis.spans[0]
            .candidates
            .iter()
            .all(|candidate| candidate.model_score == Some(0.4))
    );
    let respoken = grammar_choice_respoken(&grammar, &deferred.analysis, &mut timings).unwrap();
    assert_eq!(respoken.text, baseline.text);
    assert_eq!(respoken.overridden_spans, 0);
}

#[test]
fn speaking_an_analysis_is_the_second_half_of_normalize() {
    let grammar = fake_grammar();
    let mut timings = crate::classify::Timings::default();
    for sentence in ["Café seats 48.", "a\0b", "   "] {
        let analysis = grammar
            .analyze_timed_with_scorer(sentence, &mut timings, None)
            .unwrap();
        // Analysis decides; it speaks nothing.
        assert!(
            analysis
                .sentence
                .spans
                .iter()
                .all(|span| span.outcome == Outcome::Pending)
        );
        assert_eq!(
            grammar.speak_timed(analysis, &mut timings).unwrap(),
            grammar.normalize(sentence).unwrap()
        );
    }
}

#[test]
fn an_analysis_is_spoken_only_by_the_verbalizer_it_was_heard_through() {
    let grammar = fake_grammar();
    let mut timings = crate::classify::Timings::default();
    let analysis = grammar
        .analyze_timed_with_scorer("Café seats 48.", &mut timings, None)
        .unwrap();
    let other = VerbalizerFingerprint {
        tables: ArtifactDigest::of_bytes(b"T"),
        verbalizer: ArtifactDigest::of_bytes(b"V"),
    };
    let built_by = GrammarFingerprint {
        classifier: ArtifactDigest::of_bytes(b"C"),
        verbalizer: other,
    };

    // Heard through another verbalizer: refused, naming it.
    let mut foreign = analysis.clone();
    foreign.verbalizer = Some(other);
    let error = grammar.speak_timed(foreign, &mut timings).unwrap_err();
    assert_eq!(
        error,
        Error::UnpairedAnalysis {
            analysis: Some(other),
            verbalizer: None,
        }
    );
    assert!(error.to_string().contains(&other.to_string()), "{error}");

    // The same verbalizer archive with other tables is another verbalizer.
    let mut paired = fake_grammar();
    std::sync::Arc::get_mut(&mut paired.verbalizer)
        .unwrap()
        .fingerprint = Some(other);
    paired.fingerprint = Some(built_by);
    let retabled = VerbalizerFingerprint {
        tables: ArtifactDigest::of_bytes(b"T2"),
        ..other
    };
    let mut foreign = analysis.clone();
    foreign.verbalizer = Some(retabled);
    assert!(matches!(
        paired.speak_timed(foreign, &mut timings),
        Err(Error::UnpairedAnalysis { .. })
    ));
    assert!(matches!(
        paired.speak_timed(analysis, &mut timings),
        Err(Error::UnpairedAnalysis {
            analysis: None,
            verbalizer: Some(_)
        })
    ));

    // Its own analysis, and one by another classifier heard through the
    // same verbalizer, are spoken.
    let own = paired
        .analyze_timed_with_scorer("Café seats 48.", &mut timings, None)
        .unwrap();
    assert_eq!(own.grammar(), Some(built_by));
    let mut sibling = own.clone();
    sibling.classifier = Some(ArtifactDigest::of_bytes(b"C2"));
    assert!(paired.speak_timed(own, &mut timings).is_ok());
    assert!(paired.speak_timed(sibling, &mut timings).is_ok());

    // A classifier opened from a file with a verbalizer opened from bytes
    // speaks its own analysis.
    let mut half = fake_grammar();
    std::sync::Arc::get_mut(&mut half.verbalizer)
        .unwrap()
        .fingerprint = Some(other);
    let own = half
        .analyze_timed_with_scorer("Café seats 48.", &mut timings, None)
        .unwrap();
    assert_eq!(own.classifier, None);
    assert_eq!(own.verbalizer, Some(other));
    assert_eq!(own.grammar(), None);
    assert!(half.speak_timed(own, &mut timings).is_ok());
}

/// The tables refuse a malformed value of the linearizer or digit group
/// table, a missing number format or mark sound table, a missing or partial
/// digit group table
/// and a missing spell name table where they load, and read well-formed
/// ones.
#[test]
fn malformed_table_values_are_refused_where_the_tables_load() {
    let load = |rows: &[&str]| {
        let text = format!("# quark TABLES v1\n{}\n", rows.join("\n"));
        LocaleTables::from_bytes(text.as_bytes())
    };
    // The minimal tables' spell name rows and digit group rows, each by its
    // table.
    let minimal = std::str::from_utf8(crate::testing::toy_grammar::MINIMAL_TABLES)
        .unwrap()
        .lines()
        .skip(1);
    let row_of = |table: &str| {
        minimal
            .clone()
            .filter(|row| row.starts_with(&format!("{table}\t")))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (names, pairs, linearizer, sounds, placements) = (
        row_of("spell_name_table"),
        row_of("digit_group_table"),
        row_of("linearizer_table"),
        row_of("mark_sound_table"),
        row_of("mark_table"),
    );
    let domains = row_of("top_level_domain_table");
    let format = [
        linearizer.as_str(),
        sounds.as_str(),
        placements.as_str(),
        domains.as_str(),
    ]
    .join("\n");
    let (names, pairs, linearizer, format) = (
        names.as_str(),
        pairs.as_str(),
        linearizer.as_str(),
        format.as_str(),
    );
    for rows in [
        &[names, pairs, format, "linearizer_table\tgroup_size\t0"][..],
        &[names, pairs],
        &[names, pairs, linearizer],
        &[names, pairs, "linearizer_table\tnumbers_in_rows\tQuantity"],
        &[pairs],
        &[names],
        &[names, "digit_group_table\tspell\ttriples"],
        &[
            names,
            "digit_group_table\tsize\t4",
            "digit_group_table\tfrom\tleft",
        ],
        &[
            names,
            "digit_group_table\tsize\t2",
            "digit_group_table\tfrom\tleft",
            "digit_group_table\tspell_groups\t1",
        ],
        &[
            names,
            "digit_group_table\tsize\t4",
            "digit_group_table\tfrom\tmiddle",
            "digit_group_table\tspell_groups\t1",
        ],
    ] {
        assert!(matches!(load(rows), Err(Error::Tables(_))), "{rows:?}");
    }
    let tables = load(&[
        names,
        pairs,
        format,
        "linearizer_table\tmeridiem_unsaid\tminute:00",
        "linearizer_table\tnumbers_in_rows\tQuantity.integer+decimal_tail",
    ])
    .unwrap();
    let linearization = Linearization::of(tables.catalogues());
    assert_eq!(linearization.number_format.secondary, 3);
    assert_eq!(linearization.meridiem_unsaid, Some(("minute", "00")));
}

/// The runtime says no word of its own: what it adds to a sentence (a
/// directive's names, the pause between its groups) comes from the
/// grammar's tables, so made-up names come out as the tables write them and
/// renaming one renames it in the output; a mark the tables do not name is
/// said as written, never by a name the runtime knows.
#[test]
fn every_word_the_runtime_adds_comes_from_the_tables() {
    let tables = |dash: &str| {
        format!(
            "{}spell_name_table\t1\tunox\nspell_name_table\t2\tdosx\n\
       spell_name_table\t3\ttrex\nspell_name_table\t-\t{dash}\n\
       mark_sound_table\t-\tpaz\nlinearizer_table\tpause_mark\t-\n\
       digit_group_table\tspell\tpairs\n",
            std::str::from_utf8(crate::testing::toy_grammar::MINIMAL_TABLES).unwrap()
        )
    };
    let say = |tables: &str, text: &str| {
        crate::testing::toy_grammar::fake_grammar_with_tables(tables.as_bytes())
            .normalize(text)
            .unwrap()
            .text
    };
    let said = say(&tables("rayax"), "Go spell(ab12-3) now.");
    // The pause attaches to the word before it, as a pause does.
    assert_eq!(said, "Go A-Bpaz unox dosx rayax trex now.");
    // Renaming the dash in the tables renames it in the output.
    assert_eq!(
        say(&tables("guionx"), "Go spell(ab12-3) now."),
        "Go A-Bpaz unox dosx guionx trex now."
    );
    // A mark the tables do not name is said as written: `?`, not "question
    // mark".
    assert_eq!(
        say(&tables("rayax"), "Go spell(ab?3) now."),
        "Go A-B? trex now."
    );
}

/// A spelled-letter mark written in a sentence is a word break wherever the
/// sentence is read, a `spell()` body too: it never reaches the rendering
/// of spelled letters as their joiner.
#[test]
fn a_letter_mark_in_the_sentence_is_a_word_break() {
    let said = |sentence: &str| fake_grammar().normalize(sentence).unwrap().text;
    for mark in ['\u{1e}', '\u{1f}'] {
        let marked = said(&format!("spell(a{mark}b)"));
        assert_eq!(marked, said("spell(a b)"), "{mark:?}");
        assert!(!marked.contains('-'), "{marked:?}");
    }
}

/// A quotation mark the sentence pairs is written as the text writes it,
/// glued to the sides it is glued to there, whatever its sound; an
/// unpaired mark is said as the language says it (en `'` silent); an
/// apostrophe of a word stays with its word.
#[test]
fn a_quotation_mark_is_written_as_the_text_writes_it() {
    let said = |sentence: &str| fake_grammar().normalize(sentence).unwrap().text;
    assert_eq!(said("say \"hi\" now"), "say \"hi\" now");
    assert_eq!(said("say 'hi' now"), "say 'hi' now");
    assert_eq!(said("'The Long Con' is out"), "'The Long Con' is out");
    assert_eq!(said("the students' work"), "the students' work");
    assert_eq!(said("rock 'n' roll"), "rock 'n' roll");
    assert_eq!(said("it's"), "it's");
}

/// A curly quotation mark the sentence pairs is written as the text writes
/// it, as a straight one is, though the language says it as nothing.
#[test]
fn a_curly_quotation_mark_the_sentence_pairs_is_written() {
    let rows = concat!(
        "mark_table\t\u{201c}\topens\nmark_table\t\u{201d}\tcloses\n",
        "mark_table\t\u{2018}\topens\nmark_table\t\u{2019}\tcloses\n",
    );
    let tables = [crate::testing::toy_grammar::FAKE_TABLES, rows.as_bytes()].concat();
    let grammar = crate::testing::toy_grammar::fake_grammar_with_tables(&tables);
    let said = |sentence: &str| grammar.normalize(sentence).unwrap().text;
    assert_eq!(
        said("it was \u{2018}fine\u{2019} then"),
        "it was \u{2018}fine\u{2019} then"
    );
    assert_eq!(
        said("read \u{201c}Catch 22\u{201d} now"),
        "read \u{201c}Catch twenty-two\u{201d} now"
    );
    assert_eq!(
        said("say \u{201c}8\u{201d} now"),
        "say \u{201c}eight\u{201d} now"
    );
}

/// A scorer that keeps each candidate's words as a scorer is shown them.
#[derive(Default)]
struct ShownWords(std::sync::Mutex<Vec<String>>);

impl Scorer for ShownWords {
    fn score(&self, context: SpanContext<'_>, candidates: &[Candidate]) -> Vec<f64> {
        let mut shown = self.0.lock().unwrap();
        for candidate in candidates {
            shown.extend((context.speak)(&candidate.node).ok());
        }
        grammar_weight_scores(candidates)
    }

    fn name(&self) -> &str {
        "shown-words"
    }
}

#[test]
fn a_dotted_verbalizer_speaks_letters_dotted_and_shows_a_scorer_them_joined() {
    let sentence = "Dinner at 6pm.";
    let spoken = |style: LetterStyle| {
        let grammar = fake_grammar_with(FAKE_TABLES, style);
        let shown = ShownWords::default();
        let normalized = normalize_timed_with_scorer(
            &grammar,
            sentence,
            &mut crate::classify::Timings::default(),
            Some(&shown),
        )
        .expect("normalized");
        (normalized.text, shown.0.into_inner().unwrap())
    };
    let (joined, joined_shown) = spoken(LetterStyle::Joined);
    let (dotted, dotted_shown) = spoken(LetterStyle::Dotted);
    assert_eq!(joined, "Dinner at six P-M.");
    assert_eq!(dotted, "Dinner at six p. m..");
    // The scorer reads the language's joined letters whatever the style.
    assert!(dotted_shown.iter().any(|words| words.contains("P-M")));
    assert_eq!(dotted_shown, joined_shown);
}
