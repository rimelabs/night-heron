//! Distance-in-kind: where two candidate nodes differ, and the directional
//! `assertion_delta`.

use std::cmp::Ordering;

use crate::node::*;
use crate::signature::compare_digit_strings;
use crate::vocabulary::*;

/// Which part of the core differs when two nodes share a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CoreDifference {
    /// The denoted value (digits, magnitude, fraction, sign, approximation,
    /// identifier content, index components, position value).
    Value,
    /// The unit identity.
    Unit,
    /// Which written field went to which slot (month/day swap, meridiem).
    FieldAssignment,
    /// Identifier scheme, pair role, index scheme.
    SchemeOrRole,
    /// Construction kind (position construction, wrapper kind).
    Construction,
    /// A Text expansion or variant.
    Expansion,
    /// Cores equal; attachments differ.
    Attachment,
}

/// The distance between two candidates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DistanceInKind {
    /// Same everything.
    Identical,
    /// Cores and attachments equal; only realization, or where a label's
    /// words break, differs.
    Wording,
    /// Same type, different core.
    SameTypeDifferentCore(CoreDifference),
    /// Different core discriminant.
    DifferentType,
    /// `Sequence` against anything, or sequences that do not align.
    DifferentSegmentation,
}

impl DistanceInKind {
    /// Ordering from least to most misleading, used only to take the maximum
    /// over children. Severity policy is elsewhere.
    pub fn rank(self) -> u8 {
        use CoreDifference::*;
        match self {
            DistanceInKind::Identical => 0,
            DistanceInKind::Wording => 1,
            DistanceInKind::SameTypeDifferentCore(Construction) => 2,
            DistanceInKind::SameTypeDifferentCore(SchemeOrRole | Attachment) => 3,
            DistanceInKind::SameTypeDifferentCore(Expansion | Unit) => 4,
            DistanceInKind::DifferentType | DistanceInKind::DifferentSegmentation => 5,
            DistanceInKind::SameTypeDifferentCore(FieldAssignment) => 6,
            DistanceInKind::SameTypeDifferentCore(Value) => 7,
        }
    }

    fn max(self, other: DistanceInKind) -> DistanceInKind {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }
}

