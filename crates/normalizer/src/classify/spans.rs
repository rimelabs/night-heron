//! Each region's span: its drawn candidates made the span's candidates,
//! wording variants merged, judged by the scorer and decided.

use super::candidates::{Drawn, Unread, mark_roles, marked_items};
use super::refusal::Refusal;
use super::search::{Alone, Run};
use super::{MergedRegion, refusal};
use crate::error::Error;
use crate::grammar::Grammar;
use crate::scorer::{ModelJudgement, Scored, SpanContext, choose};
use ::night_heron_quark as quark;
use night_heron_structure::catalogue::Catalogues;
use night_heron_structure::distance::{DistanceInKind, distance_in_kind};
use night_heron_structure::envelope::*;
use night_heron_structure::marshal::{Strictness, from_quark, to_quark};
use night_heron_structure::node::Node;
use night_heron_structure::signature::signature;

/// Each region's span: its candidates (`drawn`), of those that say the same
/// words the cheapest alone, so that the scorer chooses between readings
/// that sound different, judged in one scorer call for the sentence and
/// decided. The scorer reads a region in its sentence, one read `alone` in
/// the sentence it was cut from.
pub(super) fn decide_regions(
    run: &mut Run<'_>,
    sentence: &str,
    alone: Option<Alone<'_>>,
    merged: &[MergedRegion<'_>],
    drawn: Vec<Vec<Drawn>>,
) -> Result<Vec<AnalyzedSpan>, Error> {
    let grammar = run.grammar;
    let spoken = &run.spoken;
    let linearization = run.linearization;
    let speak = |node: &Node| spoken.speak(node, &grammar.verbalizer, linearization);
    // No draft for a directive.
    let mut drafted: Vec<Option<(Vec<Candidate>, Vec<SpanDiagnostic>)>> =
        Vec::with_capacity(merged.len());
    for ((_, found), drawn) in merged.iter().zip(drawn) {
        if found.is_some() {
            drafted.push(None);
            continue;
        }
        let (mut candidates, mut diagnostics) = span_candidates(grammar, drawn)?;
        refusal::merge_same_spoken(
            &mut candidates,
            &mut diagnostics,
            run.linearization,
            |node| speak(node).ok(),
        );
        drafted.push(Some((candidates, diagnostics)));
    }
    let (input, offset) = match alone {
        Some(Alone {
            sentence, offset, ..
        }) => (sentence, offset),
        None => (sentence, 0),
    };
    let judged: Vec<(SpanContext<'_>, &[Candidate])> = merged
        .iter()
        .zip(&drafted)
        .filter_map(|((region, _), drafted)| {
            let (candidates, _) = drafted.as_ref()?;
            let context = SpanContext {
                input,
                text: region.slice(sentence),
                range: CodepointRange::new(region.start + offset, region.end + offset),
                speak: &speak,
            };
            Some((context, candidates.as_slice()))
        })
        .collect();
    let started = std::time::Instant::now();
    let mut scored = run.scorer.judge_spans(&judged).into_iter();
    run.timings.score_us += started.elapsed().as_micros() as u64;
    drop(judged);
    let mut spans = Vec::with_capacity(merged.len());
    for ((region, found), drafted) in merged.iter().zip(drafted) {
        spans.push(match (found, drafted) {
            (Some(found), _) => directive_span(found),
            (None, Some((candidates, diagnostics))) => {
                let scored = scored.next().expect("one judgement per analyzed region");
                run.failures.extend(scored.failure.clone());
                decide_span(*region, candidates, diagnostics, scored)
            }
            (None, None) => unreachable!("every analyzed region is drafted"),
        });
    }
    Ok(spans)
}

/// Whether any piece of the candidate is an analysis (not plain text).
fn is_analysis(node: &Node) -> bool {
    pieces(node)
        .iter()
        .any(|piece| matches!(piece, Piece::Analysis(_)))
}

/// Merge the wording hints of `other` into `into`, per attribute name: a
/// name `into` lacks is imported whole (a deliberate repeated-attribute
/// `Free` stays `Free`); a name already present keeps `into`'s hint
/// untouched; unioning the values would fabricate a cross-candidate `Free`
/// neither cue asserted. `span_candidates` merges only variants that do
/// not disagree (`hints_disagree`): variants giving the `language` hint, or
/// an attribute of [`RIVAL_ATTRIBUTE_TABLE`], different values stay
/// rivals. Candidates arrive cheapest first (the
/// `Transducer::n_best` contract, both backends). The roles of `into`'s
/// marks ([`marked_items`]), which the wire does not carry, are kept. A
/// merge that does not marshal is the error, naming why, and leaves `into`
/// as it was.
pub(super) fn merge_wording(into: &mut Node, other: &Node) -> Result<(), String> {
    let marked = marked_items(into);
    let mut wire = to_quark(into);
    // Names `into` carried BEFORE the merge: checking against this snapshot
    // (not the growing member list) lets a missing name's repeated members
    // all come across, so an imported `Free` stays `Free`.
    let original: Vec<String> = wire
        .members
        .iter()
        .filter_map(|member| match member {
            quark::Member::Attribute { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    for member in to_quark(other).members {
        if matches!(
          &member,
          quark::Member::Attribute { name, .. } if !original.contains(name)
        ) {
            wire.members.push(member);
        }
    }
    *into = from_quark(&wire, Strictness::Lenient)
        .map(|node| mark_roles(node, &marked))
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Hints keyed as [`hints`] keys them.
type Hints = std::collections::BTreeMap<String, Vec<Vec<u8>>>;

/// The table of a grammar's tables file whose keys are the attributes that
/// say a reading differently enough to keep it a candidate of its own
/// (`number`: "a sixty watt bulb" beside "sixty watts"), whatever its
/// class.
pub const RIVAL_ATTRIBUTE_TABLE: &str = "rival_attribute_table";

/// The hints of a node's tree that keep wording variants apart: its
/// `language` hints, and those of the attributes of
/// [`RIVAL_ATTRIBUTE_TABLE`].
#[derive(Default)]
pub(super) struct RivalHints {
    language: Hints,
    rival: Hints,
}

/// The [`RivalHints`] of `node`'s tree.
pub(super) fn rival_hints(node: &Node, catalogues: &Catalogues) -> RivalHints {
    let mut out = RivalHints::default();
    for (key, values) in hints(&to_quark(node)) {
        let name = key.rsplit('~').next().unwrap_or_default();
        if name == "language" {
            out.language.insert(key, values);
        } else if catalogues.class_of(RIVAL_ATTRIBUTE_TABLE, name).is_some() {
            out.rival.insert(key, values);
        }
    }
    out
}

/// Whether two wording variants stay candidates of their own for the
/// scorer to choose between, instead of the dearer one merging into the
/// cheaper: where they give the `language` hint different values anywhere
/// in their trees (`~language en` against `~language ja` on the
/// `Identifier` inside a region's `Sequence`: `A スリー`, `A さん`), or where
/// one gives an attribute of [`RIVAL_ATTRIBUTE_TABLE`] the other lacks or
/// gives another value (`~number singular` against none: "sixty watt",
/// "sixty watts"). Variants that differ in any other hint merge.
pub(super) fn hints_disagree(left: &RivalHints, right: &RivalHints) -> bool {
    left.rival != right.rival
        || left
            .language
            .iter()
            .any(|(key, values)| right.language.get(key).is_some_and(|other| other != values))
}

/// A wire tree's hints, keyed by the path of fields to their node (the
/// field's name and its index among the node's fields of that name) and
/// the hint's name.
fn hints(node: &quark::Node) -> std::collections::BTreeMap<String, Vec<Vec<u8>>> {
    fn walk(
        node: &quark::Node,
        path: &str,
        out: &mut std::collections::BTreeMap<String, Vec<Vec<u8>>>,
    ) {
        let mut field_counts: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        for member in &node.members {
            match member {
                quark::Member::Attribute { name, text } => {
                    out.entry(format!("{path}~{name}"))
                        .or_default()
                        .push(text.clone());
                }
                quark::Member::Field {
                    name,
                    value: quark::Value::Node(child),
                } => {
                    let count = field_counts.entry(name.as_str()).or_default();
                    walk(child, &format!("{path}@{name}{count}/"), out);
                    *count += 1;
                }
                quark::Member::Field { .. } => {}
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(node, "", &mut out);
    out
}

/// One region's candidates: the drawn candidates no rule refuses, wording
/// variants merged, with their grammar priors; each refused one becomes a
/// diagnostic naming its [`Refusal`] (or, a grammar defect, fails the
/// sentence under `strict_candidates`: [`Refusal::is_grammar_defect`]). A
/// variant whose merge does not marshal is refused as [`Refusal::Schema`].
pub(super) fn span_candidates(
    grammar: &Grammar,
    drawn: Vec<Drawn>,
) -> Result<(Vec<Candidate>, Vec<SpanDiagnostic>), Error> {
    let mut candidates: Vec<Candidate> = Vec::new();
    // Each candidate's hints that keep variants apart, read once.
    let catalogues = grammar.catalogues();
    let mut candidate_hints: Vec<RivalHints> = Vec::new();
    let mut span_diagnostics = Vec::new();
    for drawn in drawn {
        let rendering = drawn.rendering;
        let refuse = |refusal: Refusal,
                      reason: String,
                      diagnostics: &mut Vec<SpanDiagnostic>|
         -> Result<(), Error> {
            if grammar.config.strict_candidates && refusal.is_grammar_defect() {
                return Err(Error::InvalidCandidate {
                    rendering: rendering.clone(),
                    reason: format!("{}: {reason}", refusal.name()),
                });
            }
            diagnostics.push(refusal.diagnostic(rendering.clone(), &reason));
            Ok(())
        };
        let node = match drawn.node {
            Ok(node) => node,
            Err(Unread::Refused(refusal)) => {
                refuse(
                    refusal,
                    format!("path {}", drawn.rank),
                    &mut span_diagnostics,
                )?;
                continue;
            }
            Err(Unread::Schema(error)) => {
                refuse(Refusal::Schema, error, &mut span_diagnostics)?;
                continue;
            }
        };
        if !drawn.violations.is_empty() {
            let reasons: Vec<String> = drawn
                .violations
                .iter()
                .map(|v| format!("{}: {}", v.code, v.message))
                .collect();
            refuse(
                Refusal::StructuralRule,
                reasons.join("; "),
                &mut span_diagnostics,
            )?;
            continue;
        }
        // Merge wording variants and exact duplicates
        // ([`Refusal::SameReading`]).
        let mut merged = false;
        let rival = rival_hints(&node, catalogues);
        for (existing, existing_hints) in candidates.iter_mut().zip(candidate_hints.iter_mut()) {
            match distance_in_kind(&existing.node, &node) {
                DistanceInKind::Identical => {
                    merged = true;
                    break;
                }
                DistanceInKind::Wording if !hints_disagree(existing_hints, &rival) => {
                    if let Err(reason) = merge_wording(&mut existing.node, &node) {
                        // The grammar gave two wordings of one reading hints that do
                        // not go together: a defect of the candidate, as one that does
                        // not marshal is.
                        merged = true;
                        refuse(
                            Refusal::Schema,
                            format!("its wording does not merge: {reason}"),
                            &mut span_diagnostics,
                        )?;
                        break;
                    }
                    existing.signature = signature(&existing.node);
                    // The merge may bring a hint the candidate lacked.
                    *existing_hints = rival_hints(&existing.node, catalogues);
                    merged = true;
                    break;
                }
                _ => {}
            }
        }
        if merged {
            continue;
        }
        let tier = if is_analysis(&node) {
            CandidateTier::Analysis
        } else {
            CandidateTier::WrittenResidue
        };
        candidate_hints.push(rival);
        candidates.push(Candidate {
            signature: signature(&node),
            node,
            source: CandidateSource {
                tier,
                grammar_weight: drawn.weight,
                grammar_weight_delta: 0.0,
                grammar_rank: drawn.rank,
                rows: drawn.rows,
            },
            prior: 0.0,
            model_score: None,
        });
    }

    // Deltas and priors.
    let best_weight = candidates
        .iter()
        .map(|candidate| candidate.source.grammar_weight)
        .fold(f64::INFINITY, f64::min);
    let mut total = 0.0;
    for candidate in candidates.iter_mut() {
        candidate.source.grammar_weight_delta = candidate.source.grammar_weight - best_weight;
        candidate.prior = (-candidate.source.grammar_weight_delta).exp();
        total += candidate.prior;
    }
    if total > 0.0 {
        for candidate in candidates.iter_mut() {
            candidate.prior /= total;
        }
    }

    Ok((candidates, span_diagnostics))
}

/// One region's decision from the scorer's judgement of its candidates:
/// the candidate the scores choose, which is the grammar's choice wherever
/// the model defers.
fn decide_span(
    region: CodepointRange,
    mut candidates: Vec<Candidate>,
    span_diagnostics: Vec<SpanDiagnostic>,
    scored: Scored,
) -> AnalyzedSpan {
    let scores = scored.scores;
    if let Some(model) = &scored.model {
        for (candidate, probability) in candidates.iter_mut().zip(&model.probabilities) {
            candidate.model_score = *probability;
        }
    }
    let chosen = choose(&candidates, &scores);
    let decision = match chosen {
        None => Decision {
            status: DecisionStatus::Deferred {
                reason: "no valid candidate".into(),
            },
            chosen: None,
            decider: Decider::GrammarDefault,
            margin: None,
            nearest_rival: None,
        },
        Some(index) => {
            let (margin, nearest_rival) = rival(&candidates, &scores, index);
            // The model decided iff its accepted choice is what the score
            // vector selected (an accepting model returns a one-hot vector,
            // so this holds by construction). A deferring model returns the
            // grammar-weight vector: the grammar's choice stands and the
            // deferral that kept it is the decider.
            let decider = match &scored.model {
                Some(model) if model.accepted == Some(index) => Decider::Model {
                    version: model.version.clone(),
                    probability: model.probability,
                },
                Some(ModelJudgement {
                    accepted: None,
                    deferral: Some(deferral),
                    ..
                }) => Decider::DeferralPolicy {
                    policy: DeferralPolicy::Model(*deferral),
                },
                _ => Decider::GrammarDefault,
            };
            Decision {
                status: if candidates.len() == 1 {
                    DecisionStatus::Uncontested
                } else {
                    DecisionStatus::Settled
                },
                chosen: Some(index),
                decider,
                margin,
                nearest_rival,
            }
        }
    };
    AnalyzedSpan {
        range: region,
        candidates,
        decision,
        outcome: Outcome::Pending,
        links: Vec::new(),
        diagnostics: span_diagnostics,
    }
}

/// The runner-up to the chosen candidate under `scores` (ties to the
/// grammar's rank), as the decision records it: the chosen score's margin
/// over it, and how far it is in kind.
pub(crate) fn rival(
    candidates: &[Candidate],
    scores: &[f64],
    chosen: usize,
) -> (Option<f64>, Option<NearestRival>) {
    let rival = (0..candidates.len())
        .filter(|other| *other != chosen)
        .min_by(|&a, &b| {
            scores[b].total_cmp(&scores[a]).then_with(|| {
                candidates[a]
                    .source
                    .grammar_rank
                    .cmp(&candidates[b].source.grammar_rank)
            })
        });
    (
        rival.map(|rival| scores[chosen] - scores[rival]),
        rival.map(|rival| NearestRival {
            candidate: rival,
            distance: distance_in_kind(&candidates[chosen].node, &candidates[rival].node),
        }),
    )
}

/// A directive's span: one candidate, uncontested, decided by nobody — the
/// bypass never calls the scorer, so `Decider::GrammarDefault` records that
/// the writer's own markup decided it.
pub(super) fn directive_span(found: &crate::directive::Directive) -> AnalyzedSpan {
    let wire = &found.node;
    let (candidates, decision) = match from_quark(wire, Strictness::Strict) {
        Ok(node) => (
            vec![Candidate {
                signature: signature(&node),
                node,
                source: CandidateSource {
                    tier: CandidateTier::Directive,
                    grammar_weight: 0.0,
                    grammar_weight_delta: 0.0,
                    grammar_rank: 0,
                    rows: Some(Vec::new()),
                },
                prior: 1.0,
                model_score: None,
            }],
            Decision {
                status: DecisionStatus::Uncontested,
                chosen: Some(0),
                decider: Decider::GrammarDefault,
                margin: None,
                nearest_rival: None,
            },
        ),
        Err(error) => (
            Vec::new(),
            Decision {
                status: DecisionStatus::Deferred {
                    reason: error.to_string(),
                },
                chosen: None,
                decider: Decider::GrammarDefault,
                margin: None,
                nearest_rival: None,
            },
        ),
    };
    AnalyzedSpan {
        range: found.range,
        candidates,
        decision,
        outcome: Outcome::Pending,
        links: Vec::new(),
        diagnostics: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
