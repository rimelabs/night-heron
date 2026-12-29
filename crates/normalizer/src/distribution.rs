//! The spoken side of unit distribution: the runtime transformation from
//! the typed structure to the node the verbalizer speaks.
//!
//! The marshaller distributes a shared `unit` / `magnitude` (with their
//! written twins) into every endpoint or part at build time, and
//! `to_quark` factors them back out for the verbalizer (honouring
//! `unit_once`) — both in `night_heron_structure::marshal`. What remains
//! is spoken-order behaviour that changes the verbalizer's input and never
//! the stored structure:
//!
//! - **meridiem said once**: an Interval
//!   whose TemporalName endpoints carry the same meridiem speaks it once,
//!   at the end — the `from` endpoint's copy is dropped ("5-6 PM" → "five
//!   to six PM") — or, where the language says the meridiem before the
//!   time ([`MeridiemOnce::First`]), at the start, the `to` endpoint's
//!   copy dropped (ja "ごぜんくじからじゅういちじ"). `unit_once false`
//!   keeps both, exactly as it keeps the unit on both ends. Differing
//!   meridiems are both spoken ("nine AM to five PM").
//! - **abbreviated end**: an `end_abbreviated` Interval stores the
//!   completed end ("1968-69" → year 1969); the language's tables say how
//!   it is read ([`AbbreviatedEnd`]): whole, or cut back to the digits
//!   that differ from the start, widened to the fewest digits the
//!   language says (en 2: "nineteen sixty-eight to sixty-nine"); a widened
//!   end opens with a zero only where it is a year after a four-digit year
//!   ("2002-06" → "oh six"), a count's digits never opening with one
//!   ("108-9" → "nine"). IndexVector ends drop the components shared with
//!   the start ("Romans 12:1-2" → "twelve one to two").
//!
//! The stored structure, and so the wire, stays lossless.

use night_heron_quark::{Member, Value};
use night_heron_structure::hint::Hint;
use night_heron_structure::marshal::{Strictness, from_quark, to_quark};
use night_heron_structure::node::{Core, Interval, Node};
use night_heron_structure::vocabulary::UnitOnce;

use crate::normalize::{LINEARIZER_TABLE, Linearization, MeridiemOnce};
use night_heron_structure::catalogue::Catalogues;

/// The [`LINEARIZER_TABLE`] key whose class says how the abbreviated end
/// of an Interval (`end_abbreviated`) is said ([`AbbreviatedEnd`]): a
/// number, the fewest digits it says (en `2`), or `whole`. Required.
pub const ABBREVIATED_END: &str = "abbreviated_end";

/// How a language says the end of an Interval written by its last digits
/// (`1968-69`, `pp. 210-14`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbbreviatedEnd {
    /// `whole`: as its completed number ("nineteen sixty-eight to nineteen
    /// sixty-nine").
    Whole,
    /// A number: as the digits that differ from the start, widened to at
    /// least this many (2: `1968-9` "nineteen sixty-eight to sixty-nine").
    Digits(usize),
}

impl AbbreviatedEnd {
    /// The [`ABBREVIATED_END`] of `catalogues`, or what is wrong with it: no
    /// such row, or a class neither `whole` nor a number of one or more.
    pub fn parse(catalogues: &Catalogues) -> Result<Self, String> {
        match catalogues.class_of(LINEARIZER_TABLE, ABBREVIATED_END) {
            None => Err(format!("the tables have no {ABBREVIATED_END}")),
            Some("whole") => Ok(AbbreviatedEnd::Whole),
            Some(digits) => digits
                .parse::<usize>()
                .ok()
                .filter(|digits| *digits > 0)
                .map(AbbreviatedEnd::Digits)
                .ok_or_else(|| {
                    format!("{ABBREVIATED_END} {digits:?} is neither whole nor a number")
                }),
        }
    }
}

/// The node as the verbalizer of a grammar whose tables say how it is put
/// together (`linearization`) should speak it. A clone with the
/// interval-spoken-form rules above applied at every depth; every other
/// node is returned unchanged.
pub fn spoken_form(node: &Node, linearization: Linearization<'_>) -> Node {
    let mut spoken = node.clone();
    transform(&mut spoken, linearization);
    spoken
}

fn transform(node: &mut Node, linearization: Linearization<'_>) {
    if let Core::Interval(interval) = &mut node.core {
        let say_once = !matches!(node.realization.unit_once, Hint::Prefer(UnitOnce::False));
        if say_once {
            factor_meridiem(interval, linearization);
        }
        if interval.end_abbreviated {
            let said = AbbreviatedEnd::parse(linearization.tables())
                .unwrap_or_else(|error| panic!("tables checked at load: {error}"));
            if let AbbreviatedEnd::Digits(digits) = said {
                abbreviate_end(interval, digits);
            }
        }
    }
    for child in node.core.children_mut() {
        transform(child, linearization);
    }
}