/// Where `left` and `right` differ. Symmetric.
pub fn distance_in_kind(left: &Node, right: &Node) -> DistanceInKind {
    use CoreDifference::*;
    let core = |difference: CoreDifference| DistanceInKind::SameTypeDifferentCore(difference);

    // Clause 1: discriminants.
    let left_sequence = matches!(left.core, Core::Sequence(_));
    let right_sequence = matches!(right.core, Core::Sequence(_));
    if left_sequence != right_sequence {
        return DistanceInKind::DifferentSegmentation;
    }
    let same_type = match (left.kind(), right.kind()) {
        (Some(a), Some(b)) => a == b || (a.is_construction() && b.is_construction()),
        (None, None) => left.type_name() == right.type_name(),
        _ => false,
    };
    if !same_type {
        return DistanceInKind::DifferentType;
    }

    // Clauses 2–3: the cores. Labels that differ only in where their words
    // break are one core, at most a wording apart.
    let mut label_breaks_differ = false;
    let core_distance = match (&left.core, &right.core) {
        (Core::Sequence(a), Core::Sequence(b)) => {
            if a.items.len() != b.items.len() {
                return DistanceInKind::DifferentSegmentation;
            }
            children_distance(&a.items, &b.items)
        }
        (Core::Interval(a), Core::Interval(b)) => {
            let mut distance =
                distance_in_kind(&a.from, &b.from).max(distance_in_kind(&a.to, &b.to));
            if a.end_abbreviated != b.end_abbreviated
                || a.approximation != b.approximation
                || a.intro.is_some() != b.intro.is_some()
            {
                distance = distance.max(core(Value));
            }
            distance
        }
        (Core::DistributivePair(a), Core::DistributivePair(b)) => {
            let mut distance = children_distance(&a.parts, &b.parts);
            if a.role != b.role {
                distance = distance.max(core(SchemeOrRole));
            }
            distance
        }
        (Core::Quantity(a), Core::Quantity(b)) if a.is_chain() || b.is_chain() => {
            if a.is_chain() != b.is_chain() {
                core(Value)
            } else {
                children_distance(&a.parts, &b.parts)
            }
        }
        (Core::Quantity(a), Core::Quantity(b)) => {
            // The magnitude is by value in the signature, so `4.2M` and `4200000`
            // are two cores even though they denote one number.
            if !same_numeric_value(a, b)
                || a.magnitude != b.magnitude
                || a.approximation != b.approximation
            {
                core(Value)
            } else if a.unit != b.unit
                || a.denomination != b.denomination
                || a.per_unit != b.per_unit
                || a.unit_denominator_amount != b.unit_denominator_amount
            {
                // The unit core is the unit with its denomination, its
                // denominators and the amount on the first: mg/dL vs mg/L and "per
                // five milliliters" vs "per milliliter" are unit contests.
                core(Unit)
            } else {
                DistanceInKind::Identical
            }
        }
        (Core::Identifier(a), Core::Identifier(b)) => {
            // The labels as written: where a label's words break is wording.
            let written = |labels: &[String]| -> Vec<String> {
                labels
                    .iter()
                    .map(|label| crate::label::as_written(label))
                    .collect()
            };
            let payload = |i: &Identifier| {
                (
                    written(&i.segments),
                    i.separators.clone(),
                    i.country_code.clone(),
                    i.extension.clone(),
                    i.protocol.clone(),
                    i.username.as_deref().map(crate::label::as_written),
                    written(&i.hosts),
                    i.port.clone(),
                    i.path.clone(),
                    i.query.clone(),
                    i.fragment.clone(),
                )
            };
            if payload(a) != payload(b) {
                core(Value)
            } else if a.scheme != b.scheme
                || a.electronic_kind != b.electronic_kind
                || a.postal_country != b.postal_country
            {
                core(SchemeOrRole)
            } else {
                label_breaks_differ =
                    a.segments != b.segments || a.username != b.username || a.hosts != b.hosts;
                DistanceInKind::Identical
            }
        }
        (Core::TemporalName(a), Core::TemporalName(b)) => {
            // The written forms are outside the signature and ignored.
            let mut a = a.clone();
            let mut b = b.clone();
            a.day_suffix_written = None;
            b.day_suffix_written = None;
            a.named_era_written = None;
            b.named_era_written = None;
            if a != b {
                core(FieldAssignment)
            } else {
                DistanceInKind::Identical
            }
        }
        (Core::SequencePosition(a), Core::SequencePosition(b)) => {
            if compare_digit_strings(a.value.0.as_bytes(), b.value.0.as_bytes()) != Ordering::Equal
                || a.written_form != b.written_form
                || a.counter != b.counter
            {
                core(Value)
            } else if a.construction != b.construction {
                core(Construction)
            } else {
                DistanceInKind::Identical
            }
        }
        (Core::IndexVector(a), Core::IndexVector(b)) => {
            if a.components != b.components || a.separator != b.separator {
                core(Value)
            } else if a.scheme != b.scheme {
                core(SchemeOrRole)
            } else {
                DistanceInKind::Identical
            }
        }
        (Core::Text(a), Core::Text(b)) => {
            // `written` is outside the signature and ignored.
            let mut a = a.clone();
            let mut b = b.clone();
            a.written = None;
            b.written = None;
            if a != b {
                core(Expansion)
            } else {
                DistanceInKind::Identical
            }
        }
        (Core::HeadedNumber(a), Core::HeadedNumber(b)) => {
            let mut distance = children_distance(&a.heads, &b.heads)
                .max(children_distance(&a.numbers, &b.numbers))
                .max(children_distance(&a.coordinators, &b.coordinators));
            if a.head_position != b.head_position {
                distance = distance.max(core(Construction));
            }
            distance
        }
        (Core::Address(_), Core::Address(_))
        | (Core::Street(_), Core::Street(_))
        | (Core::Citation(_), Core::Citation(_))
        | (Core::TitledName(_), Core::TitledName(_))
        | (Core::Expression(_), Core::Expression(_)) => {
            // Children align by position within their named fields: the same
            // child in another field (a region read as a country) is a field
            // assignment, a different number of children a value.
            let (left_slots, right_slots) = (left.core.child_slots(), right.core.child_slots());
            if left_slots.len() != right_slots.len() {
                core(Value)
            } else if left_slots
                .iter()
                .zip(&right_slots)
                .any(|((a, _), (b, _))| a != b)
            {
                core(FieldAssignment)
            } else {
                left_slots
                    .iter()
                    .zip(&right_slots)
                    .fold(DistanceInKind::Identical, |acc, ((_, a), (_, b))| {
                        acc.max(distance_in_kind(a, b))
                    })
            }
        }
        (Core::Unknown(a), Core::Unknown(b)) => {
            if a.without_span() == b.without_span() {
                DistanceInKind::Identical
            } else {
                core(Value)
            }
        }
        // Two constructions of different kinds.
        _ => core(Construction),
    };
    // Children a wording apart leave the cores equal, so the attachments
    // still decide.
    if !matches!(
        core_distance,
        DistanceInKind::Identical | DistanceInKind::Wording
    ) {
        return core_distance;
    }
    // Clause 4: attachments.
    if left.attachments != right.attachments {
        return core(Attachment);
    }
    // Clause 5: realization and word breaks, here or in a child.
    if core_distance == DistanceInKind::Wording
        || left.realization != right.realization
        || label_breaks_differ
    {
        return DistanceInKind::Wording;
    }
    DistanceInKind::Identical
}

