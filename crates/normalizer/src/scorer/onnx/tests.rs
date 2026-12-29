use super::*;
use crate::fingerprint::GrammarFingerprint;
use crate::scorer::components::encode;
use crate::scorer::{Deferral, Scored, Scorer, ScorerFailure, SpanContext};
use night_heron_quark::Node;
use night_heron_structure::envelope::{Candidate, CodepointRange};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

fn candidate(wire: Node, spoken: Option<&str>, weight: f64, rank: u32) -> CandidateInput {
    CandidateInput {
        wire,
        speakable: spoken.is_some(),
        spoken: spoken.map(str::to_string),
        weight,
        rank,
    }
}

/// "Room 12" with one subword per code point and no specials.
fn sentence() -> SentenceEncoding {
    let text = "Room 12";
    let chars: Vec<char> = text.chars().collect();
    SentenceEncoding {
        input_ids: (0..chars.len() as i64).collect(),
        offsets: (0..chars.len()).map(|index| (index, index + 1)).collect(),
        special: vec![false; chars.len()],
        chars,
    }
}

fn vocabulary() -> Vocabulary {
    Vocabulary {
        component_to_id: HashMap::from([("class:Quantity".to_string(), 1)]),
        hash_base: 2,
    }
}

/// A Quantity (the grammar's choice) and an Identifier rival.
fn two_readings(rival_spoken: Option<&str>) -> Vec<CandidateInput> {
    vec![
        candidate(
            Node::new("Quantity").field("integer", "12"),
            Some("twelve"),
            1.0,
            0,
        ),
        candidate(
            Node::new("Identifier").field("scheme", "room"),
            rival_spoken,
            2.0,
            1,
        ),
    ]
}

fn features(candidates: &[CandidateInput]) -> SpanFeatures {
    featurize_span(
        &sentence(),
        CodepointRange::new(5, 7),
        candidates,
        &vocabulary(),
        label_capacity(8),
    )
    .expect("two labels")
}

/// Every component of the two readings trained.
fn trained(candidates: &[CandidateInput], tau: f64) -> Deference {
    let mut counts = HashMap::new();
    for candidate in candidates {
        for (_, component) in encode(&candidate.wire).unwrap().components {
            counts.insert(component, 10);
        }
    }
    Deference {
        tau,
        component_training_counts: counts,
        unspeakable_glyphs: UnspeakableGlyphs::from_bytes(b"-\n").unwrap(),
    }
}

/// A vocabulary's ids are 1 to N, each once; a repeated, missing or zero
/// id would give two components one id or one a hash bucket's.
#[test]
fn a_vocabulary_whose_ids_are_not_one_to_n_is_refused() {
    let read = |ids: &[i64]| {
        let file: contract::VocabularyFile = serde_json::from_value(serde_json::json!({
          "component_to_id": ids
            .iter()
            .enumerate()
            .map(|(index, id)| (format!("component{index}"), *id))
            .collect::<HashMap<_, _>>(),
          "hash_bucket_count": HASH_BUCKET_COUNT,
          "maximum_components_per_label": MAXIMUM_COMPONENTS_PER_LABEL,
          "maximum_node_index": crate::scorer::components::MAXIMUM_NODE_INDEX,
          "encoding_rules": ENCODING_RULES,
        }))
        .expect("a vocabulary file");
        Vocabulary::from_file(file, Path::new("label_components.json"))
    };
    assert!(read(&[2, 1, 3]).is_ok());
    assert!(read(&[]).is_ok());
    for ids in [&[1, 1, 2][..], &[1, 3], &[0, 1], &[1, 2, -3]] {
        assert!(
            matches!(read(ids), Err(SpanScorerError::Contract { .. })),
            "{ids:?} is refused"
        );
    }
}

