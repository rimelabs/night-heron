//! The rules on a TemporalName: what it names (T1, T2, T5), its written
//! order (B23), its calendar values (T3, T6, T7), its day suffix (N9) and
//! its clock (T4).

use crate::constraints::locale::ordinal_category;
use crate::vocabulary::{ClosedVocabulary, Month};

/// What B23 reports for a written order that does not assign exactly its
/// fields: "written_order md assigns exactly day, month".
pub(in crate::constraints) fn assigns_exactly(order: &str, fields: &[&str]) -> String {
    format!(
        "written_order {order} assigns exactly {}",
        fields.join(", ")
    )
}

/// Days in a month (`"2"`) of an optional year; 31 for a month the
/// vocabulary does not know, which the schema rejects first. The calendar
/// repeats every 400 years, so a year is read modulo 400: February of
/// 4294967297 has 28 days.
pub(super) fn days_in_month(month: &str, year: Option<u64>) -> u64 {
    Month::parse(month).map_or(31, |month| {
        u64::from(month.days(year.map(|year| (year % 400) as u32)))
    })
}

/// A calendar name's date as written: its year, month and day, each
/// `None` where it is not written or is no number. A partial date has no
/// place in time of its own; [`CalendarDate::after`] orders two of them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct CalendarDate {
    pub(super) year: Option<u64>,
    pub(super) month: Option<u64>,
    pub(super) day: Option<u64>,
}

impl CalendarDate {
    /// Whether this date, a range's start, comes after `end`.
    ///
    /// Where both write the year, the dates are ordered by year, month and
    /// day, on the fields both write; years counting backward
    /// (`backward_years`) run from the larger to the smaller, months and days
    /// forward. Where one leaves out its year, it may lie in the year before
    /// the other's or the year after (`December 28-January 3, 2021`,
    /// `September 1-June 30, 2021`, `24 December-2 January`), so only a day
    /// inversion within one month is refused (`March 25-20, 44 BC`, `May
    /// 20-15`): a month one of them leaves out is the other's.
    pub(super) fn after(&self, end: &CalendarDate, backward_years: bool) -> bool {
        let dated = self.year.is_some() && end.year.is_some();
        [
            (self.year, end.year, backward_years),
            (self.month, end.month, false),
        ]
        .into_iter()
        .find_map(|(start, end, backward)| match (start, end) {
            (Some(start), Some(end)) if start != end => Some(dated && (start > end) != backward),
            _ => None,
        })
        .unwrap_or(matches!((self.day, end.day), (Some(start), Some(end)) if start > end))
    }
}

/// Whether a season's second year, as read, is its first year plus one, a
/// two-digit second year after a longer first year comparing its last two
/// digits: `2023/24`, `1999/2000`, `1999/00`. Years of any length compare
/// digit by digit.
pub(super) fn season_follows(year: &str, second: &str) -> bool {
    if !super::ascii_digits(year) || !super::ascii_digits(second) {
        return true;
    }
    let next = successor(super::significant(year));
    if second.len() == 2 && year.len() > 2 {
        let last_two = format!("{next:0>2}");
        last_two[last_two.len() - 2..] == *second
    } else {
        next == super::significant(second)
    }
}

/// A run of ASCII digits without leading zeros plus one: `1999` is `2000`,
/// the empty run (zero) is `1`.
fn successor(digits: &str) -> String {
    let mut next = digits.as_bytes().to_vec();
    for digit in next.iter_mut().rev() {
        if *digit == b'9' {
            *digit = b'0';
        } else {
            *digit += 1;
            return String::from_utf8(next).expect("ASCII digits");
        }
    }
    next.insert(0, b'1');
    String::from_utf8(next).expect("ASCII digits")
}

/// Whether a licensed suffix's category admits the number in its language:
/// `*` admits every number.
pub(super) fn suffix_agrees(language: &str, category: &str, number: u64) -> bool {
    category == "*" || category == ordinal_category(language, number)
}

/// Whether a value is a minute or a second, 0 to 59, in ASCII digits with
/// any leading zeros (`5`, `05`, `59`, `00`).
pub(super) fn minute_or_second(value: &str) -> bool {
    let significant = super::significant(value);
    super::ascii_digits(value)
        && (significant.len() < 2
            || significant.len() == 2 && (b'1'..=b'5').contains(&significant.as_bytes()[0]))
}

