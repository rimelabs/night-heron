//! The ambiguity envelope: every candidate of every span, the decision and
//! its provenance, and the per-span verbalization outcome.

use crate::distance::DistanceInKind;
use crate::node::{Core, Node};
use crate::signature::Signature;

/// A half-open range in Unicode code points over the sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct CodepointRange {
    /// First code point.
    pub start: usize,
    /// One past the last code point.
    pub end: usize,
}

impl CodepointRange {
    /// Construct.
    pub fn new(start: usize, end: usize) -> Self {
        CodepointRange { start, end }
    }

    /// Whether the range covers nothing.
    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }

    /// Whether two ranges share a code point; an empty range shares none.
    pub fn overlaps(&self, other: &CodepointRange) -> bool {
        !self.is_empty() && !other.is_empty() && self.start < other.end && other.start < self.end
    }

    /// The smallest range covering both.
    pub fn union(&self, other: &CodepointRange) -> CodepointRange {
        CodepointRange {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    /// The text of the range.
    pub fn slice<'a>(&self, input: &'a str) -> &'a str {
        let byte = |code_point: usize| {
            input
                .char_indices()
                .map(|(byte, _)| byte)
                .chain(std::iter::once(input.len()))
                .nth(code_point)
        };
        &input[self.bytes_by(byte, input.len())]
    }

    /// The bytes of the range in a text whose code point offsets are
    /// `offsets`: the byte offset of each code point, then the text's length.
    pub fn byte_range(&self, offsets: &[usize]) -> std::ops::Range<usize> {
        let text_end = offsets.last().copied().unwrap_or(0);
        self.bytes_by(|code_point| offsets.get(code_point).copied(), text_end)
    }

    /// The bytes of the range, `byte` giving each code point's offset: a code
    /// point past the text is its end, and a start past the end is the end.
    fn bytes_by(
        &self,
        byte: impl Fn(usize) -> Option<usize>,
        text_end: usize,
    ) -> std::ops::Range<usize> {
        let end = byte(self.end).unwrap_or(text_end);
        byte(self.start).unwrap_or(text_end).min(end)..end
    }
}

/// Whether a candidate is an analysis, a written-form passthrough (never
/// model-selectable) or the writer's directive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateTier {
    /// A typed analysis.
    Analysis,
    /// A written-form passthrough.
    WrittenResidue,
    /// The writer's own markup, read as it asks (`spell(12)`), never scored.
    Directive,
}

/// Where a candidate came from.
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateSource {
    /// What kind of reading the candidate is.
    pub tier: CandidateTier,
    /// The path's total weight.
    pub grammar_weight: f64,
    /// Weight minus the region's best path weight.
    pub grammar_weight_delta: f64,
    /// Rank among the n-best paths (the grammar one-best is 0).
    pub grammar_rank: u32,
    /// The rows of the grammar's weights behind the path's reading of the
    /// span, in row order, each as its row marker names it with the times it
    /// adds its weight to the path's less the times it takes it off (never
    /// 0; negative where a variant's extra is priced over a plain row the
    /// path does not add). Empty for a grammar that names no rows; `None`
    /// where its rows classifier does not derive the path, so the rows behind
    /// it are not known.
    pub rows: Option<Vec<(String, i32)>>,
}

/// One candidate analysis of a span: exactly one node.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The analysis.
    pub node: Node,
    /// Provenance.
    pub source: CandidateSource,
    /// Normalized from the grammar weight: the classifier's own belief.
    pub prior: f64,
    /// The model's score, when a model ran.
    pub model_score: Option<f64>,
    /// Derived from `node`; the model's label.
    pub signature: Signature,
}

/// The state of a span's decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionStatus {
    /// A choice was made among several candidates.
    Settled,
    /// Only one candidate.
    Uncontested,
    /// A policy declined to decide.
    Deferred {
        /// Why.
        reason: String,
    },
    /// Assertion known wrong, replacement unknown.
    AwaitingAdjudication,
    /// Under quarantine pending promotion.
    Quarantined {
        /// The asserted candidate.
        asserted: usize,
        /// What would promote it.
        promotion_criterion: String,
    },
}