#[test]
fn an_unpaired_export_is_refused_before_the_model_loads() {
    use crate::fingerprint::{ArtifactDigest, VerbalizerFingerprint};
    let grammar = |tables: &[u8]| GrammarFingerprint {
        classifier: ArtifactDigest::of_bytes(b"C"),
        verbalizer: VerbalizerFingerprint {
            tables: ArtifactDigest::of_bytes(tables),
            verbalizer: ArtifactDigest::of_bytes(b"V"),
        },
    };
    let paired = grammar(b"T");
    let directory =
        std::env::temp_dir().join(format!("night-heron-unpaired-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("io.json"),
        format!(
            r#"{{"deference": {{"recommended_threshold": {{"tau": 0.5}},
          "component_training_counts_far": {{"far_fingerprint": "{paired}"}},
          "component_policy": {{"version": 2}}}}}}"#
        ),
    )
    .unwrap();

    // The same archives with other locale tables are another grammar.
    let retabled = grammar(b"T2");
    let error = OnnxScorer::load(
        &directory,
        &retabled,
        UnspeakableGlyphs::from_bytes(b"").unwrap(),
        LoadOptions::default(),
    )
    .expect_err("unpaired");
    let message = error.to_string();
    assert!(
        matches!(error, SpanScorerError::Unpaired { .. }),
        "{message}"
    );
    assert!(message.contains(&paired.to_string()), "{message}");
    assert!(message.contains(&retabled.to_string()), "{message}");

    // The paired fingerprint passes the gate and fails on the next file.
    let error = OnnxScorer::load(
        &directory,
        &paired,
        UnspeakableGlyphs::from_bytes(b"").unwrap(),
        LoadOptions::default(),
    )
    .expect_err("no sidecars");
    assert!(matches!(error, SpanScorerError::Read { .. }), "{error}");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn an_export_trained_on_another_sequence_length_is_refused() {
    let directory = std::env::temp_dir().join(format!(
        "night-heron-sequence-length-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let read = |length: &str| {
        std::fs::write(
            directory.join("io.json"),
            format!(
                r#"{{{length} "deference": {{"recommended_threshold": {{"tau": 0.5}},
            "component_training_counts_far": {{"far_fingerprint": "f"}},
            "component_policy": {{"version": 2}}}}}}"#
            ),
        )
        .unwrap();
        ExportContract::read(&directory)
    };
    // An export that names no length was trained on the span scorer's.
    assert!(read("").is_ok());
    assert!(read(r#""maximum_sequence_length": 128,"#).is_ok());
    let error = read(r#""maximum_sequence_length": 256,"#).expect_err("another length");
    assert!(matches!(error, SpanScorerError::Contract { .. }), "{error}");
    assert!(error.to_string().contains("256"), "{error}");
    let _ = std::fs::remove_dir_all(&directory);
}

/// How a [`Recording`] answers.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    /// Logits that favour each span's second label.
    Logits,
    /// An inference error.
    Fail,
    /// On the first call, rows one logit short; then [`Answer::Logits`].
    ShortOnce,
    /// On the first call, a NaN for each span's first label; then
    /// [`Answer::Logits`].
    NotANumberOnce,
}

/// Records the spans of every inference call and answers as `answer` says.
struct Recording {
    calls: std::sync::Arc<Mutex<Vec<Vec<usize>>>>,
    answer: Answer,
}

impl Inference for Recording {
    fn infer(&self, batches: Vec<SpanBatch>) -> Result<Vec<Vec<Vec<f32>>>, SpanScorerError> {
        let mut calls = self.calls.lock().unwrap();
        calls.push(batches.iter().map(|batch| batch.spans.len()).collect());
        if self.answer == Answer::Fail {
            return Err(SpanScorerError::Inference("refused".to_string()));
        }
        let first = calls.len() == 1;
        let short = self.answer == Answer::ShortOnce && first;
        let not_a_number = self.answer == Answer::NotANumberOnce && first;
        Ok(batches
            .iter()
            .map(|batch| {
                batch
                    .spans
                    .iter()
                    .map(|span| {
                        let mut logits = vec![0.0; span.slots.len()];
                        logits[1] = 5.0;
                        if short {
                            logits.pop();
                        }
                        if not_a_number {
                            logits[0] = f32::NAN;
                        }
                        logits
                    })
                    .collect()
            })
            .collect())
    }

    fn label_capacity(&self) -> usize {
        label_capacity(8)
    }
}

fn structure(rendering: &str) -> night_heron_structure::node::Node {
    night_heron_structure::marshal::from_quark(
        &rendering.parse().unwrap(),
        night_heron_structure::marshal::Strictness::Strict,
    )
    .unwrap_or_else(|error| panic!("{rendering}: {error}"))
}

fn envelope_candidate(rendering: &str, weight: f64, rank: u32) -> Candidate {
    let node = structure(rendering);
    Candidate {
        signature: night_heron_structure::signature::signature(&node),
        node,
        source: night_heron_structure::envelope::CandidateSource {
            tier: night_heron_structure::envelope::CandidateTier::Analysis,
            grammar_weight: weight,
            grammar_weight_delta: 0.0,
            grammar_rank: rank,
            rows: Some(Vec::new()),
        },
        prior: 0.0,
        model_score: None,
    }
}

/// A span scorer over "Room 12 and 34", one subword per word, every component
/// of its readings trained.
fn recording_scorer(answer: Answer) -> (OnnxScorer, std::sync::Arc<Mutex<Vec<Vec<usize>>>>) {
    use tokenizers::models::wordlevel::WordLevel;
    use tokenizers::pre_tokenizers::whitespace::Whitespace;
    let words = ["[UNK]", "[PAD]", "Room", "12", "and", "34"];
    let model = WordLevel::builder()
        .vocab(
            words
                .iter()
                .enumerate()
                .map(|(id, word)| (word.to_string(), id as u32))
                .collect(),
        )
        .unk_token("[UNK]".to_string())
        .build()
        .unwrap();
    let mut tokenizer = tokenizers::Tokenizer::new(model);
    tokenizer.with_pre_tokenizer(Some(Whitespace {}));
    let mut counts = HashMap::new();
    for rendering in READINGS {
        for (_, component) in encode(&rendering.parse().unwrap()).unwrap().components {
            counts.insert(component, 10);
        }
    }
    let calls = std::sync::Arc::new(Mutex::new(Vec::new()));
    let scorer = OnnxScorer {
        vocabulary: vocabulary(),
        tokenizer,
        inference: Box::new(Recording {
            calls: std::sync::Arc::clone(&calls),
            answer,
        }),
        deference: Deference {
            tau: 0.5,
            component_training_counts: counts,
            unspeakable_glyphs: UnspeakableGlyphs::from_bytes(b"-\n").unwrap(),
        },
        grammar_fingerprint: GrammarFingerprint {
            classifier: crate::fingerprint::ArtifactDigest::of_bytes(b"C"),
            verbalizer: crate::fingerprint::VerbalizerFingerprint {
                tables: crate::fingerprint::ArtifactDigest::of_bytes(b"T"),
                verbalizer: crate::fingerprint::ArtifactDigest::of_bytes(b"V"),
            },
        },
        version: "recording".to_string(),
        pad_id: 1,
        judged: JudgedSpans::Every,
    };
    (scorer, calls)
}

const READINGS: [&str; 3] = [
    "<Quantity> @integer 12 </>",
    "<Identifier> @scheme unknown @separator none @segment 12 </>",
    "<Quantity> @integer 34 </>",
];

/// Judge "12" (two readings), "and" (one) and "34" (two) of the sentence.
fn judge_sentence(scorer: &OnnxScorer) -> Vec<Scored> {
    let speak = |_: &night_heron_structure::node::Node| Ok("spoken".to_string());
    let twelve = [
        envelope_candidate(READINGS[0], 1.0, 0),
        envelope_candidate(READINGS[1], 2.0, 1),
    ];
    let and = [envelope_candidate(READINGS[2], 1.0, 0)];
    let thirty_four = [
        envelope_candidate(READINGS[2], 1.0, 0),
        envelope_candidate(READINGS[1], 2.0, 1),
    ];
    let context = |start, end| SpanContext {
        input: "Room 12 and 34",
        text: "",
        range: CodepointRange::new(start, end),
        speak: &speak,
    };
    scorer.judge_spans(&[
        (context(5, 7), &twelve[..]),
        (context(8, 11), &and[..]),
        (context(12, 14), &thirty_four[..]),
    ])
}

#[test]
fn a_sentences_scorable_spans_run_in_one_inference_call() {
    let (scorer, calls) = recording_scorer(Answer::Logits);
    let scored = judge_sentence(&scorer);
    assert_eq!(*calls.lock().unwrap(), vec![vec![2]]);
    assert_eq!(scored.len(), 3);
    // The model's choice, the second reading, is served on both spans it
    // judged; the single reading never reached it.
    for index in [0, 2] {
        assert_eq!(scored[index].scores, vec![0.0, 1.0]);
        assert_eq!(scored[index].model.as_ref().unwrap().accepted, Some(1));
    }
    assert_eq!(scored[1].model, None);
    assert!(scored.iter().all(|scored| scored.failure.is_none()));
}

#[test]
fn spans_spoken_alike_are_not_judged_when_only_differences_count() {
    let (scorer, calls) = recording_scorer(Answer::Logits);
    let scorer = scorer.with_judged_spans(JudgedSpans::SpokenDifferently {
        respoken: |_| false,
    });
    // "12" is spoken two ways; both readings of "34" are spoken alike.
    let speak = |node: &night_heron_structure::node::Node| {
        if *node == structure(READINGS[0]) {
            Ok("twelve".to_string())
        } else {
            Ok("alike".to_string())
        }
    };
    let twelve = [
        envelope_candidate(READINGS[0], 1.0, 0),
        envelope_candidate(READINGS[1], 2.0, 1),
    ];
    let thirty_four = [
        envelope_candidate(READINGS[2], 1.0, 0),
        envelope_candidate(READINGS[1], 2.0, 1),
    ];
    let context = |start, end| SpanContext {
        input: "Room 12 and 34",
        text: "",
        range: CodepointRange::new(start, end),
        speak: &speak,
    };
    let scored = scorer.judge_spans(&[
        (context(5, 7), &twelve[..]),
        (context(12, 14), &thirty_four[..]),
    ]);
    assert_eq!(*calls.lock().unwrap(), vec![vec![1]]);
    assert_eq!(scored[0].model.as_ref().unwrap().accepted, Some(1));
    // The grammar's choice stands on "34", with no model judgement.
    assert_eq!(scored[1].model, None);
    assert_eq!(scored[1].scores, vec![-1.0, -2.0]);

    // A span with a reading the caller speaks otherwise is judged.
    let (scorer, calls) = recording_scorer(Answer::Logits);
    let scorer = scorer.with_judged_spans(JudgedSpans::SpokenDifferently {
        respoken: |node| *node == structure(READINGS[1]),
    });
    scorer.judge_spans(&[
        (context(5, 7), &twelve[..]),
        (context(12, 14), &thirty_four[..]),
    ]);
    assert_eq!(*calls.lock().unwrap(), vec![vec![2]]);

    // Every span is judged by default.
    let (scorer, calls) = recording_scorer(Answer::Logits);
    let scored = scorer.judge_spans(&[
        (context(5, 7), &twelve[..]),
        (context(12, 14), &thirty_four[..]),
    ]);
    assert_eq!(*calls.lock().unwrap(), vec![vec![2]]);
    assert!(scored[1].model.is_some());
}

#[test]
fn a_failed_inference_call_keeps_the_grammars_choice_on_every_span() {
    let (scorer, calls) = recording_scorer(Answer::Fail);
    let scored = judge_sentence(&scorer);
    assert_eq!(*calls.lock().unwrap(), vec![vec![2]]);
    assert!(scored.iter().all(|scored| scored.model.is_none()));
    assert_eq!(scored[0].scores, vec![-1.0, -2.0]);
    assert_eq!(
        failure_names(&scored),
        [Some("inference"), None, Some("inference")]
    );
    // The backend's error is the cause.
    assert!(
        scored[0]
            .failure
            .as_ref()
            .and_then(ScorerFailure::cause)
            .is_some_and(|cause| !cause.is_empty())
    );
}

#[test]
fn malformed_logits_keep_the_grammars_choice_until_they_are_whole() {
    // Rows short of a span's labels, and a logit that is not a number.
    for answer in [Answer::ShortOnce, Answer::NotANumberOnce] {
        let (scorer, calls) = recording_scorer(answer);
        let scored = judge_sentence(&scorer);
        assert!(scored.iter().all(|scored| scored.model.is_none()));
        assert_eq!(scored[0].scores, vec![-1.0, -2.0]);
        assert_eq!(failure_names(&scored)[0], Some("inference"));
        // The next sentence is judged.
        let scored = judge_sentence(&scorer);
        assert_eq!(*calls.lock().unwrap(), vec![vec![2], vec![2]]);
        assert_eq!(scored[0].model.as_ref().unwrap().accepted, Some(1));
        assert_eq!(scored[0].failure, None);
    }
}

#[test]
fn a_graph_output_of_another_shape_is_an_inference_error() {
    let span = features(&two_readings(Some("room twelve")));
    let collated = collate(&[(&sentence(), vec![&span])], 0);
    assert_eq!(collated.logits_shape(), [1, 2]);
    assert_eq!(
        collated.checked_span_logits(&[1, 2], &[0.0, 1.0]).unwrap(),
        vec![vec![0.0, 1.0]]
    );
    for (shape, flat) in [
        (&[1, 1][..], &[0.0][..]),
        (&[2, 1][..], &[0.0, 1.0][..]),
        (&[1, 2][..], &[0.0][..]),
    ] {
        assert!(matches!(
            collated.checked_span_logits(shape, flat),
            Err(SpanScorerError::Inference(_))
        ));
    }
}

/// A protobuf length-delimited field.
fn message_field(number: u8, bytes: &[u8]) -> Vec<u8> {
    let mut field = vec![number << 3 | 2];
    let mut length = bytes.len();
    while length >= 0x80 {
        field.push(length as u8 | 0x80);
        length >>= 7;
    }
    field.push(length as u8);
    field.extend_from_slice(bytes);
    field
}

/// A protobuf varint field of a value under 128.
fn varint_field(number: u8, value: u8) -> Vec<u8> {
    vec![number << 3, value]
}

/// A session over a graph of the export's inputs whose `logits` are
/// `operator` of `weight_delta`, an ONNX `ModelProto` written to a file of
/// its own.
fn session_inference(operator: &str) -> SessionInference {
    const FLOAT: u8 = 1;
    const INT64: u8 = 7;
    let value = |name: &str, element: u8| {
        let tensor = message_field(1, &varint_field(1, element));
        [message_field(1, name.as_bytes()), message_field(2, &tensor)].concat()
    };
    let node = [
        message_field(1, b"weight_delta"),
        message_field(2, b"logits"),
        message_field(4, operator.as_bytes()),
    ]
    .concat();
    let mut graph = message_field(1, &node);
    graph.extend(message_field(2, b"logits_of_weight_delta"));
    for (name, element) in [
        ("input_ids", INT64),
        ("attention_mask", INT64),
        ("span_sentence_index", INT64),
        ("span_token_mask", FLOAT),
        ("component_ids", INT64),
        ("segment_ids", INT64),
        ("label_mask", FLOAT),
        ("weight_delta", FLOAT),
        ("is_grammar_choice", FLOAT),
        ("rank_norm", FLOAT),
    ] {
        graph.extend(message_field(11, &value(name, element)));
    }
    graph.extend(message_field(12, &value("logits", FLOAT)));
    let model = [
        varint_field(1, 8),
        message_field(7, &graph),
        message_field(8, &varint_field(2, 18)),
    ]
    .concat();
    let path = std::env::temp_dir().join(format!(
        "night-heron-{operator}-{}.onnx",
        std::process::id()
    ));
    std::fs::write(&path, model).unwrap();
    let inference = SessionInference::load(
        &GraphSource {
            graph: &path,
            pad_id: 0,
            labels: label_capacity(8),
        },
        &LoadOptions::default(),
    );
    let _ = std::fs::remove_file(&path);
    inference.unwrap()
}

/// One sentence of one span of two labels.
fn one_span() -> Vec<SpanBatch> {
    vec![SpanBatch {
        sentence: sentence(),
        spans: vec![features(&two_readings(Some("room twelve")))],
    }]
}

#[test]
fn a_session_that_answers_in_another_shape_is_an_inference_error() {
    // As many values as the batch asks for, its axes swapped.
    let error = session_inference("Transpose")
        .infer(one_span())
        .unwrap_err();
    assert!(matches!(error, SpanScorerError::Inference(_)), "{error}");
}

#[test]
fn a_session_whose_lock_a_panic_poisoned_still_answers() {
    let inference = session_inference("Identity");
    let before = inference.infer(one_span()).unwrap();
    assert_eq!(before[0][0].len(), 2);
    std::thread::scope(|scope| {
        let run = scope.spawn(|| {
            let _session = inference.session.lock();
            panic!("a run that panics while it holds the session");
        });
        assert!(run.join().is_err());
    });
    assert!(inference.session.is_poisoned());
    assert_eq!(inference.infer(one_span()).unwrap(), before);
}

/// A sentence the tokenizer cannot read fails every span that needs the
/// model, by that name, the ones after the first too, and none that does
/// not.
#[test]
fn a_tokenizer_failure_is_recorded_on_every_span_that_needed_the_model() {
    use tokenizers::models::wordlevel::WordLevel;
    let (mut scorer, calls) = recording_scorer(Answer::Logits);
    // A vocabulary without its unknown token reads no word it lacks.
    let model = WordLevel::builder()
        .vocab([("Room".to_string(), 0)].into_iter().collect())
        .unk_token("[UNK]".to_string())
        .build()
        .unwrap();
    scorer.tokenizer.with_model(model);
    let scored = judge_sentence(&scorer);
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(
        failure_names(&scored),
        [Some("tokenizer"), None, Some("tokenizer")]
    );
    assert!(
        scored[0]
            .failure
            .as_ref()
            .and_then(ScorerFailure::cause)
            .is_some_and(|cause| !cause.is_empty())
    );
    assert_eq!(scored[0].scores, vec![-1.0, -2.0]);
}

/// A span past the model's length is recorded as truncated, while the model
/// judges the spans before the cut.
#[test]
fn a_span_past_the_models_length_is_recorded_as_truncated() {
    let (mut scorer, calls) = recording_scorer(Answer::Logits);
    scorer
        .tokenizer
        .with_truncation(Some(tokenizers::TruncationParams {
            max_length: 2,
            ..Default::default()
        }))
        .unwrap();
    let scored = judge_sentence(&scorer);
    assert_eq!(*calls.lock().unwrap(), vec![vec![1]]);
    assert_eq!(scored[0].model.as_ref().unwrap().accepted, Some(1));
    assert_eq!(scored[0].failure, None);
    assert_eq!(scored[1].failure, None);
    assert_eq!(scored[2].model, None);
    assert_eq!(scored[2].failure, Some(ScorerFailure::Truncated));
    assert_eq!(scored[2].scores, vec![-1.0, -2.0]);
}

#[test]
fn a_failure_is_counted_only_on_spans_that_needed_the_model() {
    let (scorer, calls) = recording_scorer(Answer::Fail);
    let scorer = scorer.with_judged_spans(JudgedSpans::SpokenDifferently {
        respoken: |_| false,
    });
    // "12" is spoken two ways; both readings of "34" are spoken alike, so
    // only "12" reaches the model.
    let speak = |node: &night_heron_structure::node::Node| {
        if *node == structure(READINGS[0]) {
            Ok("twelve".to_string())
        } else {
            Ok("alike".to_string())
        }
    };
    let twelve = [
        envelope_candidate(READINGS[0], 1.0, 0),
        envelope_candidate(READINGS[1], 2.0, 1),
    ];
    let thirty_four = [
        envelope_candidate(READINGS[2], 1.0, 0),
        envelope_candidate(READINGS[1], 2.0, 1),
    ];
    let context = |start, end| SpanContext {
        input: "Room 12 and 34",
        text: "",
        range: CodepointRange::new(start, end),
        speak: &speak,
    };
    let scored = scorer.judge_spans(&[
        (context(5, 7), &twelve[..]),
        (context(12, 14), &thirty_four[..]),
    ]);
    assert_eq!(*calls.lock().unwrap(), vec![vec![1]]);
    assert!(scored.iter().all(|scored| scored.model.is_none()));
    assert_eq!(failure_names(&scored), [Some("inference"), None]);
}

/// Each span's failure by name, in order.
fn failure_names(scored: &[Scored]) -> Vec<Option<&'static str>> {
    scored
        .iter()
        .map(|scored| scored.failure.as_ref().map(ScorerFailure::name))
        .collect()
}

