//! The rules on a Text's shape (B37) and on the constructions: a
//! HeadedNumber (B43, C3), an Address and its Street (AD1–AD4) and a
//! Sequence (B45).

/// Whether the number `high`, led by no zero, is above `low`, each a run of
/// decimal digits of any script (`98` to `102`, `08` to `9`; not `100` to
/// `02`); a value that is no number runs neither way, so it is not refused.
pub(super) fn ascending(low: &str, high: &str) -> bool {
    let (Some(low), Some(high)) = (
        crate::digits::ascii_run(low),
        crate::digits::ascii_run(high),
    ) else {
        return true;
    };
    !high.starts_with('0')
        && crate::signature::compare_digit_strings(high.as_bytes(), low.as_bytes()).is_gt()
}

ascent::ascent_source! {
  /// B37, B43, C3, AD1–AD4, B45.
  construction_rules:

  // B37: a Text has exactly one of four shapes: words; written with an
  // expansion; spelled; a symbol with an optional reading. An expansion
  // has both written and expansion, an expansion class goes with them, and
  // a reading needs its symbol.
  relation shape_field(&'static str, &'static str);
  shape_field("words", "words");
  shape_field("expansion", "written");
  shape_field("expansion", "expansion");
  shape_field("expansion", "expansion_class");
  shape_field("spelled", "spelled");
  shape_field("symbol", "symbol");
  shape_field("symbol", "reading");
  relation text_shape(NodeId, &'static str);
  text_shape(n, shape) <-- node(n, "Text"), shape_field(shape, f), has(n, f);
  relation shapes_of_text(NodeId, usize);
  shapes_of_text(n, c) <-- node(n, "Text"), agg c = count() in text_shape(n, _);
  violation(n, Rule::B37, "a Text has exactly one of four shapes: words; written with expansion; spelled; symbol with an optional reading") <--
    shapes_of_text(n, shapes), if *shapes != 1;
  violation(n, Rule::B37, "an expansion has both written and expansion") <--
    node(n, "Text"), has(n, "written"), !has(n, "expansion");
  violation(n, Rule::B37, "an expansion has both written and expansion") <--
    node(n, "Text"), has(n, "expansion"), !has(n, "written");
  violation(n, Rule::B37, "an expansion class goes with written and expansion") <--
    node(n, "Text"), has(n, "expansion_class"), !has(n, "written");
  violation(n, Rule::B37, "an expansion class goes with written and expansion") <--
    node(n, "Text"), has(n, "expansion_class"), !has(n, "expansion");
  violation(n, Rule::B37, "a reading needs its symbol") <--
    node(n, "Text"), has(n, "reading"), !has(n, "symbol");

  // B43: a HeadedNumber has a head.
  violation(h, Rule::B43, "a HeadedNumber has a head") <--
    node(h, "HeadedNumber"), !has(h, "head");

  // C3: one more number than coordinators, every number of one scheme or
  // construction.
  counted(h, "number"), counted(h, "coordinator") <-- node(h, "HeadedNumber");
  violation(h, Rule::C3, "a HeadedNumber has one more number than coordinators") <--
    node(h, "HeadedNumber"), count_of(h, "number", numbers),
    count_of(h, "coordinator", coordinators), if *numbers != coordinators + 1;
  relation shape(NodeId, &'static str, Option<Value>);
  shape(n, "Identifier", Some(scheme.clone())) <-- node(n, "Identifier"), text(n, "scheme", 0, scheme);
  shape(n, "SequencePosition", Some(construction.clone())) <--
    node(n, "SequencePosition"), text(n, "construction", 0, construction);
  shape(n, t, None) <-- node(n, t), if !matches!(*t, "Identifier" | "SequencePosition");
  violation(h, Rule::C3, "every governed number has the same scheme or construction") <--
    child(h, "number", _, a), child(h, "number", _, b), node(h, "HeadedNumber"),
    shape(a, s, x), shape(b, t, y), if s != t || x != y;

  // AD1: a region only after a locality; a postal code only after a
  // locality or a region.
  violation(a, Rule::AD1, "a region is only admitted after a locality") <--
    node(a, "Address"), has(a, "region"), !has(a, "locality");
  violation(a, Rule::AD1, "a postal code is only admitted after a locality or region") <--
    node(a, "Address"), has(a, "postal_code"), !has(a, "locality"), !has(a, "region");

  // AD2: a Street is always the street of an Address.
  relation street_of_address(NodeId);
  street_of_address(s) <-- node(a, "Address"), child(a, "street", _, s);
  violation(s, Rule::AD2, "a Street is always the street of an Address") <--
    node(s, "Street"), !street_of_address(s);

  // AD3: an address's postal code has the postal scheme.
  violation(a, Rule::AD3, "an address's postal code has scheme postal") <--
    node(a, "Address"), child(a, "postal_code", 0, code), text(code, "scheme", 0, scheme),
    if &**scheme != "postal";

  // AD4: a house number's hyphen said (`~separator_reading spoken`) is the
  // range word the address verbalizer says it by, so the range runs from
  // the lower number to the higher, the higher led by no zero (`22-30`
  // "twenty-two to thirty"; `40-11` and `100-02` are no range), the numbers in
  // digits of any script (`１８-１２`).
  violation(n, Rule::AD4, "a house number range runs from the lower number to the higher") <--
    node(a, "Address"), child(a, "house_number", _, n),
    attribute(n, name, value),
    if &**name == "separator_reading" && &**value == "spoken",
    text(n, "separator", 1, separator), if &**separator == "hyphen",
    text(n, "segment", 0, low), text(n, "segment", 1, high),
    if !ascending(low, high);

  // B45: a Sequence has at least two items, none of them a Sequence.
  counted(s, "item") <-- node(s, "Sequence");
  violation(s, Rule::B45, "a Sequence has at least two items") <--
    node(s, "Sequence"), count_of(s, "item", items), if *items < 2;
  violation(s, Rule::B45, "a Sequence item is never itself a Sequence") <--
    node(s, "Sequence"), child(s, "item", _, item), node(item, "Sequence");
}