/// Why a model that scored a span left the grammar's choice in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Deferral {
    /// The argmax label's probability is below the deference threshold.
    BelowTau,
    /// The argmax label or the grammar-chosen label carries a label
    /// component the model never saw in training.
    UntrainedComponent,
    /// The argmax label's spoken form would put a standalone glyph that
    /// carries no sound (`-`, `#`, `/`, ...) on the tape where the grammar's
    /// choice did not.
    GlyphGuard,
    /// No candidate bearing the argmax label can be spoken.
    NoSpeakableBearer,
}

/// The policy that decided a span where the model deferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeferralPolicy {
    /// The model deferred for this reason, keeping the grammar's choice.
    Model(Deferral),
}

impl DeferralPolicy {
    /// The stable name (`below_tau`, `untrained_component`, `glyph_guard`,
    /// `no_speakable_bearer`). Consumers key on these
    /// strings: never rename one, only add.
    pub fn name(self) -> &'static str {
        match self {
            DeferralPolicy::Model(Deferral::BelowTau) => "below_tau",
            DeferralPolicy::Model(Deferral::UntrainedComponent) => "untrained_component",
            DeferralPolicy::Model(Deferral::GlyphGuard) => "glyph_guard",
            DeferralPolicy::Model(Deferral::NoSpeakableBearer) => "no_speakable_bearer",
        }
    }
}

/// Who decided.
#[derive(Debug, Clone, PartialEq)]
pub enum Decider {
    /// The grammar's one-best.
    GrammarDefault,
    /// A model.
    Model {
        /// Model version.
        version: String,
        /// Its probability for the choice.
        probability: f64,
    },
    /// A deferral policy.
    DeferralPolicy {
        /// The policy.
        policy: DeferralPolicy,
    },
    /// A house rule.
    HouseRule {
        /// Rule name.
        name: String,
    },
    /// A person.
    Human {
        /// Who.
        name: String,
        /// Whether they saw the system's answer.
        independent_of_system: bool,
    },
}

/// The closest competitor to the chosen candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NearestRival {
    /// Candidate index.
    pub candidate: usize,
    /// Its distance from the chosen one.
    pub distance: DistanceInKind,
}

/// The decision on a span.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    /// State.
    pub status: DecisionStatus,
    /// Index of the chosen candidate; `None` only when nothing could be chosen.
    pub chosen: Option<usize>,
    /// Who decided.
    pub decider: Decider,
    /// Chosen score minus runner-up score, in the decider's units.
    pub margin: Option<f64>,
    /// The nearest rival.
    pub nearest_rival: Option<NearestRival>,
}

/// Why a region could not be verbalized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnverbalizableReason {
    /// The runtime does not know the type.
    UnknownType {
        /// The type name.
        name: String,
    },
    /// The verbalizer declares no reader for this shape.
    NoReader {
        /// Type.
        type_name: String,
        /// The shape (field names).
        shape: String,
    },
    /// The verbalizer accepted nothing.
    NoPath {
        /// Type.
        type_name: String,
    },
    /// The candidate could not be marshalled.
    Marshal {
        /// The error.
        message: String,
    },
}

/// What the stage did about an unverbalizable region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FallbackPolicy {
    /// Speak the exact span text from offsets.
    ShipWrittenForm,
    /// Refuse the whole sentence (`AnalysisStatus::NoPath`).
    RefuseSentence,
    /// Hand the sentence to another normalizer. The normalizer itself speaks
    /// the span's written form, as under `ShipWrittenForm`.
    FallBack,
}

/// One spoken word with its provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpokenWord {
    /// The word.
    pub text: String,
    /// Index of the sentence token it came from.
    pub source_token: usize,
    /// Pause after the word.
    pub pause_after: PauseHint,
}

/// The verbalization outcome of a span: never a silent fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Not verbalized yet.
    Pending,
    /// Verbalized.
    Spoken {
        /// The words.
        words: Vec<SpokenWord>,
    },
    /// Could not be verbalized; the policy applied is recorded.
    Unverbalizable {
        /// Why.
        reason: UnverbalizableReason,
        /// What was done.
        policy_applied: FallbackPolicy,
    },
}