#[test]
fn a_padded_batch_keeps_its_spans_and_reads_only_their_logits() {
    let span = features(&two_readings(Some("room twelve")));
    let encoding = sentence();
    let tight = collate(&[(&encoding, vec![&span])], 0);
    let shape = PaddedShape {
        sentences: 4,
        subword_multiple: 32,
        spans: 8,
        labels: 9,
        components: 48,
    };
    let padded = collate_padded(&[(&encoding, vec![&span])], 0, shape);
    assert_eq!((padded.batch, padded.sequence, padded.spans), (4, 32, 8));
    assert_eq!((padded.labels, padded.components), (9, 48));
    // The real sentence leads its row; padding attends to nothing.
    assert_eq!(&padded.input_ids[..tight.sequence], &tight.input_ids[..]);
    assert_eq!(
        padded.attention_mask.iter().sum::<i64>(),
        tight.attention_mask.iter().sum::<i64>()
    );
    // The real span keeps its labels and components; padded spans and
    // labels carry none.
    for label in 0..tight.labels {
        for component in 0..tight.components {
            assert_eq!(
                padded.component_ids[label * 48 + component],
                tight.component_ids[label * tight.components + component]
            );
        }
    }
    assert_eq!(
        padded.label_mask.iter().sum::<f32>(),
        tight.label_mask.iter().sum::<f32>()
    );
    assert!(padded.component_ids[9 * 48..].iter().all(|id| *id == 0));
    // Only the real span's own labels are read from the padded output.
    let flat: Vec<f32> = (0..8 * 9).map(|value| value as f32).collect();
    assert_eq!(padded.span_logits(&flat), vec![vec![0.0, 1.0]]);
    // A shape smaller than the batch pads nothing.
    let unpadded = collate_padded(&[(&encoding, vec![&span])], 0, PaddedShape::default());
    assert_eq!(unpadded.input_ids, tight.input_ids);
    assert_eq!(unpadded.component_ids, tight.component_ids);
}

