//! The rules on a DistributivePair: its parts (P1, X1), their units (P2,
//! P7) and the values its role allows (P3–P6, P8).

ascent::ascent_source! {
  /// P1–P8, X1.
  pair_rules:

  relation pair(NodeId);
  pair(p) <-- node(p, "DistributivePair");
  relation pair_role(NodeId, Value);
  pair_role(p, role.clone()) <-- pair(p), text(p, "role", 0, role);
  relation pair_part(NodeId, usize, NodeId);
  pair_part(p, i, c) <-- pair_role(p, _), child(p, "part", i, c);
  counted(p, "part") <-- pair(p);

  // P1: a pair has two parts, or three for a role that takes a third part
  // (`three_part_roles`), or any number for a role whose part count is
  // open (`open_part_roles`).
  violation(p, Rule::P1, "a pair has at least two parts") <--
    pair(p), count_of(p, "part", parts), if *parts < 2;
  violation(p, Rule::P1, "this role takes exactly two parts") <--
    pair_role(p, role), !three_part_role(role), !open_part_role(role),
    count_of(p, "part", parts), if *parts > 2;
  violation(p, Rule::P1, "this role takes two or three parts") <--
    pair_role(p, role), three_part_role(role), count_of(p, "part", parts), if *parts > 3;

  // X1: every part of a pair is a Quantity.
  violation(p, Rule::X1, "every part of a DistributivePair is a Quantity") <--
    pair_part(p, _, c), !quantity(c);

  // The role as the vocabulary types it; the rules on values read it.
  relation role_of(NodeId, PairRole);
  role_of(p, role) <-- pair_role(p, text), if let Some(role) = PairRole::parse(text);

  // P2: the parts are all unitless or all share one unit group, except for
  // a drug strength and dimensions.
  relation units_may_differ(NodeId);
  units_may_differ(p) <--
    role_of(p, role), if matches!(role, PairRole::DrugStrength | PairRole::Dimensions);
  unit_group_compared(a, b) <--
    pair_role(p, _), !units_may_differ(p), pair_part(p, _, a), pair_part(p, _, b);
  violation(p, Rule::P2, "the parts carry no unit or all the same unit group") <--
    pair_role(p, _), !units_may_differ(p),
    pair_part(p, _, a), pair_part(p, _, b), unit_groups_differ(a, b);

  // P7: the parts that carry units measure one quantity, whatever the
  // role: `10 ft × 12 ft × 8 ft` and `2 m × 30 cm` are dimensions, `5/325
  // mg` a drug strength; `2 m × 3 kg` is neither.
  violation(p, Rule::P7, "the parts that carry units measure one quantity") <--
    pair_part(p, _, a), pair_part(p, _, b), measure_of(a, x), measure_of(b, y), if x != y;

  // The first two parts' values.
  relation pair_values(NodeId, PairRole, Number, Number);
  pair_values(p, *role, x.clone(), y.clone()) <--
    role_of(p, role), pair_part(p, 0, a), pair_part(p, 1, b), number(a, x), number(b, y);

  // A role whose parts' values a rule bounds ([`PairRole::value_rule`]):
  // each Quantity part has a value the rules compare, and one that has none
  // (a chain, `10^5000`) breaks the role's rule, as no bound can be shown
  // to hold. A part that is no Quantity is X1's.
  relation numbered(NodeId);
  numbered(n) <-- number(n, _);
  violation(p, rule, "a part this role bounds has a value the rules compare") <--
    role_of(p, role), if let Some(rule) = role.value_rule(),
    pair_part(p, _, c), quantity(c), !numbered(c);

  // P3: an out-of or attempt line's first part does not exceed its second.
  violation(p, Rule::P3, "an out-of or attempt-line pair's first part does not exceed its second") <--
    pair_values(p, role, x, y), if matches!(role, PairRole::OutOf | PairRole::AttemptLine), if x > y;

  // P4: a split's parts are percentages, from 0 to 100.
  violation(p, Rule::P4, "a split's parts are from 0 to 100") <--
    role_of(p, PairRole::Split), pair_part(p, _, c), number(c, x),
    if *x > Number::from(100) || x.is_negative();

  // P5: a vitals pair descends, both parts within the range of one
  // pressure unit: `120/80` in millimetres of mercury, `12/8` in
  // centimetres of mercury (as Arabic and Romanian write it).
  relation vitals_fit(NodeId);
  vitals_fit(p) <--
    pair_values(p, PairRole::Vitals, x, y), if x > y,
    vitals_range(_, low, high),
    if low <= x && x <= high && low <= y && y <= high;
  violation(p, Rule::P5, "a vitals pair descends, both parts within the range of one pressure unit") <--
    pair_values(p, PairRole::Vitals, _, _), !vitals_fit(p);

  // P6: every ingredient of a ratio is positive (`2:1:0` and `0:1` are no
  // ratio); odds and a rate in a population have a positive second part,
  // their first may be none (`0 per 100,000`).
  violation(p, Rule::P6, "a ratio's parts are positive") <--
    role_of(p, PairRole::Ratio), pair_part(p, _, c), number(c, y), if !y.is_positive();
  violation(p, Rule::P6, "odds and a rate in a population have positive parts after the first") <--
    role_of(p, role), if matches!(role, PairRole::Odds | PairRole::RateInPopulation),
    pair_part(p, i, c), if *i > 0, number(c, y), if !y.is_positive();

  // P8: a cricket total is a whole number of runs and a whole number of
  // wickets lost, at most ten: `370-8` is three hundred seventy for eight,
  // `370-12`, `370-2.5`, `370.5-2` and `-5-2` no total.
  violation(p, Rule::P8, "a cricket total is whole runs and whole wickets lost, at most ten") <--
    pair_values(p, PairRole::RunsWickets, runs, wickets),
    if runs.natural().is_none() || !wickets.natural().is_some_and(|wickets| wickets <= 10);
}