/// A shared meridiem is spoken once: on the `to` endpoint, or on the
/// `from` endpoint where the language says it `first`. The endpoint that
/// leaves it unsaid leaves unsaid too what a time says nothing of before a
/// meridiem (`meridiem_unsaid`), keeping the meridiem's reading
/// (`9:00am-10:30am` "nine to ten thirty A-M", never "nine o'clock").
fn factor_meridiem(interval: &mut Interval, linearization: Linearization<'_>) {
    let (Core::TemporalName(from), Core::TemporalName(to)) =
        (&mut interval.from.core, &mut interval.to.core)
    else {
        return;
    };
    if to.meridiem.is_none() || from.meridiem != to.meridiem {
        return;
    }
    let unsaid = if linearization.meridiem_once == MeridiemOnce::First {
        to.meridiem = None;
        &mut interval.to
    } else {
        from.meridiem = None;
        &mut interval.from
    };
    if let Some((field, written)) = linearization.meridiem_unsaid {
        leave_unsaid(unsaid, field, written);
    }
}

/// Drop from `end` the `field` with its `written` value (`minute`, `00`),
/// where it is the last field `end` writes. The unknown members a lenient
/// read kept on `end` itself (`Node::extra`) are set aside while its schema
/// fields are edited and read back strictly, and kept; an endpoint whose
/// children kept some is left as it is (a TemporalName endpoint has no
/// children).
fn leave_unsaid(end: &mut Node, field: &str, written: &str) {
    let extra = std::mem::take(&mut end.extra);
    let mut wire = to_quark(end);
    let last = wire
        .members
        .iter()
        .rposition(|member| matches!(member, Member::Field { .. }));
    if let Some(at) = last.filter(|&at| {
        matches!(&wire.members[at], Member::Field { name, value: Value::Text(text) }
      if name == field && text == written.as_bytes())
    }) {
        wire.members.remove(at);
        if let Ok(node) = from_quark(&wire, Strictness::Strict) {
            *end = node;
        }
    }
    end.extra = extra;
}

/// Cut the completed end back to its differing digits, at least `digits`
/// of them.
fn abbreviate_end(interval: &mut Interval, digits: usize) {
    match (&interval.from.core, &mut interval.to.core) {
        (Core::Quantity(from), Core::Quantity(to)) => {
            if let (Some(from), Some(to)) = (&from.integer, &mut to.integer)
                && let Some(suffix) = abbreviated_suffix(&from.0, &to.0, digits, false)
            {
                to.0 = suffix;
            }
        }
        (Core::TemporalName(from), Core::TemporalName(to)) => {
            // A year is written with the zero a count is not, so a widened year
            // end may open with one, after a four-digit year ("2002-06").
            if let (Some(from), Some(to)) = (&from.year, &mut to.year) {
                let four_digits = from.0.chars().count() == 4;
                if let Some(suffix) = abbreviated_suffix(&from.0, &to.0, digits, four_digits) {
                    to.0 = suffix;
                }
            }
        }
        (Core::IndexVector(from), Core::IndexVector(to))
            if to.components.len() == from.components.len() && !to.components.is_empty() =>
        {
            let shared = from
                .components
                .iter()
                .zip(&to.components)
                .take_while(|(a, b)| a == b)
                .count();
            let keep = (to.components.len() - shared).max(1);
            let drop = to.components.len() - keep;
            to.components.drain(..drop);
        }
        _ => {}
    }
}

/// The suffix an abbreviated end re-reads: the digits that differ from the
/// start, of any script, widened to `digits` (2: "1968-69" reads
/// "sixty-nine", never "nine") unless the widened suffix would open with a
/// zero ("108-9" stays "nine"), which `zero_led` allows ("2002-06" reads
/// "oh six"). `None` when the pair does not look completed (different
/// lengths, no shared leading digit) or the widened suffix is the whole end
/// ("12-5" reads "fifteen").
fn abbreviated_suffix(from: &str, to: &str, digits: usize, zero_led: bool) -> Option<String> {
    let (from, to): (Vec<char>, Vec<char>) = (from.chars().collect(), to.chars().collect());
    let digit = |c: &char| night_heron_structure::digits::is_decimal_digit(*c);
    if from.len() != to.len() || !from.iter().all(digit) || !to.iter().all(digit) {
        return None;
    }
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let minimal = to.len() - shared;
    if shared == 0 || minimal == 0 {
        return None;
    }
    let widened = minimal.max(digits);
    if widened >= to.len() {
        return None;
    }
    let length = if zero_led
        || night_heron_structure::digits::decimal_value(to[to.len() - widened]) != Some(0)
    {
        widened
    } else {
        minimal
    };
    Some(to[to.len() - length..].iter().collect())
}

#[cfg(test)]
mod tests;
