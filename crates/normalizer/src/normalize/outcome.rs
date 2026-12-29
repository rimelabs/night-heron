//! Each span's outcome: the chosen candidate's spoken words, or the
//! sentence's written text where it is not spoken, and the outcomes the
//! grammar's own choice would give ([`grammar_choice_respoken`]).

use super::joining_rules::Linearization;
use super::linearize::linearize;
use crate::classify::{SpokenForms, Timings};
use crate::error::Error;
use crate::grammar::Grammar;
use crate::verbalizer::Verbalizer;
use night_heron_structure::catalogue::Catalogues;
use night_heron_structure::envelope::*;

/// For each span, the index of its `Span` token in the sentence layer;
/// an analysis with a span no token names, or a token naming no span, is
/// malformed.
pub(super) fn span_tokens(analysis: &SentenceAnalysis) -> Result<Vec<usize>, Error> {
    let mut indices = vec![None; analysis.spans.len()];
    for (index, token) in analysis.tokens.iter().enumerate() {
        if let SentenceToken::Span { span_index, .. } = token {
            let slot = indices.get_mut(*span_index).ok_or_else(|| {
                Error::MalformedAnalysis(format!(
                    "token {index} names span {span_index} of {}",
                    analysis.spans.len()
                ))
            })?;
            *slot = Some(index);
        }
    }
    indices
        .into_iter()
        .enumerate()
        .map(|(span, token)| {
            token.ok_or_else(|| Error::MalformedAnalysis(format!("no token names span {span}")))
        })
        .collect()
}

/// The chosen candidate's spoken words, attributed to `source_token`, or
/// why it cannot be spoken; a form the analysis already `spoken` is reused.
pub(super) fn spoken_outcome(
    verbalizer: &Verbalizer,
    linearization: Linearization<'_>,
    spoken: &SpokenForms,
    span: &AnalyzedSpan,
    source_token: usize,
    timings: &mut Timings,
) -> Result<Outcome, UnverbalizableReason> {
    let candidate = span.chosen().ok_or(UnverbalizableReason::Marshal {
        message: "no valid candidate".into(),
    })?;
    let started = std::time::Instant::now();
    let spoken = spoken
        .speak_marked(&candidate.node, verbalizer, linearization)
        .map(|marked| {
            verbalizer
                .letter_style
                .render(&marked, verbalizer.catalogues())
        });
    timings.verbalize_us += started.elapsed().as_micros() as u64;
    Ok(Outcome::Spoken {
        words: spoken?
            .split_whitespace()
            .map(|word| SpokenWord {
                text: word.to_string(),
                source_token,
                pause_after: PauseHint::None,
            })
            .collect(),
    })
}

/// The linearization of `catalogues`, the time it takes to read counted as
/// verbalization (`Timings::verbalize_us`).
pub(super) fn timed_linearization<'a>(
    catalogues: &'a Catalogues,
    timings: &mut Timings,
) -> Linearization<'a> {
    let started = std::time::Instant::now();
    let linearization = Linearization::of(catalogues);
    timings.verbalize_us += started.elapsed().as_micros() as u64;
    linearization
}

/// A model-scored sentence respoken with the grammar's own choices.
#[derive(Debug, Clone, PartialEq)]
pub struct GrammarRespoken {
    /// The sentence as the grammar alone would have spoken it.
    pub text: String,
    /// The analysis with the grammar choices decided and re-verbalized.
    pub analysis: SentenceAnalysis,
    /// Spans where the model's decision differed from the grammar's.
    pub overridden_spans: u32,
}

/// What the grammar alone would have said of `analysis`: every span a
/// model decided ([`Decider::Model`]) decided again by grammar weight
/// ([`crate::scorer::grammar_weight_scores`]), and the sentence spoken
/// again where a choice differs. A span the grammar's choice cannot
/// speak keeps its written form ([`FallbackPolicy::ShipWrittenForm`]),
/// whatever the grammar's fallback policy.
///
/// # Errors
///
/// [`Error::MalformedAnalysis`] for a malformed analysis.
pub fn grammar_choice_respoken(
    grammar: &Grammar,
    analysis: &SentenceAnalysis,
    timings: &mut Timings,
) -> Result<GrammarRespoken, Error> {
    let mut copy = analysis.clone();
    let mut overridden = 0;
    let linearization = timed_linearization(grammar.catalogues(), timings);
    let span_tokens = span_tokens(&copy)?;
    for (index, span) in copy.spans.iter_mut().enumerate() {
        if !matches!(span.decision.decider, Decider::Model { .. }) {
            continue;
        }
        let scores = crate::scorer::grammar_weight_scores(&span.candidates);
        let grammar_choice = crate::scorer::choose(&span.candidates, &scores);
        if grammar_choice == span.decision.chosen {
            continue; // the model agreed with the grammar
        }
        overridden += 1;
        let (margin, nearest_rival) = match grammar_choice {
            Some(chosen) => crate::classify::rival(&span.candidates, &scores, chosen),
            None => (None, None),
        };
        span.decision.chosen = grammar_choice;
        span.decision.decider = Decider::GrammarDefault;
        span.decision.margin = margin;
        span.decision.nearest_rival = nearest_rival;
        span.outcome = match spoken_outcome(
            &grammar.verbalizer,
            linearization,
            &SpokenForms::default(),
            span,
            span_tokens[index],
            timings,
        ) {
            Ok(outcome) => outcome,
            // A diagnostic rendering never refuses: the written form ships.
            Err(reason) => Outcome::Unverbalizable {
                reason,
                policy_applied: FallbackPolicy::ShipWrittenForm,
            },
        };
    }
    let text = linearize(&copy, linearization);
    Ok(GrammarRespoken {
        text,
        analysis: copy,
        overridden_spans: overridden,
    })
}