/// A sentence-scope relation between spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanLinkKind {
    /// Coordinated with another span.
    Coordinated,
    /// Refers to the same thing as another span.
    Coreferent,
    /// Governed by a head in another span.
    GovernedBy,
}

/// An explicit link to another span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanLink {
    /// Kind.
    pub kind: SpanLinkKind,
    /// Target span index.
    pub target: usize,
}

/// Why the runtime removed a reading before the scorer read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// A path that reads the one-best's directive otherwise, or one of its
    /// own where the one-best reads text (`<6>` and its `6`): a directive
    /// never overlaps a region.
    Directive,
    /// A structure the rules of [`crate::constraints`] refuse (`'50/50'` read
    /// as a falling interval of feet); the diagnostic's reason names the
    /// rule.
    StructuralRule,
    /// A candidate the schema refuses: it does not marshal.
    Schema,
    /// A path past the n best a wider search listed in place of the paths
    /// the structural rules refused.
    BeyondNBest,
    /// A candidate identical to a cheaper one of its region, a wording
    /// variant of it, or saying the same words: no reading is lost.
    SameReading,
    /// A path's candidate whose piece crosses the region's edge, which the
    /// region's glued-symbol split cut (`+1 202-555-0134`).
    CrossesRegion,
    /// A point or comma inside a number, a code or a name read as the
    /// sentence's punctuation (`M7.1`, `1,000,000's`), a symbol glued after a
    /// digit read as nothing (`1/2 cup` "one two cups"), or a symbol glued
    /// between a letter and a digit read as a word of its own (`FW-1.2.3`
    /// "F-W minus one dot two dot three").
    GluedMark,
    /// A word cut at an apostrophe between its letters (`Haven't`), or
    /// between two letters where another path reads it whole (`sns.php` read
    /// `sns.ph` and `p`).
    WordCut,
    /// After a search again without a glued point's marks, a path that reads
    /// as a mark what the first listing read inside a node: it is no path of
    /// the sentence, and a region refuses its reading where that mark is left
    /// unsaid there (`#INV-88.2041`: a decimal `88.2041` leaves the code's
    /// number sign a mark), not where the mark is said as the pause.
    UnsaidMark,
}

impl Refusal {
    /// Whether the refusal is a defect of the grammar, a candidate that does
    /// not marshal or breaks a structural rule, which `strict_candidates`
    /// fails the sentence on; every other refusal is the runtime's rule.
    pub fn is_grammar_defect(self) -> bool {
        matches!(self, Refusal::Schema | Refusal::StructuralRule)
    }

    /// The span diagnostic that records `rendering` removed by this refusal
    /// for `reason`: [`SpanDiagnostic::InvalidCandidate`] for a grammar
    /// defect, [`SpanDiagnostic::Refused`] otherwise.
    pub fn diagnostic(self, rendering: String, reason: &str) -> SpanDiagnostic {
        let reason = reason.to_string();
        if self.is_grammar_defect() {
            SpanDiagnostic::InvalidCandidate {
                rendering,
                refusal: self,
                reason,
            }
        } else {
            SpanDiagnostic::Refused {
                rendering,
                refusal: self,
                reason,
            }
        }
    }

    /// The stable name (`glued_mark`).
    pub fn name(self) -> &'static str {
        match self {
            Refusal::Directive => "directive",
            Refusal::StructuralRule => "structural_rule",
            Refusal::Schema => "schema",
            Refusal::BeyondNBest => "beyond_n_best",
            Refusal::SameReading => "same_reading",
            Refusal::CrossesRegion => "crosses_region",
            Refusal::GluedMark => "glued_mark",
            Refusal::WordCut => "word_cut",
            Refusal::UnsaidMark => "unsaid_mark",
        }
    }
}

