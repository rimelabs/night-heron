//! The rules on an Identifier: its segments and separators (I1), a
//! telephone number's digit groups (I2), an electronic address (I3) and the
//! word breaks of its labels (I4).

ascent::ascent_source! {
  /// I1–I4.
  identifier_rules:

  relation identifier(NodeId);
  identifier(n) <-- node(n, "Identifier");

  // I1: an Identifier needs a segment unless it is electronic or an
  // extension alone (`x2207`), and an electronic one a host, username,
  // path or segment; separator and segment are parallel lists; every
  // segment is nonempty.
  violation(n, Rule::I1, "an Identifier needs at least one segment unless it is electronic or an extension") <--
    identifier(n), !has(n, "segment"), !has(n, "electronic_kind"), !has(n, "extension");
  relation names_an_address(NodeId);
  names_an_address(n) <--
    identifier(n), has(n, f), if matches!(*f, "host" | "username" | "path" | "segment");
  violation(n, Rule::I1, "an electronic Identifier needs a host, username, path or segment") <--
    identifier(n), has(n, "electronic_kind"), !names_an_address(n);
  counted(n, "separator"), counted(n, "segment") <-- identifier(n);
  violation(n, Rule::I1, "separator and segment are parallel lists") <--
    identifier(n), count_of(n, "separator", separators), count_of(n, "segment", segments),
    if separators != segments;
  violation(n, Rule::I1, "every segment is nonempty") <--
    identifier(n), as_read(n, "segment", _, segment), if segment.is_empty();

  // I1: the first segment is preceded by a leading separator (none, an
  // enclosure, a mark that introduces the number), or by a separator that
  // joins it to a head written before it, unless a country code precedes
  // it.
  relation after_head(NodeId);
  after_head(n) <--
    node(h, "HeadedNumber"), text(h, "head_position", 0, position), if &**position == "before",
    child(h, "number", _, n);
  relation first_separator_allowed(NodeId);
  first_separator_allowed(n) <-- text(n, "separator", 0, separator), leading_separator(separator);
  first_separator_allowed(n) <--
    text(n, "separator", 0, separator), head_separator(separator), after_head(n);
  violation(n, Rule::I1, "the first separator is a leading separator, or joins a head before it, unless a country code precedes it") <--
    identifier(n), text(n, "separator", 0, _), !first_separator_allowed(n),
    !has(n, "country_code");

  // I2: each run of consecutive digit groups of a telephone number fills
  // consecutive groups of a grouping the locale licenses: `412-553-7833`
  // in the North American plan, `020 7946 0000` in the British one, a
  // five-digit number written whole as Saint Helena writes it.
  relation telephone(NodeId);
  telephone(n) <-- identifier(n), text(n, "scheme", 0, scheme), if &**scheme == "telephone";
  // `(node, segment, digits)`: a segment read as digits.
  relation digit_group(NodeId, usize, usize);
  digit_group(n, *i, digits.len()) <-- telephone(n), reading(n, "segment", i, digits);
  relation grouped(NodeId, usize);
  grouped(n, i) <-- digit_group(n, i, _);
  relation starts_run(NodeId, usize);
  starts_run(n, i) <-- digit_group(n, i, _), if *i == 0;
  starts_run(n, i) <-- digit_group(n, i, _), if *i > 0, !grouped(n, *i - 1);
  // `(node, first segment, place in the run, digits)`.
  relation run_member(NodeId, usize, usize, usize);
  run_member(n, s, 0, *digits) <-- starts_run(n, s), digit_group(n, s, digits);
  run_member(n, s, k + 1, *digits) <--
    run_member(n, s, k, _), digit_group(n, i, digits), if *i == *s + *k + 1;
  relation run_size(NodeId, usize, usize);
  run_size(n, s, c) <-- starts_run(n, s), agg c = count() in run_member(n, s, _, _);
  relation misfit(NodeId, usize, usize);
  misfit(n, s, *w) <--
    run_size(n, s, c), grouping_window(c, w), run_member(n, s, k, digits),
    window_group(w, k, fewest, most), if digits < fewest || digits > most;
  relation fits(NodeId, usize);
  fits(n, s) <-- run_size(n, s, c), grouping_window(c, w), !misfit(n, s, w);
  violation(n, Rule::I2, "a telephone number's digit groups fill consecutive groups of a grouping the locale licenses") <--
    run_size(n, s, _), !fits(n, s);

  // I3: an electronic scheme names its electronic_kind, and an
  // electronic_kind is present only under the electronic scheme; an email,
  // url or domain needs a host, an email a username; the top-level domain
  // starts with a letter, except after a protocol, whose host may be an
  // IPv4 address or one label (RFC 3986 section 3.2.2: `http://192.168.1.1`,
  // `http://localhost`), and a file's last label, its extension, which may
  // start with a digit (`data.7z`, `clip.3gp`).
  violation(n, Rule::I3, "an electronic scheme names its electronic_kind") <--
    identifier(n), text(n, "scheme", _, scheme), if &**scheme == "electronic",
    !has(n, "electronic_kind");
  violation(n, Rule::I3, "electronic_kind is present only when the scheme is electronic") <--
    identifier(n), has(n, "electronic_kind"), text(n, "scheme", _, scheme),
    if &**scheme != "electronic";
  relation electronic_kind(NodeId, Value);
  electronic_kind(n, kind.clone()) <-- identifier(n), text(n, "electronic_kind", _, kind);
  violation(n, Rule::I3, "an email, url or domain needs a host") <--
    electronic_kind(n, kind), if matches!(&**kind, "email" | "url" | "domain"),
    !has(n, "host");
  violation(n, Rule::I3, "an email needs a username") <--
    electronic_kind(n, kind), if &**kind == "email", !has(n, "username");
  violation(n, Rule::I3, "the top-level domain starts with a letter") <--
    electronic_kind(n, kind), if &**kind != "file", !has(n, "protocol"),
    text(n, "host", i, host), last(n, "host", i),
    if !host.chars().next().is_some_and(char::is_alphabetic);

  // I4: the commas that mark where a label's words break (a field the
  // schema marks `words`: `n,y,times`) leave no piece empty, and the
  // escapes of a written comma or backslash are complete.
  violation(n, Rule::I4, "a label's word breaks leave no piece empty, and its escapes are complete") <--
    identifier(n), word_field("Identifier", field), text(n, field, _, label),
    if malformed_label(label);
}
