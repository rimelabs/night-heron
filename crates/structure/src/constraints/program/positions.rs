//! The rules on a SequencePosition (S1–S4) and an IndexVector (V1–V4).

/// Whether a value is a roman numeral's value, 1 to 3999 (zero is S1's),
/// in ASCII digits with any leading zeros.
pub(super) fn at_most_3999(value: &str) -> bool {
    let significant = super::significant(value);
    super::ascii_digits(value)
        && (significant.len() <= 3
            || significant.len() == 4 && (b'1'..=b'3').contains(&significant.as_bytes()[0]))
}

/// Whether a value is a network address octet, 0 to 255, in ASCII digits
/// with any leading zeros.
pub(super) fn octet(value: &str) -> bool {
    let significant = super::significant(value);
    super::ascii_digits(value)
        && (significant.len() <= 2
            || significant.len() == 3 && significant.parse::<u16>().is_ok_and(|octet| octet <= 255))
}

ascent::ascent_source! {
  /// S1–S4, V1–V4.
  position_rules:

  relation position(NodeId);
  position(n) <-- node(n, "SequencePosition");

  // S1: a position is at least 1.
  violation(n, Rule::S1, "a position is at least 1") <--
    position(n), as_read(n, "value", _, value), if all_zeros(value);

  // S2: a roman numeral is at most 3999.
  violation(n, Rule::S2, "a roman numeral is at most 3999") <--
    position(n), text(n, "written_form", _, form), if &**form == "roman",
    as_read(n, "value", _, value), if !at_most_3999(value);

  // S3: a regnal, series or numbered-name position exists only inside a
  // HeadedNumber.
  relation headed(NodeId);
  headed(n) <-- parent(n, p), node(p, "HeadedNumber");
  violation(n, Rule::S3, "a regnal, series or numbered-name position is only licensed inside a HeadedNumber") <--
    position(n), text(n, "construction", 0, construction),
    if matches!(&**construction, "regnal" | "series" | "numbered_name"),
    !headed(n);

  // S4: a written ordinal suffix is one the locale licenses, compared
  // case-insensitively with raised letters read at the baseline, and agrees
  // with the value under its language's ordinal rules: English `21st` and
  // `22ⁿᵈ`, not `21th`; Romanian
  // `al 2-lea`; Korean `2째`.
  relation position_suffix(NodeId, Value);
  position_suffix(n, suffix.clone()) <--
    position(n), text(n, "suffix_written", 0, suffix);
  relation licensed_position_suffix(NodeId, Value, Value);
  licensed_position_suffix(n, l.clone(), c.clone()) <--
    position_suffix(n, suffix), licensed_ordinal_suffix(l, c, licensed),
    if ordinal_suffix_matches(suffix, licensed);
  relation position_suffix_licensed(NodeId);
  position_suffix_licensed(n) <-- licensed_position_suffix(n, _, _);
  violation(n, Rule::S4, "a written ordinal suffix is one the locale licenses") <--
    position_suffix(n, _), !position_suffix_licensed(n);
  relation position_suffix_agrees(NodeId);
  position_suffix_agrees(n) <--
    licensed_position_suffix(n, l, c), value_of(n, "value", 0, position),
    if suffix_agrees(l, c, *position);
  violation(n, Rule::S4, "a written ordinal suffix the locale licenses agrees with the value under its language's ordinal rules") <--
    position_suffix_licensed(n), valued(n, "value", 0), !position_suffix_agrees(n);

  relation index_vector(NodeId);
  index_vector(n) <-- node(n, "IndexVector");
  counted(n, "component") <-- index_vector(n);
  relation index_scheme(NodeId, Value);
  index_scheme(n, scheme.clone()) <-- index_vector(n), text(n, "scheme", _, scheme);

  // V1: an IndexVector has at least two components.
  violation(n, Rule::V1, "an IndexVector has at least two components") <--
    index_vector(n), count_of(n, "component", components), if *components < 2;

  // V2: a digit component has at most four digits.
  violation(n, Rule::V2, "a digit component has at most four digits") <--
    index_vector(n), as_read(n, "component", _, component),
    if ascii_digits(component) && component.len() > 4;

  // V3: a network address has exactly four digit components, each at most
  // 255.
  violation(n, Rule::V3, "a network address has exactly four digit components, each at most 255") <--
    index_scheme(n, scheme), if &**scheme == "network_address",
    count_of(n, "component", components), if *components != 4;
  violation(n, Rule::V3, "a network address has exactly four digit components, each at most 255") <--
    index_scheme(n, scheme), if &**scheme == "network_address",
    as_read(n, "component", _, component), if !octet(component);

  // V4: chapter:verse has exactly two digit components, separated by a
  // verse separator the locale licenses: `John 3:16`; Romanian `Matei 5,9`
  // with a comma.
  violation(n, Rule::V4, "chapter:verse has exactly two digit components") <--
    index_scheme(n, scheme), if &**scheme == "chapter_verse",
    count_of(n, "component", components), if *components != 2;
  violation(n, Rule::V4, "chapter:verse has exactly two digit components") <--
    index_scheme(n, scheme), if &**scheme == "chapter_verse",
    as_read(n, "component", _, component), if !ascii_digits(component);
  violation(n, Rule::V4, "chapter and verse are separated by a verse separator the locale licenses") <--
    index_scheme(n, scheme), if &**scheme == "chapter_verse",
    text(n, "separator", 0, separator), !licensed_verse_separator(separator);
}