/// A diagnostic recorded on a span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpanDiagnostic {
    /// A grammar-emitted candidate failed to marshal or broke a structural
    /// rule ([`crate::constraints`]) and was removed before the decision: a
    /// defect of the grammar ([`Refusal::is_grammar_defect`]).
    InvalidCandidate {
        /// The wire rendering of the candidate.
        rendering: String,
        /// The refusal: [`Refusal::Schema`] or [`Refusal::StructuralRule`].
        refusal: Refusal,
        /// What it breaks (`R3 …`, a marshal error).
        reason: String,
    },
    /// A grammar-emitted candidate a rule of the runtime removed before the
    /// decision, no defect of the grammar: any [`Refusal`] but the grammar
    /// defects, such as a twin a cheaper candidate says alike
    /// ([`Refusal::SameReading`]) or a piece that crosses the region's edge
    /// ([`Refusal::CrossesRegion`]).
    Refused {
        /// The wire rendering of the candidate.
        rendering: String,
        /// The refusal.
        refusal: Refusal,
        /// The detail (`path 3`).
        reason: String,
    },
}

/// One orthographic-ambiguity span with every candidate.
#[derive(Debug, Clone, PartialEq)]
pub struct AnalyzedSpan {
    /// Code points; every candidate covers exactly this range.
    pub range: CodepointRange,
    /// Candidates.
    pub candidates: Vec<Candidate>,
    /// The decision.
    pub decision: Decision,
    /// Verbalization outcome.
    pub outcome: Outcome,
    /// Links.
    pub links: Vec<SpanLink>,
    /// Diagnostics.
    pub diagnostics: Vec<SpanDiagnostic>,
}

impl AnalyzedSpan {
    /// The written form, always from offsets.
    pub fn text<'a>(&self, input: &'a str) -> &'a str {
        self.range.slice(input)
    }

    /// The chosen candidate, if any.
    pub fn chosen(&self) -> Option<&Candidate> {
        self.decision
            .chosen
            .and_then(|index| self.candidates.get(index))
    }

    /// The chosen candidate of a span its outcome speaks, the reading its
    /// words say; `None` for one not spoken, which ships its written form.
    pub fn spoken_choice(&self) -> Option<&Candidate> {
        self.chosen()
            .filter(|_| matches!(self.outcome, Outcome::Spoken { .. }))
    }
}

/// The extractor's refusal outcomes, first-class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisStatus {
    /// Analyzed.
    Ok,
    /// Input the classifier does not handle (a NUL byte).
    Unsupported,
    /// Something structurally wrong with the grammar's output.
    Pathological,
    /// No path, or a region refused under `RefuseSentence`.
    NoPath,
    /// The n-best determinization exceeded its state cap.
    RefusedStateLimit,
}

/// Pause strength after a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PauseHint {
    /// None.
    #[default]
    None,
    /// Short.
    Short,
    /// Medium.
    Medium,
    /// Long.
    Long,
}

/// What a directive the classifier read verbatim asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectiveKind {
    /// A pause, written `<500>`.
    Pause {
        /// Milliseconds.
        milliseconds: u32,
    },
}

/// What the classifier decided once for the sentence that a mark is, which
/// the spoken text only reads: on a punctuation token
/// ([`SentenceToken::Punctuation`]), or on a mark inside a region's reading
/// ([`crate::node::Text::role`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkRole {
    /// An apostrophe of a word (`it's`, `R.J.'s`): it stays in its word.
    Apostrophe,
    /// A quotation mark that opens a quotation: written as the text writes
    /// it, it may hug only what it quotes, the word after it.
    OpensQuotation,
    /// A quotation mark that closes a quotation: written as the text writes
    /// it, it may hug only what it quotes, the word before it.
    ClosesQuotation,
    /// A full stop before a word domain that may end the sentence (`fine.my`,
    /// `example.it`): where the reading keeps it apart, it is the sentence's
    /// stop.
    SentenceStop,
}

