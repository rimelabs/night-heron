//! The rules on an Interval: its endpoints (R1, R5, R6), their order (R2,
//! R3) and an abbreviated end (R4).

ascent::ascent_source! {
  /// R1–R6.
  interval_rules:

  relation endpoints(NodeId, NodeId, NodeId);
  endpoints(i, a, b) <-- node(i, "Interval"), child(i, "from", 0, a), child(i, "to", 0, b);
  relation endpoint(NodeId, NodeId);
  endpoint(i, a) <-- endpoints(i, a, _);
  endpoint(i, b) <-- endpoints(i, _, b);
  relation alike_endpoints(NodeId, NodeId, NodeId, &'static str);
  alike_endpoints(i, a, b, t) <-- endpoints(i, a, b), node(a, t), node(b, t);

  // R5: an endpoint is never itself an Interval or a DistributivePair.
  violation(i, Rule::R5, "an endpoint is never an Interval or a DistributivePair") <--
    endpoint(i, e), node(e, t), if matches!(*t, "Interval" | "DistributivePair");

  // R6: an approximation applies to the whole range, never an endpoint.
  violation(i, Rule::R6, "an endpoint carries no approximation; it belongs on the Interval") <--
    endpoint(i, e), quantity(e), has(e, "approximation");

  // R1: the endpoints share one type, a type the schema does not know
  // included (`<Foo>` to `<Bar>` is not a range), and, for quantities,
  // carry units both or neither, after distribution; units they carry
  // measure one quantity. `70-72 km`, `500 m–2 km`, `1 h to 90 min` and
  // `5'–5'6"` are ranges; `5 km–3 kg` is not, nor `5 km–6`.
  violation(i, Rule::R1, "the endpoints share one type") <--
    endpoints(i, a, b), node(a, s), node(b, t), if s != t;
  violation(i, Rule::R1, "the endpoints share one type") <--
    endpoints(i, a, b), unknown_type(a, s), unknown_type(b, t), if s != t;
  violation(i, Rule::R1, "quantity endpoints both carry units or neither does") <--
    alike_endpoints(i, a, b, "Quantity"), carries_units(a), !carries_units(b);
  violation(i, Rule::R1, "quantity endpoints both carry units or neither does") <--
    alike_endpoints(i, a, b, "Quantity"), carries_units(b), !carries_units(a);
  violation(i, Rule::R1, "quantity endpoints that carry units measure one quantity") <--
    alike_endpoints(i, a, b, "Quantity"), measure_of(a, x), measure_of(b, y), if x != y;

  // R2: a quantity interval whose endpoints share one unit group runs from
  // the smaller value to the larger. The unit group sets a value's worth
  // beyond its number (a magnitude is part of the number, `1M–900K` is
  // refused). `500 m–2 km` and `6 km/h–5 km/min` are in two unit groups and
  // are not compared; `9–7 km/h` is refused, and so is `5–5`. Endpoints
  // that are both negative powers of one base are a serial dilution, which
  // is written from the strongest and runs down (`10⁻¹–10⁻⁶`, `10⁻³–10⁻⁵
  // M`); positive powers are ordered by value (`10⁶–10³` is refused), and
  // `10⁻³–10⁻³` is still no range. An endpoint written as a number the
  // rules cannot value (`10⁵⁰⁰⁰`) cannot be shown in order, so it is
  // refused; a compound endpoint (`2h30m`) has no one value to compare.
  unit_group_compared(a, b) <-- alike_endpoints(_, a, b, "Quantity");
  // `(node, base)`: a quantity that is a bare negative power of a whole
  // base (`10⁻³` and `10⁻³ M` are powers of 10; `10³` is no negative power,
  // `2.5⁻³` no power of a whole base).
  relation bare_power(NodeId, Value);
  bare_power(n, base.clone()) <--
    quantity(n), text(n, "power", 0, power), if power.starts_with('-'),
    as_read(n, "integer", 0, base),
    !has(n, "decimal_tail"), !has(n, "numerator");
  relation powers_of_one_base(NodeId);
  powers_of_one_base(i) <--
    alike_endpoints(i, a, b, "Quantity"), bare_power(a, x), bare_power(b, y),
    if significant(x) == significant(y);
  violation(i, Rule::R2, "a quantity interval in one unit group runs from the smaller value to the larger") <--
    alike_endpoints(i, a, b, "Quantity"), !unit_groups_differ(a, b),
    !powers_of_one_base(i), number(a, x), number(b, y), if x > y;
  violation(i, Rule::R2, "a quantity interval's endpoints differ") <--
    alike_endpoints(i, a, b, "Quantity"), !unit_groups_differ(a, b),
    number(a, x), number(b, y), if x == y;
  violation(i, Rule::R2, "a quantity interval's endpoints have values the rules compare") <--
    alike_endpoints(i, a, b, "Quantity"), !unit_groups_differ(a, b),
    has(a, "integer"), !numbered(a);
  violation(i, Rule::R2, "a quantity interval's endpoints have values the rules compare") <--
    alike_endpoints(i, a, b, "Quantity"), !unit_groups_differ(a, b),
    has(b, "integer"), !numbered(b);

  // R3: calendar endpoints run from the earlier to the later
  // ([`CalendarDate::after`]). Endpoints that both write the year are
  // ordered by it (`May 20, 2020-March 15, 2020` falls); an endpoint that
  // leaves out its year may lie a year before or after the other, so only
  // a day inversion within one month falls (`December 28-January 3, 2021`
  // and `24 December-2 January` are ranges, `March 25-20` is not). In an
  // era counting backward the years run from the larger to the smaller
  // (`428-348 BC`, `50 BC-30 BCE`; `1918-1914 AD` falls); an era counting
  // backward comes before one counting forward (`50 BC-30 AD`; `30 AD-50
  // BC` falls). Fiscal periods run by year, then by the month each opens
  // with (`Q4 2023-Q1 2024`, `H1 2024-Q3 2024`; `Q4 2024-H1 2024` falls).
  relation backward_dated(NodeId);
  backward_dated(i) <-- endpoint(i, e), text(e, "era", 0, x), backward_era(x);
  // The endpoints' eras count in opposite directions.
  relation opposite_eras(NodeId);
  opposite_eras(i) <--
    endpoints(i, a, b), text(a, "era", 0, x), backward_era(x),
    text(b, "era", 0, y), !backward_era(y);
  opposite_eras(i) <--
    endpoints(i, a, b), text(a, "era", 0, x), !backward_era(x),
    text(b, "era", 0, y), backward_era(y);
  violation(i, Rule::R3, "calendar endpoints run from the earlier to the later") <--
    alike_endpoints(i, a, b, "TemporalName"), !backward_dated(i),
    calendar_date(a, x), calendar_date(b, y), if x.after(y, false);
  violation(i, Rule::R3, "years an era counting backward dates run from the larger to the smaller") <--
    alike_endpoints(i, a, b, "TemporalName"), backward_dated(i), !opposite_eras(i),
    calendar_date(a, x), calendar_date(b, y), if x.after(y, true);
  violation(i, Rule::R3, "an era counting backward comes before one counting forward") <--
    endpoints(i, a, b), text(a, "era", 0, x), !backward_era(x),
    text(b, "era", 0, y), backward_era(y);
  // A fiscal period's date: its year and the month of the fiscal year it
  // opens with ([`FiscalPeriod::opening_month`]), ordered as a calendar
  // date is, so a period without its year may wrap one year (`Q4-Q1
  // 2024`). A whole fiscal year has no opening month and runs by its year
  // as a calendar year does (`FY2023-FY2025`).
  relation fiscal_date(NodeId, CalendarDate);
  fiscal_date(n, CalendarDate { year: *y, month: Some(u64::from(m)), day: None }) <--
    node(n, "TemporalName"), text(n, "fiscal_period", 0, p), year_value(n, y),
    if let Some(m) = FiscalPeriod::parse(p).and_then(FiscalPeriod::opening_month);
  violation(i, Rule::R3, "fiscal endpoints run from the earlier period to the later") <--
    alike_endpoints(i, a, b, "TemporalName"), fiscal_date(a, x), fiscal_date(b, y),
    if x.after(y, false);

  // R4: an end written as a suffix of the start is completed from it: the
  // completed field shares the start's length and leading digit, or the
  // completed components their count and first component.
  relation abbreviated(NodeId);
  abbreviated(i) <-- node(i, "Interval"), has(i, "end_abbreviated");
  relation completed_field(&'static str, &'static str);
  completed_field("Quantity", "integer");
  completed_field("TemporalName", "year");
  relation completable(&'static str);
  completable(t) <-- completed_field(t, _);
  completable("IndexVector");
  violation(i, Rule::R4, "end_abbreviated needs completable endpoints") <--
    abbreviated(i), alike_endpoints(i, _, _, t), !completable(t);
  violation(i, Rule::R4, "end_abbreviated needs the completed field on both endpoints") <--
    abbreviated(i), alike_endpoints(i, a, b, t), completed_field(t, f), !has(a, f);
  violation(i, Rule::R4, "end_abbreviated needs the completed field on both endpoints") <--
    abbreviated(i), alike_endpoints(i, a, b, t), completed_field(t, f), !has(b, f);
  violation(i, Rule::R4, "the completed end shares the start's length and leading digit") <--
    abbreviated(i), alike_endpoints(i, a, b, t), completed_field(t, f),
    reading(a, f, 0, x), reading(b, f, 0, y),
    if x.len() != y.len() || x.as_bytes()[0] != y.as_bytes()[0];
  violation(i, Rule::R4, "the completed end shares the start's component count and first component") <--
    abbreviated(i), alike_endpoints(i, a, b, "IndexVector"),
    count_of(a, "component", x), count_of(b, "component", y), if x != y;
  violation(i, Rule::R4, "the completed end shares the start's component count and first component") <--
    abbreviated(i), alike_endpoints(i, a, b, "IndexVector"),
    text(a, "component", 0, x), text(b, "component", 0, y), if x != y;
}
