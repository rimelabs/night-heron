//! A span's features: the sentence's subwords over the span and, per
//! unique label, its components, weight delta, grammar-choice flag and
//! normalized rank ([`featurize_span`]).

use super::super::components::{EncodedLabel, encode};
use super::contract::Vocabulary;
use night_heron_structure::envelope::CodepointRange;

/// One candidate as the featurizer sees it.
#[derive(Debug, Clone)]
pub struct CandidateInput {
    /// The candidate's quark rendering (`to_quark(node)`).
    pub wire: night_heron_quark::Node,
    /// Whether the grammar can speak it.
    pub speakable: bool,
    /// The region-level spoken form, when the grammar can speak it. The
    /// glyph guard compares the bearer's against the grammar choice's.
    pub spoken: Option<String>,
    /// The path's total weight.
    pub weight: f64,
    /// The sentence-level n-best rank.
    pub rank: u32,
}

/// A tokenized sentence: truncated at [`super::MAXIMUM_SEQUENCE_LENGTH`], with
/// code point offsets.
#[derive(Debug, Clone)]
pub struct SentenceEncoding {
    /// Token ids, specials included, truncated.
    pub input_ids: Vec<i64>,
    pub(super) offsets: Vec<(usize, usize)>,
    pub(super) special: Vec<bool>,
    pub(super) chars: Vec<char>,
}

impl SentenceEncoding {
    /// `length` copies of token 0 with no offsets: the largest sentence a
    /// backend will see, to build and warm it with.
    pub fn synthetic(length: usize) -> SentenceEncoding {
        SentenceEncoding {
            input_ids: vec![0; length],
            offsets: vec![(0, 0); length],
            special: vec![false; length],
            chars: Vec::new(),
        }
    }
}

/// Why a span was not scored; the grammar's choice stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// No candidates.
    NoCandidates,
    /// A candidate's rendering could not be encoded.
    EncodingFailure,
    /// Fewer than two unique labels survive masking.
    SingleLabel,
    /// The grammar-chosen label is masked as fallback tier.
    ChosenFallbackTier,
    /// No subword overlaps the span (the sentence was truncated before it).
    Truncated,
}

impl SkipReason {
    /// The stable name: `no_candidates`, `encoding_failure`,
    /// `single_label`, `chosen_fallback_tier`, `truncated`.
    pub fn name(self) -> &'static str {
        match self {
            SkipReason::NoCandidates => "no_candidates",
            SkipReason::EncodingFailure => "encoding_failure",
            SkipReason::SingleLabel => "single_label",
            SkipReason::ChosenFallbackTier => "chosen_fallback_tier",
            SkipReason::Truncated => "truncated",
        }
    }
}

/// One unique label (canonical) of a span.
#[derive(Debug, Clone)]
pub struct LabelSlot {
    /// The deduplication key.
    pub canonical: String,
    /// The representative rendering's components, untruncated (the
    /// component policy's training counts key on these).
    pub components: Vec<String>,
    /// Vocabulary ids of the representative rendering's components.
    pub component_ids: Vec<i64>,
    /// Preorder node indices, aligned with `component_ids`.
    pub segment_ids: Vec<i64>,
    /// The least weight delta among the label's bearers.
    pub weight_delta: f64,
    /// 1.0 on the grammar-chosen label, else 0.0.
    pub is_grammar_choice: f32,
    /// The least rank among the label's bearers over (candidates - 1),
    /// clipped at 1.
    pub rank_norm: f64,
}

/// A scorable span's model inputs.
#[derive(Debug, Clone)]
pub struct SpanFeatures {
    /// Subword indices overlapping the span.
    pub token_indices: Vec<usize>,
    /// Unique labels in candidate order.
    pub slots: Vec<LabelSlot>,
    /// The grammar-chosen label's slot.
    pub grammar_slot: usize,
    /// The grammar-chosen candidate (least weight, ties to least rank).
    pub grammar_candidate: usize,
    /// Per candidate: its label's slot; `None` when masked as fallback tier.
    pub candidate_slot: Vec<Option<usize>>,
    /// Per candidate: its canonical.
    pub candidate_canonicals: Vec<String>,
}