#[test]
fn hash_buckets_follow_the_vocabulary() {
    let vocabulary = vocabulary();
    assert_eq!(vocabulary.component_id("class:Quantity"), 1);
    let bucket = vocabulary.component_id("class:Unseen");
    assert!((2..2 + i64::from(HASH_BUCKET_COUNT)).contains(&bucket));
    assert_eq!(bucket, vocabulary.component_id("class:Unseen"));
}

#[test]
fn featurization_marks_the_grammar_choice_and_the_span() {
    let candidates = two_readings(Some("room twelve"));
    let features = features(&candidates);
    assert_eq!(features.slots.len(), 2);
    assert_eq!(features.grammar_candidate, 0);
    assert_eq!(features.grammar_slot, 0);
    assert_eq!(features.slots[0].is_grammar_choice, 1.0);
    assert_eq!(features.slots[1].weight_delta, 1.0);
    assert_eq!(features.slots[1].rank_norm, 1.0);
    assert_eq!(features.token_indices, vec![5, 6]);
}

#[test]
fn a_span_carries_no_more_labels_than_the_backend_takes() {
    // Past the capacity the grammar's choice stays, and the other labels go
    // by their best bearer's weight, then rank; their candidates take no
    // label. Below two labels the model has no choice.
    let units = ["metre", "second", "gram", "litre", "byte", "volt"];
    let reading = |unit: usize, weight: f64, rank: u32| {
        candidate(
            Node::new("Quantity")
                .field("integer", "12")
                .field("unit", units[unit]),
            Some("said"),
            weight,
            rank,
        )
    };
    let featurize = |candidates: &[CandidateInput], capacity| {
        featurize_span(
            &sentence(),
            CodepointRange::new(5, 7),
            candidates,
            &vocabulary(),
            capacity,
        )
    };
    let kept = |candidates: &[CandidateInput], capacity| -> Vec<u32> {
        let features = featurize(candidates, capacity).expect("two labels");
        assert!(features.slots.len() <= capacity);
        (0..candidates.len())
            .filter(|&index| features.candidate_slot[index].is_some())
            .map(|index| candidates[index].rank)
            .collect()
    };
    let wide: Vec<CandidateInput> = (0..6u32)
        .rev()
        .map(|rank| reading(rank as usize, f64::from(rank), rank))
        .collect();
    assert_eq!(kept(&wide, 3), [2, 1, 0]);
    assert_eq!(kept(&wide, 6).len(), 6);
    // X and Y each have a bearer as light as the choice's and one of a lower
    // rank; the choice G, the least (weight, rank), still keeps its label.
    // Taken apart, Y's least rank (0) would put it before X.
    let crossed = [
        reading(0, 0.0, 3),
        reading(0, 5.0, 1),
        reading(1, 0.0, 4),
        reading(1, 5.0, 0),
        reading(2, 0.0, 2),
    ];
    assert_eq!(kept(&crossed, 2), [3, 1, 2]);
    assert_eq!(featurize(&wide, 1).unwrap_err(), SkipReason::SingleLabel);
}