ascent::ascent_source! {
  /// T1–T7, B23, N9.
  temporal_rules:

  relation temporal(NodeId);
  temporal(n) <-- node(n, "TemporalName");

  // T1: a TemporalName needs a field beyond written_order and the written
  // forms.
  relation names_a_time(NodeId);
  names_a_time(n) <--
    temporal(n), has(n, f),
    if matches!(
      *f,
      "weekday" | "day" | "month" | "year" | "decade" | "century" | "hour" | "named_time"
        | "era" | "named_era" | "season_second_year" | "part_of_period" | "minute" | "second"
        | "meridiem" | "day_part" | "zone" | "utc_offset" | "fiscal_period"
    );
  violation(n, Rule::T1, "a TemporalName needs at least one field beyond written_order") <--
    temporal(n), !names_a_time(n);

  // T2: a calendar reading (a written order or a calendar modifier) names
  // a calendar entity.
  relation calendar_reading(NodeId);
  calendar_reading(n) <--
    temporal(n), has(n, f),
    if matches!(*f, "written_order" | "era" | "named_era" | "season_second_year" | "part_of_period");
  violation(n, Rule::T2, "a calendar reading has at least one of weekday, day, month, year, decade, century") <--
    calendar_reading(n), !calendar_name(n);

  // B23: a date written with two or more of day, month and year needs its
  // written order, and a written order assigns exactly its fields.
  relation date_field(&'static str);
  date_field("day");
  date_field("month");
  date_field("year");
  violation(n, Rule::B23, "a date written with two or more of day, month, year needs written_order") <--
    temporal(n), has(n, a), has(n, b), date_field(a), date_field(b), if a < b,
    !has(n, "written_order");
  relation written_order(NodeId, Value, &'static str);
  written_order(n, order.clone(), statement) <--
    temporal(n), text(n, "written_order", _, order), written_order_statement(order, statement);
  violation(n, Rule::B23, statement) <--
    written_order(n, order, statement), written_order_assigns(order, f), !has(n, f);
  violation(n, Rule::B23, statement) <--
    written_order(n, order, statement), date_field(f), has(n, f),
    !written_order_assigns(order, f);

  // T5: an era or a named era needs a year.
  violation(n, Rule::T5, "an era needs a year") <--
    temporal(n), has(n, "era"), !has(n, "year");
  violation(n, Rule::T5, "a named era needs a year") <--
    temporal(n), has(n, "named_era"), !has(n, "year");

  // T6: a decade ends in 0.
  violation(n, Rule::T6, "a decade ends in 0") <--
    temporal(n), as_read(n, "decade", _, decade), if !decade.ends_with('0');

  // Calendar values, `None` when absent or not a number.
  relation year_value(NodeId, Option<u64>);
  year_value(n, Some(*y)) <-- temporal(n), value_of(n, "year", 0, y);
  year_value(n, None) <-- temporal(n), !valued(n, "year", 0);
  relation month_value(NodeId, Option<u64>);
  month_value(n, Some(*m)) <-- temporal(n), value_of(n, "month", 0, m);
  month_value(n, None) <-- temporal(n), !valued(n, "month", 0);
  relation day_value(NodeId, Option<u64>);
  day_value(n, Some(*d)) <-- temporal(n), value_of(n, "day", 0, d);
  day_value(n, None) <-- temporal(n), !valued(n, "day", 0);
  // A calendar name's date as written.
  relation calendar_date(NodeId, CalendarDate);
  calendar_date(n, CalendarDate { year: *y, month: *m, day: *d }) <--
    calendar_name(n), year_value(n, y), month_value(n, m), day_value(n, d);

  // T3: a day is 1 to 31 and valid for its month (and year).
  violation(n, Rule::T3, "a day is 1 to 31") <--
    day_value(n, day), if !day.is_some_and(|day| (1..=31).contains(&day)), has(n, "day");
  violation(n, Rule::T3, "a day is valid for its month") <--
    day_value(n, value), if let Some(day) = value, if (1..=31).contains(day),
    text(n, "month", 0, month), year_value(n, year),
    if *day > days_in_month(month, *year);

  // T7: a year pair's second year is its year plus one, and the pair's
  // role needs its second year.
  violation(n, Rule::T7, "season_second_year is the year plus one") <--
    reading(n, "year", 0, year), reading(n, "season_second_year", 0, second),
    if !season_follows(year, second);
  violation(n, Rule::T7, "a year pair's role needs season_second_year") <--
    temporal(n), has(n, "role"), !has(n, "season_second_year");

  // N9: a written day suffix goes with a day, is an ordinal suffix the
  // locale licenses, compared case-insensitively with raised letters read at
  // the baseline, and agrees with the day under its language's ordinal
  // rules: English `May 2ⁿᵈ` but not `May 2th`;
  // Greenlandic `januaarip 1-ani`.
  relation day_suffix(NodeId, Value);
  day_suffix(n, suffix.clone()) <-- temporal(n), text(n, "day_suffix_written", 0, suffix);
  violation(n, Rule::N9, "a written day suffix goes with a day") <--
    day_suffix(n, _), !has(n, "day");
  relation licensed_day_suffix(NodeId, Value, Value);
  licensed_day_suffix(n, l.clone(), c.clone()) <--
    day_suffix(n, suffix), licensed_ordinal_suffix(l, c, licensed), if ordinal_suffix_matches(suffix, licensed);
  relation day_suffix_licensed(NodeId);
  day_suffix_licensed(n) <-- licensed_day_suffix(n, _, _);
  violation(n, Rule::N9, "a written day suffix is an ordinal suffix the locale licenses") <--
    day_suffix(n, _), !day_suffix_licensed(n);
  relation day_suffix_agrees(NodeId);
  day_suffix_agrees(n) <--
    licensed_day_suffix(n, l, c), day_value(n, value), if let Some(day) = value,
    if suffix_agrees(l, c, *day);
  violation(n, Rule::N9, "a written day suffix agrees with the day under its language's ordinal rules") <--
    day_suffix_licensed(n), day_value(n, value), if value.is_some(), !day_suffix_agrees(n);

  // T4: an hour is an hour of a clock the locale licenses (one standing
  // only on the whole hour needs zero minutes and seconds); with a
  // meridiem, of a twelve-hour clock, and a meridiem requires an hour; a
  // minute and a second are 0 to 59. `18:15` reads on a 24-hour clock,
  // `6:15 pm` on a 12-hour one, `24:00` ends a day but `24:30` is no time,
  // and Tigrinya `ሰዓት 3 ናይ ንግሆ` is 3 on the Ethiopian clock, counted
  // from dawn.
  relation hour_value(NodeId, u64);
  hour_value(n, *h) <-- temporal(n), value_of(n, "hour", 0, h);
  relation past_the_hour(NodeId);
  past_the_hour(n) <-- value_of(n, "minute", 0, m), if *m > 0;
  past_the_hour(n) <-- value_of(n, "second", 0, s), if *s > 0;
  past_the_hour(n) <-- numeral(n, "second", 0, _, _, true);
  relation on_licensed_clock(NodeId);
  on_licensed_clock(n) <--
    hour_value(n, h), licensed_clock(o), clock_hours(o, first, last, whole),
    if first <= h && h <= last, if !*whole;
  on_licensed_clock(n) <--
    hour_value(n, h), licensed_clock(o), clock_hours(o, first, last, true),
    if first <= h && h <= last, !past_the_hour(n);
  violation(n, Rule::T4, "an hour is an hour of a clock the locale licenses") <--
    temporal(n), has(n, "hour"), !on_licensed_clock(n);
  relation on_licensed_twelve_hour_clock(NodeId);
  on_licensed_twelve_hour_clock(n) <--
    hour_value(n, h), licensed_clock(o), twelve_hour_clock(o), clock_hours(o, first, last, _),
    if first <= h && h <= last;
  violation(n, Rule::T4, "an hour with a meridiem is an hour of a twelve-hour clock the locale licenses") <--
    temporal(n), has(n, "meridiem"), has(n, "hour"),
    !on_licensed_twelve_hour_clock(n);
  violation(n, Rule::T4, "a meridiem requires an hour") <--
    temporal(n), has(n, "meridiem"), !has(n, "hour");
  violation(n, Rule::T4, "a minute is 0 to 59") <--
    temporal(n), as_read(n, "minute", _, minute), if !minute_or_second(minute);
  violation(n, Rule::T4, "a second is 0 to 59") <--
    temporal(n), as_read(n, "second", _, second), if !minute_or_second(second);
}