/// `SpanFeatures`, or the reason there are none.
pub type SpanFeaturization = Result<SpanFeatures, SkipReason>;

/// Unicode whitespace plus the `\x1c`–`\x1f` separators, which
/// `char::is_whitespace` excludes and the exporter's tokenizer offsets
/// treat as space.
fn is_offset_whitespace(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Fallback-tier flags: a candidate the grammar cannot speak is flagged,
/// unless every candidate would be, when none is.
pub fn fallback_tier_flags(candidates: &[CandidateInput]) -> Vec<bool> {
    let flags: Vec<bool> = candidates
        .iter()
        .map(|candidate| !candidate.speakable)
        .collect();
    if flags.iter().all(|flag| *flag) {
        vec![false; flags.len()]
    } else {
        flags
    }
}

/// The order of the grammar's choice: least weight, then least rank.
fn by_grammar(a: &(f64, u32), b: &(f64, u32)) -> std::cmp::Ordering {
    a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
}

/// Featurize one span of a tokenized sentence, with at most `capacity`
/// labels ([`super::Inference::label_capacity`]): past it, the grammar's choice
/// stays and the other labels go in the order of their best bearers by the
/// key of the grammar's choice (least weight, then least rank), and the
/// candidates of a label left out take none, as masked ones do. A capacity
/// below two leaves the model no choice: the span is not scored.
pub fn featurize_span(
    sentence: &SentenceEncoding,
    range: CodepointRange,
    candidates: &[CandidateInput],
    vocabulary: &Vocabulary,
    capacity: usize,
) -> SpanFeaturization {
    if candidates.is_empty() {
        return Err(SkipReason::NoCandidates);
    }
    if capacity < 2 {
        return Err(SkipReason::SingleLabel);
    }
    let masked_flags = fallback_tier_flags(candidates);
    let minimum_weight = candidates
        .iter()
        .map(|candidate| candidate.weight)
        .fold(f64::INFINITY, f64::min);

    // Canonicals; any encoding failure skips the span.
    let mut encoded: Vec<EncodedLabel> = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        match encode(&candidate.wire) {
            Ok(label) => encoded.push(label),
            Err(_) => return Err(SkipReason::EncodingFailure),
        }
    }

    // A label is masked only when every bearing candidate is flagged.
    let mut label_all_flagged: Vec<(&str, bool)> = Vec::new();
    for (index, label) in encoded.iter().enumerate() {
        match label_all_flagged
            .iter_mut()
            .find(|(canonical, _)| *canonical == label.canonical)
        {
            Some((_, flagged)) => *flagged = *flagged && masked_flags[index],
            None => {
                label_all_flagged.push((label.canonical.as_str(), masked_flags[index]));
            }
        }
    }
    let masked = |canonical: &str| {
        label_all_flagged
            .iter()
            .any(|(name, flagged)| *name == canonical && *flagged)
    };

    // Unique labels in candidate order; least delta and rank per label, and
    // the key of its best bearer.
    let mut slots: Vec<LabelSlot> = Vec::new();
    let mut slot_ranks: Vec<u32> = Vec::new();
    let mut slot_keys: Vec<(f64, u32)> = Vec::new();
    let mut candidate_slot: Vec<Option<usize>> = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let canonical = &encoded[index].canonical;
        if masked(canonical) {
            candidate_slot.push(None);
            continue;
        }
        let delta = candidate.weight - minimum_weight;
        match slots.iter().position(|slot| slot.canonical == *canonical) {
            Some(slot) => {
                slots[slot].weight_delta = slots[slot].weight_delta.min(delta);
                slot_ranks[slot] = slot_ranks[slot].min(candidate.rank);
                let key = (delta, candidate.rank);
                if by_grammar(&key, &slot_keys[slot]).is_lt() {
                    slot_keys[slot] = key;
                }
                candidate_slot.push(Some(slot));
            }
            None => {
                let (component_ids, segment_ids) = vocabulary.encode(&encoded[index]);
                candidate_slot.push(Some(slots.len()));
                slots.push(LabelSlot {
                    canonical: canonical.clone(),
                    components: encoded[index]
                        .components
                        .iter()
                        .map(|(_, component)| component.clone())
                        .collect(),
                    component_ids,
                    segment_ids,
                    weight_delta: delta,
                    is_grammar_choice: 0.0,
                    rank_norm: 0.0,
                });
                slot_ranks.push(candidate.rank);
                slot_keys.push((delta, candidate.rank));
            }
        }
    }
    if slots.len() < 2 {
        return Err(SkipReason::SingleLabel);
    }

    // The grammar's choice: least weight, ties to least rank, as
    // `super::choose` decides over the grammar-weight scores.
    let grammar_candidate = (0..candidates.len())
        .min_by(|&a, &b| {
            let key = |index: usize| (candidates[index].weight, candidates[index].rank);
            by_grammar(&key(a), &key(b))
        })
        .expect("candidates is non-empty");
    let Some(grammar_slot) = candidate_slot[grammar_candidate] else {
        return Err(SkipReason::ChosenFallbackTier);
    };
    slots[grammar_slot].is_grammar_choice = 1.0;
    if slots.len() > capacity {
        let mut order: Vec<usize> = (0..slots.len())
            .filter(|&slot| slot != grammar_slot)
            .collect();
        order.sort_by(|&a, &b| by_grammar(&slot_keys[a], &slot_keys[b]));
        let mut kept = vec![false; slots.len()];
        kept[grammar_slot] = true;
        for &slot in order.iter().take(capacity - 1) {
            kept[slot] = true;
        }
        let renumbered: Vec<Option<usize>> = kept
            .iter()
            .scan(0, |next, &kept| {
                let slot = kept.then_some(*next);
                *next += usize::from(kept);
                Some(slot)
            })
            .collect();
        for slot in candidate_slot.iter_mut() {
            *slot = slot.and_then(|old| renumbered[old]);
        }
        let mut index = 0;
        slots.retain(|_| {
            index += 1;
            kept[index - 1]
        });
        let mut index = 0;
        slot_ranks.retain(|_| {
            index += 1;
            kept[index - 1]
        });
    }
    let grammar_slot = candidate_slot[grammar_candidate]
        .expect("the grammar's choice keeps its label: it is never cut");
    let rank_denominator = 1.0_f64.max(candidates.len() as f64 - 1.0);
    for (slot, rank) in slots.iter_mut().zip(&slot_ranks) {
        slot.rank_norm = 1.0_f64.min(f64::from(*rank) / rank_denominator);
    }

    // The span token mask: subwords overlapping the span's code points,
    // leading whitespace of a subword clipped.
    let mut token_indices = Vec::new();
    for (token_index, ((start, end), is_special)) in
        sentence.offsets.iter().zip(&sentence.special).enumerate()
    {
        if *is_special || start == end {
            continue;
        }
        let mut clipped_start = *start;
        while clipped_start < *end
            && sentence
                .chars
                .get(clipped_start)
                .is_some_and(|c| is_offset_whitespace(*c))
        {
            clipped_start += 1;
        }
        if clipped_start.max(range.start) < (*end).min(range.end) {
            token_indices.push(token_index);
        }
    }
    if token_indices.is_empty() {
        return Err(SkipReason::Truncated);
    }

    Ok(SpanFeatures {
        token_indices,
        slots,
        grammar_slot,
        grammar_candidate,
        candidate_slot,
        candidate_canonicals: encoded.into_iter().map(|label| label.canonical).collect(),
    })
}