#[test]
fn an_unspeakable_rival_is_masked_and_the_span_skipped() {
    let candidates = two_readings(None);
    let skipped = featurize_span(
        &sentence(),
        CodepointRange::new(5, 7),
        &candidates,
        &vocabulary(),
        label_capacity(8),
    );
    assert_eq!(skipped.unwrap_err(), SkipReason::SingleLabel);
}

#[test]
fn a_confident_model_overrides() {
    let candidates = two_readings(Some("room twelve"));
    let decision = decide(
        &trained(&candidates, 0.5),
        &features(&candidates),
        &[0.0, 3.0],
        &candidates,
    );
    assert_eq!(decision.predicted_slot, 1);
    assert_eq!(decision.deferral, None);
    assert_eq!(decision.serving_candidate, 1);
}

#[test]
fn below_tau_defers_to_the_grammar() {
    let candidates = two_readings(Some("room twelve"));
    let decision = decide(
        &trained(&candidates, 0.99),
        &features(&candidates),
        &[0.0, 3.0],
        &candidates,
    );
    assert_eq!(decision.deferral, Some(Deferral::BelowTau));
    assert_eq!(decision.serving_candidate, 0);
}

#[test]
fn an_untrained_component_defers() {
    let candidates = two_readings(Some("room twelve"));
    let mut deference = trained(&candidates, 0.5);
    deference
        .component_training_counts
        .insert("class:Identifier".to_string(), 0);
    let decision = decide(&deference, &features(&candidates), &[0.0, 3.0], &candidates);
    assert!(decision.component_defer);
    assert_eq!(decision.deferral, Some(Deferral::UntrainedComponent));
    assert_eq!(decision.serving_candidate, 0);
}