/// The sentence layer of words, marks, directives, and analyzed spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SentenceToken {
    /// A plain word.
    Word {
        /// Range.
        range: CodepointRange,
        /// The word.
        text: String,
        /// Whether whitespace follows.
        space_after: bool,
    },
    /// A punctuation mark.
    Punctuation {
        /// Range.
        range: CodepointRange,
        /// The mark.
        mark: String,
        /// Whether it hugs the previous token.
        attached_to_previous: bool,
        /// Pause derived from the mark.
        pause: PauseHint,
        /// Whether whitespace follows.
        space_after: bool,
        /// What the classifier decided the mark is ([`MarkRole`]), if anything.
        role: Option<MarkRole>,
    },
    /// An analyzed span.
    Span {
        /// Range.
        range: CodepointRange,
        /// Index into `SentenceAnalysis::spans`.
        span_index: usize,
        /// Whether whitespace follows.
        space_after: bool,
    },
    /// A directive.
    Directive {
        /// Range.
        range: CodepointRange,
        /// Kind.
        kind: DirectiveKind,
        /// Verbatim text.
        text: String,
        /// Whether whitespace follows.
        space_after: bool,
    },
}

impl SentenceToken {
    /// The token's range.
    pub fn range(&self) -> CodepointRange {
        match self {
            SentenceToken::Word { range, .. }
            | SentenceToken::Punctuation { range, .. }
            | SentenceToken::Span { range, .. }
            | SentenceToken::Directive { range, .. } => *range,
        }
    }
}

/// Versions pinned as one set.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnalysisProvenance {
    /// Grammar version.
    pub grammar_version: String,
    /// Label space (schema) version.
    pub label_space_version: String,
    /// Model version, when a model ran.
    pub model_version: Option<String>,
}

/// The analysis of one sentence.
#[derive(Debug, Clone, PartialEq)]
pub struct SentenceAnalysis {
    /// Language tag.
    pub language: String,
    /// The original sentence, untouched.
    pub input: String,
    /// Status.
    pub status: AnalysisStatus,
    /// The sentence layer.
    pub tokens: Vec<SentenceToken>,
    /// One per orthographic-ambiguity span, non-overlapping, in order.
    pub spans: Vec<AnalyzedSpan>,
    /// Versions.
    pub provenance: AnalysisProvenance,
    /// Sentence-level diagnostics: n-best paths that could not be parsed,
    /// empty-span nodes, and the like. Never silent.
    pub diagnostics: Vec<String>,
}

/// A piece of a region's written order: a word or an analysis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Piece<'a> {
    /// A `Text` node (a head, coordinator, title, marker, or plain word).
    Word(&'a Node),
    /// An analyzed node.
    Analysis(&'a Node),
}

/// The region's ordered pieces, derived from the single node:
/// a `Sequence` concatenates its items' pieces; a construction yields its
/// children in written order with `Text` children as `Word` pieces;
/// everything else is one `Analysis` piece.
pub fn pieces(node: &Node) -> Vec<Piece<'_>> {
    match &node.core {
        Core::Sequence(sequence) => sequence.items.iter().flat_map(pieces).collect(),
        Core::Text(_) => vec![Piece::Word(node)],
        core if core.kind().is_some_and(|kind| kind.is_construction()) => {
            written_order_children(node)
                .into_iter()
                .flat_map(pieces)
                .collect()
        }
        _ => vec![Piece::Analysis(node)],
    }
}

/// A construction's children in written order. `HeadedNumber` interleaves
/// numbers and coordinators and places the head by `head_position`; the
/// other constructions keep schema order (the written order of their
/// slots is language-specific and not modelled).
pub fn written_order_children(node: &Node) -> Vec<&Node> {
    match &node.core {
        Core::HeadedNumber(h) => {
            let mut body: Vec<&Node> = Vec::new();
            for (index, number) in h.numbers.iter().enumerate() {
                if index > 0
                    && let Some(coordinator) = h.coordinators.get(index - 1)
                {
                    body.push(coordinator);
                }
                body.push(number);
            }
            let heads: Vec<&Node> = h.heads.iter().collect();
            match h.head_position {
                crate::vocabulary::HeadPosition::Before => heads.into_iter().chain(body).collect(),
                crate::vocabulary::HeadPosition::After => body.into_iter().chain(heads).collect(),
            }
        }
        _ => node.children(),
    }
}

#[cfg(test)]
mod tests;
