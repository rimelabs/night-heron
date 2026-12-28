//! The rules on a Quantity: its value (N1–N4), its magnitude (N5), its
//! approximation (N7, which an Interval shares), its unit group (N8, N10,
//! N12, Q2, Q3, U1, U2), its chain (Q1, Q4), and its digits (Q5).

/// Whether a value is a digit run without a leading zero (`5`, `100`).
pub(super) fn positive_without_leading_zero(value: &str) -> bool {
    super::ascii_digits(value) && !value.starts_with('0')
}

ascent::ascent_source! {
  /// N1–N5, N7, N8, N10, N12, Q1–Q5, U1, U2.
  quantity_rules:

  // N1: a Quantity has an integer, a decimal tail, a fraction or chain
  // parts; numerator and denominator go together.
  relation has_a_value(NodeId);
  has_a_value(n) <--
    quantity(n), has(n, f),
    if matches!(*f, "integer" | "decimal_tail" | "numerator" | "denominator" | "part");
  violation(n, Rule::N1, "a Quantity has an integer, a decimal tail, a fraction or chain parts") <--
    quantity(n), !has_a_value(n);
  violation(n, Rule::N1, "numerator and denominator go together") <--
    quantity(n), has(n, "numerator"), !has(n, "denominator");
  violation(n, Rule::N1, "numerator and denominator go together") <--
    quantity(n), has(n, "denominator"), !has(n, "numerator");

  // N2: a decimal tail and a fraction are never both present.
  relation has_a_fraction(NodeId);
  has_a_fraction(n) <-- quantity(n), has(n, "numerator");
  has_a_fraction(n) <-- quantity(n), has(n, "denominator");
  violation(n, Rule::N2, "a decimal tail and a fraction are never both present") <--
    has_a_fraction(n), has(n, "decimal_tail");

  // N3: a denominator is never zero.
  violation(n, Rule::N3, "a denominator is never zero") <--
    quantity(n), as_read(n, "denominator", _, denominator), if all_zeros(denominator);

  // N4: a power excludes a decimal tail, a fraction and a magnitude.
  violation(n, Rule::N4, "a power excludes a decimal tail, a fraction and a magnitude") <--
    quantity(n), has(n, "power"), has(n, f),
    if matches!(*f, "decimal_tail" | "numerator" | "denominator" | "magnitude");

  // N5: a magnitude and its written form go together.
  violation(n, Rule::N5, "magnitude goes with its written form") <--
    quantity(n), has(n, "magnitude"), !has(n, "magnitude_written");
  violation(n, Rule::N5, "magnitude_written goes with a magnitude") <--
    quantity(n), has(n, "magnitude_written"), !has(n, "magnitude");

  // N7: an approximation and its written form go together, on a Quantity
  // and on an Interval.
  relation approximable(NodeId);
  approximable(n) <-- node(n, t), if matches!(*t, "Quantity" | "Interval");
  violation(n, Rule::N7, "approximation goes with its written form") <--
    approximable(n), has(n, "approximation"), !has(n, "approximation_written");
  violation(n, Rule::N7, "approximation_written goes with an approximation") <--
    approximable(n), has(n, "approximation_written"), !has(n, "approximation");

  // N8: the written form of a unit goes with a unit or, without one, a
  // per_unit; a unit, or a rate's denominators when there is no unit,
  // carries its written form. A chain link's unit completed from the chain
  // family (the inch of `5'4"`) is the one exemption.
  violation(n, Rule::N8, "unit_written goes with a unit or, without one, a per_unit") <--
    quantity(n), has(n, "unit_written"), !has(n, "unit"), !has(n, "per_unit");
  relation writes_a_unit(NodeId);
  writes_a_unit(n) <-- quantity(n), has(n, "unit");
  writes_a_unit(n) <-- quantity(n), has(n, "per_unit");
  relation unit_completed_from_chain(NodeId);
  unit_completed_from_chain(p) <-- is_chain_link(p), has(p, "unit");
  violation(n, Rule::N8, "a unit, or a rate's denominators without a unit, carries its written form") <--
    writes_a_unit(n), !has(n, "unit_written"), !unit_completed_from_chain(n);

  // N10: unit_denominator_amount is the amount on the first per_unit, a
  // digit run without a leading zero.
  violation(n, Rule::N10, "unit_denominator_amount is the amount on the first per_unit, so it requires a per_unit") <--
    quantity(n), has(n, "unit_denominator_amount"), !has(n, "per_unit");
  violation(n, Rule::N10, "unit_denominator_amount is a digit run without a leading zero") <--
    quantity(n), as_read(n, "unit_denominator_amount", _, amount),
    if !positive_without_leading_zero(amount);

  // A unit key's factors.
  relation factor_count(NodeId, &'static str, usize, usize);
  factor_count(n, f, i, c) <-- text(n, f, i, _), unit_factor(n, f, i, _, _, _),
    agg c = count() in unit_factor(n, f, i, _, _, _);
  // A unit key that names a single unit: one factor, no constant divisor.
  relation single_unit(NodeId, &'static str, usize, FactorKind, Value);
  single_unit(n, f, i, *kind, name.clone()) <--
    factor_count(n, f, i, 1), unit_factor(n, f, i, 0, kind, name), !unit_constant(n, f, i);

  // N12: a minor-unit amount is in the minor unit of a currency, one with
  // a minor unit (ISO 4217 minor digits above 0): `50¢` is fifty cents and
  // 50 centavos of a Colombian peso are an amount, while `5¢` as yen has no
  // minor unit to be in.
  // A unit that is exactly one currency: one single unit, measuring a
  // currency (`curr-jpy`; neither `curr-jpy-meter` nor `square-curr-usd`).
  relation money_unit(NodeId, Value);
  money_unit(n, code.clone()) <--
    single_unit(n, "unit", 0, FactorKind::Currency, code), single_count(n, "unit", 0, 1),
    unit_single(n, "unit", 0, 0, measured), currency_quantity(measured);
  relation is_money(NodeId);
  is_money(n) <-- money_unit(n, _);
  violation(n, Rule::N12, "denomination requires a unit that is one currency") <--
    quantity(n), has(n, "denomination"), !is_money(n);
  violation(n, Rule::N12, "a minor-unit amount needs a currency with a minor unit") <--
    quantity(n), has(n, "denomination"), money_unit(n, code), currency_minor_digits(code, 0);

  // Q3: a currency is never the denominator of a currency, by what the unit
  // group measures: a currency above the line and below it (`$/€`, `USD/USD`),
  // whatever the keys are named. `$40/person` and `kWh/$` are rates.
  violation(n, Rule::Q3, "a currency never has a currency denominator") <--
    currency_base(currency), base_unit(n, true, currency), base_unit(n, false, currency);

  // Q2: a ratio unit, one CLDR's quantity `portion` measures (percent,
  // permille, permyriad, karat), is a whole unit, never one unit of a
  // product: `5%` and `5%/yr` are, `percent-meter` and `‰wpm` are not.
  relation single_count(NodeId, &'static str, usize, usize);
  single_count(n, f, i, c) <-- known_unit(n, f, i),
    agg c = count() in unit_single(n, f, i, _, _);
  violation(n, Rule::Q2, "a ratio unit (percent, permille, permyriad) never combines with another unit") <--
    unit_single(n, f, i, _, quantity), ratio_quantity(quantity),
    single_count(n, f, i, c), if *c > 1;

  // U1: a unit is a known unit: a CLDR core unit identifier built from
  // CLDR's simple units (with any SI or binary prefix and power) and the
  // currencies CLDR knows, or a private-use unit the list declares
  // (`xxx-beat`). `kilowatt-hour`, `curr-xof`, `square-xxx-angstrom`
  // are; `kilo-flurb`, `curr-zzz` and an unlisted `xxx-flurb` are not. This
  // holds in every locale: no locale's table decides which units exist.
  violation(n, Rule::U1, "a unit and each per_unit is a CLDR unit or a listed private-use unit") <--
    unit_key(n, f, i), !known_unit(n, f, i);

  // U2: a written form the locale's language reads writes one of the
  // units it reads it as (`Locale::units_read`), and in a locale without
  // tables one of the units CLDR lists for it. `$` writes curr-usd and,
  // as an alternative, curr-aud or curr-cad in English, and never
  // curr-eur; `kg` never writes a pound; Swedish `kr` writes the krona. A
  // form nothing lists (`bucks`, en's lone `P`) writes any unit.
  relation written_as(NodeId, Value);
  written_as(n, u.clone()) <-- quantity(n), text(n, "unit", 0, u);
  written_as(n, u.clone()) <-- quantity(n), !has(n, "unit"), text(n, "per_unit", 0, u);
  violation(n, Rule::U2, "a written form the locale lists writes one of its listed units") <--
    text(n, "unit_written", 0, form), listed_form(form), written_as(n, unit),
    !written_unit(form, unit);

  // Q1: a chain has at least two parts, and its outer node carries no
  // value, unit or magnitude; every link has an integer and a unit and no
  // magnitude; every link but the last is an integer; the units are single
  // units that strictly descend within a chain family.
  relation chain_link(NodeId, usize, NodeId);
  chain_link(q, i, p) <-- quantity(q), child(q, "part", i, p);
  relation is_chain_link(NodeId);
  is_chain_link(p) <-- chain_link(_, _, p);
  // What a quantity measures: its unit group's quantity, or a chain's
  // first link's. A quantity carries units when it has a unit or a
  // per_unit, or is a chain whose first link does.
  relation measure_of(NodeId, Value);
  measure_of(n, m.clone()) <-- measures(n, m);
  measure_of(q, m.clone()) <-- chain_link(q, 0, p), measures(p, m);
  relation carries_units(NodeId);
  carries_units(n) <-- quantity(n), has(n, "unit");
  carries_units(n) <-- quantity(n), has(n, "per_unit");
  carries_units(q) <-- chain_link(q, 0, p), has(p, "unit");
  counted(n, "part") <-- quantity(n), has(n, "part");
  violation(n, Rule::Q1, "a chain has at least two parts") <--
    quantity(n), count_of(n, "part", parts), if *parts < 2;
  violation(n, Rule::Q1, "the outer node of a chain carries no value, unit or magnitude") <--
    quantity(n), has(n, "part"), has(n, f),
    if matches!(*f, "integer" | "decimal_tail" | "numerator" | "denominator" | "power" | "unit" | "magnitude");
  violation(p, Rule::Q1, "every link of a chain has an integer") <--
    chain_link(_, _, p), !has(p, "integer");
  violation(p, Rule::Q1, "every link of a chain has a unit") <--
    chain_link(_, _, p), !has(p, "unit");
  violation(p, Rule::Q1, "a chain link carries no magnitude") <--
    chain_link(_, _, p), has(p, "magnitude");
  relation fractional(NodeId);
  fractional(p) <-- has(p, "decimal_tail");
  fractional(p) <-- has(p, "numerator");
  violation(p, Rule::Q1, "every link of a chain but the last is an integer") <--
    chain_link(q, i, p), !last(q, "part", i), fractional(p);
  relation link_has_single_unit(NodeId);
  link_has_single_unit(p) <-- chain_link(_, _, p), single_unit(p, "unit", 0, _, _);
  violation(p, Rule::Q1, "a chain link's unit is a single unit") <--
    chain_link(_, _, p), has(p, "unit"), !link_has_single_unit(p);
  // Consecutive links descend within a chain family: CLDR's mixed units
  // (`5'4"` foot and inch, `1 m 80 cm`, `2:30` minute and second, `11 st
  // 4 lb`) and the conventional chains the ontology adds (`2h 30m`,
  // `40°26′46″`). A family may skip a unit (`3 d 20 min`); `5 km 300 ft`
  // crosses systems and `3 min 2 h` ascends.
  relation link_unit(NodeId, usize, Value);
  link_unit(q, i, unit.clone()) <-- chain_link(q, i, p), text(p, "unit", 0, unit);
  relation descends(Value, Value);
  descends(larger, smaller) <--
    chain_unit(larger, family, rank), chain_unit(smaller, family, lower), if rank < lower;
  violation(q, Rule::Q1, "consecutive chain units descend within a chain family") <--
    link_unit(q, i, larger), link_unit(q, j, smaller), if *j == i + 1,
    !descends(larger, smaller);

  // Q4: an approximation never applies to a chain.
  violation(n, Rule::Q4, "an approximation never applies to a chain") <--
    quantity(n), has(n, "approximation"), has(n, "part");

  // Q5: a leading-zero run is never a count; chain links (`00:14:32`)
  // keep the digits as written.
  violation(n, Rule::Q5, "a leading-zero run is never a count") <--
    quantity(n), reading(n, "integer", 0, digits), !is_chain_link(n),
    if digits.len() > 1 && digits.starts_with('0');
}