#[test]
fn the_glyph_guard_defers() {
    let candidates = two_readings(Some("room - twelve"));
    let decision = decide(
        &trained(&candidates, 0.5),
        &features(&candidates),
        &[0.0, 3.0],
        &candidates,
    );
    assert_eq!(decision.deferral, Some(Deferral::GlyphGuard));
    assert_eq!(decision.serving_candidate, 0);
}

#[test]
fn agreeing_with_the_grammar_serves_its_choice() {
    let candidates = two_readings(Some("room twelve"));
    let decision = decide(
        &trained(&candidates, 0.5),
        &features(&candidates),
        &[3.0, 0.0],
        &candidates,
    );
    assert_eq!(decision.deferral, None);
    assert_eq!(decision.serving_candidate, 0);
}

// The glyph guard.
/// The hyphen and the number sign, unspeakable.
fn glyphs() -> UnspeakableGlyphs {
    UnspeakableGlyphs::from_bytes(b"-\n#\n").unwrap()
}

fn introduces_unspeakable_glyph(proposal: Option<&str>, incumbent: Option<&str>) -> bool {
    super::deference::introduces_unspeakable_glyph(proposal, incumbent, &glyphs())
}

#[test]
fn reads_one_glyph_per_line_and_refuses_anything_else() {
    let glyphs = glyphs();
    assert!(glyphs.contains('-') && glyphs.contains('#'));
    assert!(!glyphs.contains(','));
    assert!(matches!(
        UnspeakableGlyphs::from_bytes(b"-#\n"),
        Err(SpanScorerError::UnspeakableGlyphs(_))
    ));
    assert!(matches!(
        UnspeakableGlyphs::from_bytes(b"\xff\n"),
        Err(SpanScorerError::UnspeakableGlyphs(_))
    ));
}

