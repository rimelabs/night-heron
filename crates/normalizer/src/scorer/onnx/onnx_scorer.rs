//! The span scorer ([`OnnxScorer`]): an export loaded against its grammar, which
//! featurizes a sentence's spans, runs them on its [`Inference`] backend
//! and decides each under the export's deference rules.

use std::collections::HashMap;
use std::path::Path;

use night_heron_structure::envelope::Candidate;
use night_heron_structure::marshal::to_quark;

use super::SpanScorerError;
use super::contract::{
    MASKING_VERSION, MAXIMUM_SEQUENCE_LENGTH, MaskingMarker, Vocabulary, check_pairing,
    label_capacity, read_json,
};
use super::deference::{Deference, SpanDecision, UnspeakableGlyphs, decide, spoken_alike};
use super::features::{CandidateInput, SentenceEncoding, SkipReason, SpanFeatures, featurize_span};
use super::inference::{GraphSource, Inference, LoadOptions, SessionInference, SpanBatch};
use crate::fingerprint::GrammarFingerprint;
use crate::scorer::{
    ModelJudgement, Scored, Scorer, ScorerFailure, SpanContext, grammar_weight_scores,
};

/// Which spans the span scorer asks the model about.
#[derive(Debug, Clone, Copy, Default)]
pub enum JudgedSpans {
    /// Every span with at least two candidates that featurizes.
    #[default]
    Every,
    /// Of those, only the spans whose candidates are not all spoken alike.
    /// When every candidate is speakable and spoken the same, the model's
    /// choice cannot change what is said: the grammar's choice stands with
    /// no model judgement, and no graph runs for the span. For a caller that
    /// keeps what is said and not the structure chosen.
    /// Example: "14%" read as a percentage and as the number followed by
    /// the percent sign, both spoken "fourteen percent", is not judged.
    SpokenDifferently {
        /// Whether the caller speaks a reading otherwise than the verbalizer
        /// speaks it here; a span with such a candidate is judged even when
        /// its candidates are spoken alike. Example: a reading whose labels
        /// downstream code respells into separate words.
        respoken: fn(&night_heron_structure::node::Node) -> bool,
    },
}

/// The span scorer. `Send + Sync`: it featurizes and decides on the calling
/// thread; its [`Inference`] backend runs the graph.
pub struct OnnxScorer {
    pub(super) vocabulary: Vocabulary,
    pub(super) tokenizer: tokenizers::Tokenizer,
    pub(super) inference: Box<dyn Inference>,
    pub(super) deference: Deference,
    pub(super) grammar_fingerprint: GrammarFingerprint,
    pub(super) version: String,
    pub(super) pad_id: i64,
    pub(super) judged: JudgedSpans,
}

impl std::fmt::Debug for OnnxScorer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnnxScorer")
            .field("version", &self.version)
            .field("tau", &self.deference.tau)
            .field("grammar_fingerprint", &self.grammar_fingerprint)
            .finish_non_exhaustive()
    }
}

impl OnnxScorer {
    /// Load an export directory to score the grammar whose fingerprint is
    /// `grammar` and whose verbalizer never writes `unspeakable_glyphs` of
    /// its own, running the graph on one ONNX Runtime session
    /// ([`SessionInference`]). Fails with [`SpanScorerError::Unpaired`] before
    /// loading the model when the export was trained against another
    /// grammar.
    ///
    /// [`SessionInference::load`] lazily initializes a process-global ONNX
    /// Runtime `Environment` (ONNX Runtime allows only one per process). Hosts
    /// that manage their own `ort::Environment` should supply a custom
    /// [`Inference`] backend via [`OnnxScorer::load_with`]. With the
    /// `ort-load-dynamic` feature enabled, the runtime `libonnxruntime` must
    /// be version `1.24.0+` (`api-24`).
    pub fn load(
        export: &Path,
        grammar: &GrammarFingerprint,
        unspeakable_glyphs: UnspeakableGlyphs,
        options: LoadOptions,
    ) -> Result<Self, SpanScorerError> {
        OnnxScorer::load_with(
            export,
            grammar,
            unspeakable_glyphs,
            options.tau,
            options.n_best,
            |source| Ok(Box::new(SessionInference::load(source, &options)?)),
        )
    }

