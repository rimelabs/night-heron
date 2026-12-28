//! The rules on every node: the types a node-valued field accepts
//! (SCHEMA), its text values (E9, DIGITS) and its attachments (ATTACH).

ascent::ascent_source! {
  /// SCHEMA, E9, DIGITS and ATTACH.
  every_node_rules:

  // SCHEMA: a node-valued field holds only the types its schema names.
  violation(c, Rule::SCHEMA, "a node-valued field holds only the types its schema names") <--
    child(p, f, _, c), node(p, t), accepts(t, f, _), node(c, found), !accepts(t, f, found);

  // E9: a text value never contains whitespace.
  violation(n, Rule::E9, "a text value never contains whitespace; anything multi-part is a repeated field") <--
    as_read(n, _, _, value), if value.chars().any(char::is_whitespace);

  // DIGITS: a digit field reads as a numeral of a numeral system the
  // locale licenses: `48` in Latin digits, `٤٨` in Arabic-Indic digits
  // where the locale reads them (Arabic), `᱔᱘` in Ol Chiki (Santali),
  // `፵፰` in additive Ethiopic numerals (Tigrinya); a power may carry a
  // leading `-` (`10−14`).
  violation(n, Rule::DIGITS, "a digit field is a nonempty run of digits of one numeral system the locale licenses") <--
    node(n, t), digit_field(t, f), text(n, f, i, _), !read(n, f, i);

  // ATTACH: the clitics on each side and their functions are parallel lists
  // (Hebrew `ב-5`: proclitic ב, proclitic_function in; Tigrinya `1991ን`:
  // enclitic ን, enclitic_function and); suffix and suffix_function go
  // together.
  relation clitic_side(&'static str, &'static str);
  clitic_side("proclitic", "proclitic_function");
  clitic_side("enclitic", "enclitic_function");
  counted(n, c), counted(n, f) <-- clitic_side(c, f), has(n, c);
  counted(n, c), counted(n, f) <-- clitic_side(c, f), has(n, f);
  violation(n, Rule::ATTACH, "the clitics on each side and their functions are parallel lists") <--
    clitic_side(c, f), count_of(n, c, clitics), count_of(n, f, functions),
    if clitics != functions;
  violation(n, Rule::ATTACH, "suffix and suffix_function go together") <--
    has(n, "suffix"), !has(n, "suffix_function");
  violation(n, Rule::ATTACH, "suffix and suffix_function go together") <--
    has(n, "suffix_function"), !has(n, "suffix");
}