#[test]
fn refuses_a_glyph_the_grammar_did_not_carry() {
    assert!(introduces_unspeakable_glyph(
        Some("W-T nine three seven four - B"),
        Some("W-T, nine three seven four, B"),
    ));
    assert!(introduces_unspeakable_glyph(
        Some("# twelve thirty-four A"),
        Some("number twelve thirty-four A"),
    ));
}

#[test]
fn allows_a_glyph_the_grammar_already_carried() {
    assert!(!introduces_unspeakable_glyph(
        Some("five - six"),
        Some("seven - eight"),
    ));
}

#[test]
fn hyphens_inside_words_are_not_standalone() {
    assert!(!introduces_unspeakable_glyph(
        Some("twenty-four seven"),
        Some("twenty four seven"),
    ));
}

#[test]
fn abstains_without_both_spoken_forms() {
    assert!(!introduces_unspeakable_glyph(Some("- x"), None));
    assert!(!introduces_unspeakable_glyph(None, Some("x")));
}

#[test]
fn execution_parses_supported_providers_and_refuses_unknown() {
    assert_eq!("cpu".parse::<Execution>(), Ok(Execution::Cpu));
    assert_eq!(
        "cuda_then_cpu".parse::<Execution>(),
        Ok(Execution::CudaThenCpu)
    );
    assert_eq!("cuda".parse::<Execution>(), Ok(Execution::Cuda));
    assert!("unknown_provider".parse::<Execution>().is_err());
}

#[cfg(not(feature = "cuda"))]
#[test]
fn cuda_execution_fails_clearly_without_cuda_feature() {
    let error = SessionInference::load(
        &GraphSource {
            graph: Path::new("unused.onnx"),
            pad_id: 0,
            labels: label_capacity(8),
        },
        &LoadOptions {
            execution: Execution::Cuda,
            ..LoadOptions::default()
        },
    )
    .err()
    .expect("Execution::Cuda must fail without the cuda feature");
    assert!(matches!(error, SpanScorerError::Inference(_)), "{error}");
    assert!(error.to_string().contains("cuda"), "{error}");
}