/// Positional alignment of children; the maximum over pairs. Unequal arity
/// is a `Value` difference (a `Sequence` arity mismatch is handled before).
fn children_distance(left: &[Node], right: &[Node]) -> DistanceInKind {
    if left.len() != right.len() {
        return DistanceInKind::SameTypeDifferentCore(CoreDifference::Value);
    }
    left.iter()
        .zip(right)
        .fold(DistanceInKind::Identical, |acc, (a, b)| {
            acc.max(distance_in_kind(a, b))
        })
}

/// A quantity's value as an exact decimal: the digits with the decimal
/// point moved by the magnitude, plus the vulgar fraction with its
/// numerator scaled by the same magnitude (`1 1/2M` is 1000000 plus
/// 1000000/2), sign and power.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanonicalValue {
    pub(crate) sign: Option<Sign>,
    pub(crate) integer: String,
    pub(crate) fraction_digits: String,
    pub(crate) numerator: Option<String>,
    pub(crate) denominator: Option<String>,
    pub(crate) power: Option<String>,
}

pub(crate) fn canonical_value(q: &Quantity) -> CanonicalValue {
    let mut integer: String = q.integer.as_ref().map(|d| d.0.clone()).unwrap_or_default();
    let mut fraction: String = q
        .decimal_tail
        .as_ref()
        .map(|d| d.0.clone())
        .unwrap_or_default();
    let shift = q.magnitude.map_or(0, |m| m.exponent() as usize);
    for _ in 0..shift {
        if fraction.is_empty() {
            integer.push('0');
        } else {
            integer.push(fraction.remove(0));
        }
    }
    let integer = {
        let trimmed = integer.trim_start_matches('0');
        if trimmed.is_empty() {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    };
    let fraction_digits = fraction.trim_end_matches('0').to_string();
    let canonical_digits = |d: &Option<Digits>| d.as_ref().map(|d| d.canonical().to_string());
    let numerator = canonical_digits(&q.numerator).map(|numerator| {
        if numerator == "0" {
            numerator
        } else {
            numerator + &"0".repeat(shift)
        }
    });
    CanonicalValue {
        sign: q.sign,
        integer,
        fraction_digits,
        numerator,
        denominator: canonical_digits(&q.denominator),
        power: canonical_digits(&q.power),
    }
}

fn same_numeric_value(a: &Quantity, b: &Quantity) -> bool {
    canonical_value(a) == canonical_value(b)
}

/// Which side asserts more: a unit (or a denominator alone, `6/day`),
/// magnitude, fraction denominator or meridiem present in `chosen` and
/// absent in `alternative` is `Adds`; the reverse is `Omits`; both present
/// and different is `Exchanges`. Several fields disagreeing resolve to
/// `Exchanges`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssertionDelta {
    /// Neither side asserts more.
    None,
    /// The chosen candidate asserts something the alternative lacks.
    Adds,
    /// The chosen candidate lacks something the alternative asserts.
    Omits,
    /// Both assert, differently.
    Exchanges,
}

/// See [`AssertionDelta`].
pub fn assertion_delta(chosen: &Node, alternative: &Node) -> AssertionDelta {
    /// What a node and its descendants assert, slot by slot: an Interval or a
    /// DistributivePair asserts what its endpoints carry after distribution.
    fn asserted(node: &Node) -> [Option<String>; 4] {
        let mut slots: [Vec<String>; 4] = Default::default();
        let mut pending = vec![node];
        while let Some(node) = pending.pop() {
            for (slot, value) in slots.iter_mut().zip(own(node)) {
                if let Some(value) = value.filter(|value| !slot.contains(value)) {
                    slot.push(value);
                }
            }
            pending.extend(node.children().into_iter().rev());
        }
        slots.map(|values| (!values.is_empty()).then(|| values.join(" ")))
    }
    fn own(node: &Node) -> [Option<String>; 4] {
        match &node.core {
            Core::Quantity(q) => [
                (q.unit.is_some() || !q.per_unit.is_empty()).then(|| {
                    q.unit
                        .iter()
                        .map(|u| u.key())
                        .chain(q.per_unit.iter().map(|u| format!("per {u}")))
                        .collect::<Vec<_>>()
                        .join(" ")
                }),
                q.magnitude.map(|m| m.as_str().to_string()),
                q.denominator.as_ref().map(|d| d.canonical().to_string()),
                None,
            ],
            Core::TemporalName(t) => [None, None, None, t.meridiem.map(|m| m.as_str().to_string())],
            _ => [None, None, None, None],
        }
    }
    let (chosen, alternative) = (asserted(chosen), asserted(alternative));
    let mut delta = AssertionDelta::None;
    for (mine, theirs) in chosen.iter().zip(&alternative) {
        let step = match (mine, theirs) {
            (Some(_), None) => AssertionDelta::Adds,
            (None, Some(_)) => AssertionDelta::Omits,
            (Some(a), Some(b)) if a != b => AssertionDelta::Exchanges,
            _ => continue,
        };
        delta = match (delta, step) {
            (AssertionDelta::None, step) => step,
            (current, step) if current == step => current,
            _ => AssertionDelta::Exchanges,
        };
    }
    delta
}

#[cfg(test)]
mod tests;