    /// [`OnnxScorer::load`] with the inference backend `build` returns for
    /// the export's graph. `tau` overrides the export's threshold; `n_best`
    /// is the grammar's search, whose [`label_capacity`] a span carries where
    /// the export declares none.
    pub fn load_with(
        export: &Path,
        grammar: &GrammarFingerprint,
        unspeakable_glyphs: UnspeakableGlyphs,
        tau: Option<f64>,
        n_best: usize,
        build: impl FnOnce(&GraphSource<'_>) -> Result<Box<dyn Inference>, SpanScorerError>,
    ) -> Result<Self, SpanScorerError> {
        let contract = check_pairing(export, grammar)?;
        let tau = match tau.or(contract.tau) {
            Some(tau) if (0.0..=1.0).contains(&tau) => tau,
            Some(tau) => return Err(SpanScorerError::Threshold(tau)),
            None => {
                return Err(SpanScorerError::Contract {
                    path: export.join("io.json"),
                    message: "io.json ships no deference threshold".to_string(),
                });
            }
        };
        let masking: MaskingMarker = read_json(&export.join("fallback_tier_masking.json"))?;
        if masking.version != MASKING_VERSION {
            return Err(SpanScorerError::Contract {
                path: export.join("fallback_tier_masking.json"),
                message: format!(
                    "fallback-tier masking version {} is not {MASKING_VERSION}",
                    masking.version
                ),
            });
        }
        if masking.unknown_scheme_delta.is_some() {
            return Err(SpanScorerError::Contract {
                path: export.join("fallback_tier_masking.json"),
                message: "unknown_scheme_delta masks by one reading's rendering, \
                  which the span scorer does not apply"
                    .to_string(),
            });
        }
        let vocabulary = Vocabulary::from_file(
            read_json(&export.join("label_components.json"))?,
            &export.join("label_components.json"),
        )?;
        let component_training_counts: HashMap<String, u64> =
            read_json(&export.join("component_training_counts.json"))?;

        let mut tokenizer =
            tokenizers::Tokenizer::from_file(export.join("tokenizer").join("tokenizer.json"))
                .map_err(|error| SpanScorerError::Tokenizer(error.to_string()))?;
        tokenizer
            .with_truncation(Some(tokenizers::TruncationParams {
                max_length: MAXIMUM_SEQUENCE_LENGTH,
                strategy: tokenizers::TruncationStrategy::LongestFirst,
                stride: 0,
                direction: tokenizers::TruncationDirection::Right,
            }))
            .map_err(|error| SpanScorerError::Tokenizer(error.to_string()))?;
        tokenizer.with_padding(None);
        let pad_id = tokenizer
            .token_to_id("[PAD]")
            .ok_or_else(|| SpanScorerError::Tokenizer("tokenizer has no [PAD] token".to_string()))?
            as i64;

        let inference = build(&GraphSource {
            graph: &export.join("span_scorer.onnx"),
            pad_id,
            labels: contract.label_capacity.unwrap_or(label_capacity(n_best)),
        })?;

        let version = export
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("span_scorer")
            .to_string();
        Ok(OnnxScorer {
            vocabulary,
            tokenizer,
            inference,
            deference: Deference {
                tau,
                component_training_counts,
                unspeakable_glyphs,
            },
            grammar_fingerprint: *grammar,
            version,
            pad_id,
            judged: JudgedSpans::Every,
        })
    }

    /// This span scorer, judging the spans `judged` selects.
    pub fn with_judged_spans(mut self, judged: JudgedSpans) -> Self {
        self.judged = judged;
        self
    }

    /// The fingerprint of the grammar this span scorer scores.
    pub fn grammar_fingerprint(&self) -> &GrammarFingerprint {
        &self.grammar_fingerprint
    }

    /// The deference threshold in force.
    pub fn tau(&self) -> f64 {
        self.deference.tau
    }

    /// The export's identity: its directory name.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The tokenizer's pad token id.
    pub fn pad_id(&self) -> i64 {
        self.pad_id
    }

    /// The most labels a span carries to the model
    /// ([`Inference::label_capacity`]).
    pub fn label_capacity(&self) -> usize {
        self.inference.label_capacity()
    }

    /// The component vocabulary.
    pub fn vocabulary(&self) -> &Vocabulary {
        &self.vocabulary
    }

    /// Tokenize one sentence.
    pub fn encode_sentence(&self, text: &str) -> Result<SentenceEncoding, SpanScorerError> {
        let encoding = self
            .tokenizer
            .encode_char_offsets(text, true)
            .map_err(|error| SpanScorerError::Tokenizer(error.to_string()))?;
        Ok(SentenceEncoding {
            input_ids: encoding.get_ids().iter().map(|id| *id as i64).collect(),
            offsets: encoding.get_offsets().to_vec(),
            special: encoding
                .get_special_tokens_mask()
                .iter()
                .map(|mask| *mask != 0)
                .collect(),
            chars: text.chars().collect(),
        })
    }

    /// Per sentence of `batches`, per span, its logits over the span's own
    /// labels, from the inference backend.
    pub fn infer(&self, batches: Vec<SpanBatch>) -> Result<Vec<Vec<Vec<f32>>>, SpanScorerError> {
        self.inference.infer(batches)
    }

    /// Decide one span from its logits under this span scorer's deference rules.
    pub fn decide(
        &self,
        features: &SpanFeatures,
        logits: &[f32],
        candidates: &[CandidateInput],
    ) -> SpanDecision {
        decide(&self.deference, features, logits, candidates)
    }

    /// The model's judgement of every span of one sentence, into `scored`:
    /// the spans with at least two candidates that featurize, and that
    /// [`JudgedSpans`] selects, are run together, in one call of the
    /// inference backend; a span whose candidates do not encode records its
    /// [`ScorerFailure::Encoding`], one the model's length cuts off its
    /// [`ScorerFailure::Truncated`], every span of a sentence the tokenizer
    /// cannot read that needs the model its [`ScorerFailure::Tokenizer`], and
    /// every other span keeps the grammar's choice with no model judgement. `reached` names the spans that reached
    /// the model's input, the spans an inference failure leaves to the
    /// grammar's choice.
    fn judge_spans_inner(
        &self,
        spans: &[(SpanContext<'_>, &[Candidate])],
        scored: &mut [Option<Scored>],
        reached: &mut Vec<usize>,
    ) -> Result<(), SpanScorerError> {
        // The sentence's encoding, once a span needs it, or the tokenizer's
        // error where it cannot read it.
        let mut sentence: Option<Result<SentenceEncoding, String>> = None;
        // Per scorable span: its index in `spans`, its candidate inputs and
        // its features.
        let mut scorable: Vec<(usize, Vec<CandidateInput>, SpanFeatures)> = Vec::new();
        for (index, (context, candidates)) in spans.iter().enumerate() {
            // Single-candidate regions never reach the model.
            if candidates.len() < 2 {
                continue;
            }
            let inputs: Vec<CandidateInput> = candidates
                .iter()
                .map(|candidate| {
                    let wire = to_quark(&candidate.node);
                    let spoken = (context.speak)(&candidate.node).ok();
                    CandidateInput {
                        speakable: spoken.is_some(),
                        spoken,
                        weight: candidate.source.grammar_weight,
                        rank: candidate.source.grammar_rank,
                        wire,
                    }
                })
                .collect();
            if let JudgedSpans::SpokenDifferently { respoken } = self.judged
                && spoken_alike(&inputs)
                && !candidates.iter().any(|candidate| respoken(&candidate.node))
            {
                continue;
            }
            let encoding = match sentence.get_or_insert_with(|| {
                self.encode_sentence(context.input)
                    .map_err(|error| error.to_string())
            }) {
                Ok(encoding) => encoding,
                Err(cause) => {
                    let failure = ScorerFailure::Tokenizer {
                        cause: cause.clone(),
                    };
                    scored[index] = Some(grammar_choice(candidates, Some(failure)));
                    continue;
                }
            };
            // An unscorable span: the grammar's choice stands, no model ran.
            match featurize_span(
                encoding,
                context.range,
                &inputs,
                &self.vocabulary,
                self.inference.label_capacity(),
            ) {
                Ok(features) => {
                    reached.push(index);
                    scorable.push((index, inputs, features));
                }
                Err(reason) => {
                    let failure = match reason {
                        SkipReason::EncodingFailure => Some(ScorerFailure::Encoding),
                        SkipReason::Truncated => Some(ScorerFailure::Truncated),
                        SkipReason::NoCandidates
                        | SkipReason::SingleLabel
                        | SkipReason::ChosenFallbackTier => None,
                    };
                    scored[index] = Some(grammar_choice(candidates, failure));
                }
            }
        }
        if let Some(sentence) = sentence
            .and_then(Result::ok)
            .filter(|_| !scorable.is_empty())
        {
            let batch = SpanBatch {
                sentence,
                spans: scorable
                    .iter()
                    .map(|(_, _, features)| features.clone())
                    .collect(),
            };
            let logits = self
                .infer(vec![batch])?
                .into_iter()
                .next()
                .ok_or_else(|| SpanScorerError::Inference("no logits".to_string()))?;
            if logits.len() != scorable.len() {
                return Err(SpanScorerError::Inference(format!(
                    "{} logits rows for {} spans",
                    logits.len(),
                    scorable.len()
                )));
            }
            // Each span's own labels carry a finite logit apiece; padding never
            // reaches here.
            if let Some(((_, _, features), row)) =
                scorable
                    .iter()
                    .zip(&logits)
                    .find(|((_, _, features), row)| {
                        row.len() != features.slots.len()
                            || !row.iter().all(|logit| logit.is_finite())
                    })
            {
                return Err(SpanScorerError::Inference(format!(
                    "logits {row:?} for a span of {} labels",
                    features.slots.len()
                )));
            }
            for ((index, inputs, features), logits) in scorable.iter().zip(logits) {
                let candidates = spans[*index].1;
                let decision = self.decide(features, &logits, inputs);
                let probabilities: Vec<Option<f64>> = features
                    .candidate_slot
                    .iter()
                    .map(|slot| slot.map(|slot| f64::from(decision.probabilities[slot])))
                    .collect();
                let scores = match decision.deferral {
                    None => (0..candidates.len())
                        .map(|candidate| {
                            if candidate == decision.serving_candidate {
                                1.0
                            } else {
                                0.0
                            }
                        })
                        .collect(),
                    Some(_) => grammar_weight_scores(candidates),
                };
                scored[*index] = Some(Scored {
                    scores,
                    model: Some(ModelJudgement {
                        version: self.version.clone(),
                        probabilities,
                        accepted: match decision.deferral {
                            None => Some(decision.serving_candidate),
                            Some(_) => None,
                        },
                        probability: f64::from(decision.max_probability),
                        deferral: decision.deferral,
                    }),
                    failure: None,
                });
            }
        }
        Ok(())
    }
}

/// The grammar's choice of a span the model did not judge, with the
/// failure that kept it from judging, where one did.
fn grammar_choice(candidates: &[Candidate], failure: Option<ScorerFailure>) -> Scored {
    Scored {
        scores: grammar_weight_scores(candidates),
        model: None,
        failure,
    }
}

impl Scorer for OnnxScorer {
    fn score(&self, context: SpanContext<'_>, candidates: &[Candidate]) -> Vec<f64> {
        self.judge(context, candidates).scores
    }

    fn judge(&self, context: SpanContext<'_>, candidates: &[Candidate]) -> Scored {
        self.judge_spans(&[(context, candidates)])
            .pop()
            .expect("one judgement per span")
    }

    fn judge_spans(&self, spans: &[(SpanContext<'_>, &[Candidate])]) -> Vec<Scored> {
        let mut scored: Vec<Option<Scored>> = vec![None; spans.len()];
        let mut reached = Vec::new();
        if let Err(error) = self.judge_spans_inner(spans, &mut scored, &mut reached) {
            // An inference failure never fails a span: the grammar's choice
            // stands and each span that reached the model records the failure
            // and its cause.
            let cause = error.to_string();
            for index in reached {
                let failure = ScorerFailure::Inference {
                    cause: cause.clone(),
                };
                scored[index] = Some(grammar_choice(spans[index].1, Some(failure)));
            }
        }
        scored
            .into_iter()
            .zip(spans)
            .map(|(scored, (_, candidates))| {
                scored.unwrap_or_else(|| grammar_choice(candidates, None))
            })
            .collect()
    }

    fn name(&self) -> &str {
        &self.version
    }
}
