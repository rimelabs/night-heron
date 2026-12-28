//! A fake toy grammar for the fake-backed tests: the
//! phenomena of the toy corpus
//! implemented as path generators over the in-memory backend, so the
//! pipeline (span rule, region closure, wording-variant merging, decisions,
//! ORDER serialization, verbalization outcomes) is exercised end to end
//! without FST archives. It mirrors the toy grammar's weight ladder
//! loosely: words 0, the preferred analysis 1, alternatives more.

use crate::backend::{Arc, Label, Path};
use crate::letters::{JOIN, LETTER};
use crate::tables::LocaleTables;
use crate::testing::fake_backend::FakeTransducer;
use crate::verbalizer::Verbalizer;
use crate::verbalizer::order::OrderTable;
use crate::{Grammar, GrammarConfig};
use night_heron_quark as quark;
use night_heron_quark::SymbolTable;
use night_heron_structure::catalogue::Catalogues;
use night_heron_structure::schema;

/// The ORDER table the fake verbalizer reads.
pub const ORDER: &str = "# quark ORDER v1
Quantity\tunit_class=currency\tinteger unit decimal_tail
Quantity\tunit_class=none\tsign integer numerator denominator magnitude magnitude_written decimal_tail
Identifier\tscheme=telephone\tcountry_code separator+segment
Identifier\t-\tseparator+segment
TemporalName\twritten_order=md\tmonth day
TemporalName\twritten_order=dm\tday month
TemporalName\twritten_order=mdy\tmonth day year
TemporalName\t-\tyear hour minute meridiem
DistributivePair\trole=out_of\tpart
DistributivePair\trole=dimensions\tpart unit unit_written
Interval\t-\tintro from to magnitude magnitude_written unit unit_written
HeadedNumber\thead_position=before\thead number+coordinator
Text\t-\twords
";

/// One alternative for a stretch of input: its arcs and weight.
#[derive(Clone, Debug)]
struct Alternative {
    arcs: Vec<Arc>,
    weight: f32,
}

struct Emitter<'a> {
    symbols: &'a SymbolTable,
}

impl Emitter<'_> {
    fn label(&self, name: &str) -> Label {
        self.symbols
            .label(name)
            .unwrap_or_else(|| panic!("symbol {name}")) as Label
    }

    fn copy(&self, text: &str) -> Vec<Arc> {
        text.bytes()
            .map(|b| Arc {
                ilabel: Label::from(b),
                olabel: Label::from(b),
                weight: 0.0,
            })
            .collect()
    }

    fn consume(&self, text: &str) -> Vec<Arc> {
        text.bytes()
            .map(|b| Arc {
                ilabel: Label::from(b),
                olabel: 0,
                weight: 0.0,
            })
            .collect()
    }

    fn insert(&self, name: &str) -> Arc {
        Arc {
            ilabel: 0,
            olabel: self.label(name),
            weight: 0.0,
        }
    }

    fn insert_text(&self, text: &str) -> Vec<Arc> {
        text.bytes()
            .map(|b| Arc {
                ilabel: 0,
                olabel: Label::from(b),
                weight: 0.0,
            })
            .collect()
    }

    fn field(&self, name: &str, value: &str) -> Vec<Arc> {
        let mut arcs = vec![self.insert(&format!("@{name}"))];
        arcs.extend(self.insert_text(value));
        arcs
    }

    fn field_copy(&self, name: &str, written: &str) -> Vec<Arc> {
        let mut arcs = vec![self.insert(&format!("@{name}"))];
        arcs.extend(self.copy(written));
        arcs
    }

    fn attribute(&self, name: &str, value: &str) -> Vec<Arc> {
        let mut arcs = vec![self.insert(&format!("~{name}"))];
        arcs.extend(self.insert_text(value));
        arcs
    }

    fn word(&self, text: &str) -> Alternative {
        let mut arcs = vec![self.insert("<WORD>")];
        arcs.extend(self.copy(text));
        Alternative { arcs, weight: 0.0 }
    }

    fn mark(&self, text: &str) -> Alternative {
        let mut arcs = vec![self.insert("<MARK>")];
        arcs.extend(self.copy(text));
        Alternative { arcs, weight: 0.0 }
    }

    fn directive(&self, text: &str) -> Alternative {
        let mut arcs = vec![self.insert("<DIRECTIVE>")];
        arcs.extend(self.copy(text));
        Alternative { arcs, weight: 0.0 }
    }

    fn quantity(&self, digits: &str, weight: f32) -> Alternative {
        let mut arcs = vec![self.insert("<Quantity>")];
        arcs.extend(self.field_copy("integer", digits));
        arcs.push(self.insert("</>"));
        Alternative { arcs, weight }
    }

    fn identifier_unknown(&self, digits: &str, weight: f32) -> Alternative {
        let mut arcs = vec![self.insert("<Identifier>")];
        arcs.extend(self.field("scheme", "unknown"));
        arcs.extend(self.field("separator", "none"));
        arcs.extend(self.field_copy("segment", digits));
        arcs.push(self.insert("</>"));
        Alternative { arcs, weight }
    }

    /// `$4.20`, `€5`: the currency symbol rides the OPEN arc.
    fn money(
        &self,
        symbol: &str,
        key: &str,
        integer: &str,
        tail: Option<&str>,
        hint: Option<&str>,
        weight: f32,
    ) -> Alternative {
        let mut arcs = Vec::new();
        let mut symbol_bytes = symbol.bytes();
        let first = symbol_bytes.next().unwrap();
        arcs.push(Arc {
            ilabel: Label::from(first),
            olabel: self.label("<Quantity>"),
            weight: 0.0,
        });
        for byte in symbol_bytes {
            arcs.push(Arc {
                ilabel: Label::from(byte),
                olabel: 0,
                weight: 0.0,
            });
        }
        arcs.extend(self.field("unit", key));
        arcs.extend(self.field("unit_written", symbol));
        arcs.extend(self.field_copy("integer", integer));
        if let Some(tail) = tail {
            arcs.push(Arc {
                ilabel: Label::from(b'.'),
                olabel: self.label("@decimal_tail"),
                weight: 0.0,
            });
            arcs.extend(self.copy(tail));
        }
        if let Some(hint) = hint {
            arcs.extend(self.attribute("grouping", hint));
        }
        arcs.push(self.insert("</>"));
        Alternative { arcs, weight }
    }

    fn negative(&self, digits: &str) -> Alternative {
        let mut arcs = vec![self.insert("<Quantity>")];
        arcs.push(Arc {
            ilabel: Label::from(b'-'),
            olabel: self.label("@sign"),
            weight: 0.0,
        });
        arcs.extend(self.insert_text("negative"));
        arcs.extend(self.field_copy("integer", digits));
        arcs.push(self.insert("</>"));
        Alternative { arcs, weight: 1.0 }
    }

    /// `(412) 553-7833`, `555-0147`, `1-412-553-7833`.
    fn telephone(&self, written: &str) -> Option<Alternative> {
        let mut arcs = vec![self.insert("<Identifier>")];
        arcs.extend(self.field("scheme", "telephone"));
        let groups: Vec<&str> = written.split(['-', ' ']).collect();
        let mut rest = written;
        let mut first = true;
        let mut groups = groups.into_iter().peekable();
        let country_code = if groups.peek().is_some_and(|g| g.len() == 1) {
            let code = groups.next().unwrap();
            arcs.extend(self.field_copy("country_code", code));
            rest = &rest[code.len()..];
            true
        } else {
            false
        };
        for group in groups {
            let separator = if first && !country_code {
                if let Some(stripped) = group.strip_prefix('(') {
                    arcs.extend(self.field("separator", "paren"));
                    let digits = stripped.strip_suffix(')')?;
                    arcs.push(Arc {
                        ilabel: Label::from(b'('),
                        olabel: self.label("@segment"),
                        weight: 0.0,
                    });
                    arcs.extend(self.copy(digits));
                    arcs.extend(self.consume(")"));
                    rest = &rest[group.len()..];
                    first = false;
                    continue;
                }
                "none"
            } else {
                let separator_char = rest.as_bytes()[0];
                rest = &rest[1..];
                match separator_char {
                    b'-' => "hyphen",
                    b' ' => "space",
                    _ => return None,
                }
            };
            if !group.bytes().all(|b| b.is_ascii_digit()) || group.len() > 4 {
                return None;
            }
            arcs.extend(self.field("separator", separator));
            if separator == "none" {
                arcs.extend(self.field_copy("segment", group));
            } else {
                let separator_byte = match separator {
                    "hyphen" => b'-',
                    _ => b' ',
                };
                arcs.push(Arc {
                    ilabel: Label::from(separator_byte),
                    olabel: self.label("@segment"),
                    weight: 0.0,
                });
                arcs.extend(self.copy(group));
            }
            rest = &rest[group.len()..];
            first = false;
        }
        arcs.push(self.insert("</>"));
        Some(Alternative { arcs, weight: 1.0 })
    }

    /// `4/20`: the date readings the calendar admits, the fraction, and the
    /// out_of pair when the first number is not the larger.
    fn slash_pair(&self, left: &str, right: &str) -> Vec<Alternative> {
        // Past the readers' range a slash pair is a word.
        let (Ok(a), Ok(b)) = (left.parse::<u32>(), right.parse::<u32>()) else {
            return vec![self.word(&format!("{left}/{right}"))];
        };
        let mut alternatives = Vec::new();
        let valid_date = |month: u32, day: u32| {
            (1..=12).contains(&month) && day >= 1 && day <= days_in_month(month)
        };
        let date = |order: &str, month: &str, day: &str, weight: f32| {
            let mut arcs = vec![self.insert("<TemporalName>")];
            arcs.extend(self.field("written_order", order));
            if order == "md" {
                arcs.extend(self.field_copy("month", month));
                arcs.push(Arc {
                    ilabel: Label::from(b'/'),
                    olabel: self.label("@day"),
                    weight: 0.0,
                });
                arcs.extend(self.copy(day));
            } else {
                arcs.extend(self.field_copy("day", day));
                arcs.push(Arc {
                    ilabel: Label::from(b'/'),
                    olabel: self.label("@month"),
                    weight: 0.0,
                });
                arcs.extend(self.copy(month));
            }
            arcs.push(self.insert("</>"));
            Alternative { arcs, weight }
        };
        if valid_date(a, b) {
            alternatives.push(date("md", left, right, 1.0));
        }
        if valid_date(b, a) {
            alternatives.push(date("dm", right, left, 3.0));
        }
        let mut fraction = vec![self.insert("<Quantity>")];
        fraction.extend(self.field_copy("numerator", left));
        fraction.push(Arc {
            ilabel: Label::from(b'/'),
            olabel: self.label("@denominator"),
            weight: 0.0,
        });
        fraction.extend(self.copy(right));
        fraction.push(self.insert("</>"));
        alternatives.push(Alternative {
            arcs: fraction,
            weight: 4.0,
        });
        if a <= b {
            let mut pair = vec![self.insert("<DistributivePair>")];
            pair.extend(self.field("role", "out_of"));
            pair.push(self.insert("@part"));
            pair.push(self.insert("<Quantity>"));
            pair.extend(self.field_copy("integer", left));
            pair.push(self.insert("</>"));
            pair.push(Arc {
                ilabel: Label::from(b'/'),
                olabel: self.label("@part"),
                weight: 0.0,
            });
            pair.push(self.insert("<Quantity>"));
            pair.extend(self.field_copy("integer", right));
            pair.push(self.insert("</>"));
            pair.push(self.insert("</>"));
            alternatives.push(Alternative {
                arcs: pair,
                weight: 5.0,
            });
        }
        alternatives
    }

    /// `6pm`: an hour and its meridiem.
    fn clock(&self, hour: &str, meridiem: &str) -> Alternative {
        let mut arcs = vec![self.insert("<TemporalName>")];
        arcs.extend(self.field_copy("hour", hour));
        arcs.extend(self.field_copy("meridiem", meridiem));
        arcs.push(self.insert("</>"));
        Alternative { arcs, weight: 1.0 }
    }

    fn full_date(&self, month: &str, day: &str, year: &str) -> Alternative {
        let mut arcs = vec![self.insert("<TemporalName>")];
        arcs.extend(self.field("written_order", "mdy"));
        arcs.extend(self.field_copy("month", month));
        arcs.push(Arc {
            ilabel: Label::from(b'/'),
            olabel: self.label("@day"),
            weight: 0.0,
        });
        arcs.extend(self.copy(day));
        arcs.push(Arc {
            ilabel: Label::from(b'/'),
            olabel: self.label("@year"),
            weight: 0.0,
        });
        arcs.extend(self.copy(year));
        arcs.push(self.insert("</>"));
        Alternative { arcs, weight: 1.0 }
    }

    /// `Flight 482`, `Flights 482 and 483`: head, numbers, coordinators.
    fn headed(
        &self,
        head: &str,
        scheme: &str,
        numbers: &[&str],
        coordinators: &[&str],
    ) -> Alternative {
        let mut arcs = vec![self.insert("<HeadedNumber>")];
        arcs.extend(self.field("head_position", "before"));
        arcs.push(self.insert("@head"));
        arcs.push(self.insert("<Text>"));
        arcs.extend(self.field_copy("words", head));
        arcs.push(self.insert("</>"));
        for (index, number) in numbers.iter().enumerate() {
            arcs.extend(self.consume(" "));
            if index > 0 {
                arcs.push(self.insert("@coordinator"));
                arcs.push(self.insert("<Text>"));
                arcs.extend(self.field_copy("words", coordinators[index - 1]));
                arcs.push(self.insert("</>"));
                arcs.extend(self.consume(" "));
            }
            arcs.push(self.insert("@number"));
            arcs.push(self.insert("<Identifier>"));
            arcs.extend(self.field("scheme", scheme));
            arcs.extend(self.field("separator", "none"));
            arcs.extend(self.field_copy("segment", number));
            arcs.push(self.insert("</>"));
        }
        arcs.push(self.insert("</>"));
        Alternative { arcs, weight: 0.5 }
    }
}

fn days_in_month(month: u32) -> u32 {
    match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Split a whitespace-separated token into (leading marks, body, trailing marks).
fn split_marks(token: &str) -> (Vec<&str>, &str, Vec<&str>) {
    let mut leading = Vec::new();
    let mut body = token;
    while let Some(c) = body.chars().next() {
        if "(".contains(c) && !body.starts_with("(4") {
            leading.push(&body[..c.len_utf8()]);
            body = &body[c.len_utf8()..];
        } else {
            break;
        }
    }
    let mut trailing = Vec::new();
    while let Some(c) = body.chars().last() {
        if ".,!?)".contains(c) && !(c == ')' && body.contains('(')) {
            let split = body.len() - c.len_utf8();
            trailing.insert(0, &body[split..]);
            body = &body[..split];
        } else {
            break;
        }
    }
    (leading, body, trailing)
}

/// The alternatives for one whitespace-free body.
fn body_alternatives(emitter: &Emitter<'_>, body: &str) -> Vec<Alternative> {
    if body.is_empty() {
        return Vec::new();
    }
    if body == "<500>" {
        return vec![emitter.directive(body)];
    }
    if is_digits(body) {
        return vec![
            emitter.quantity(body, 1.0),
            emitter.identifier_unknown(body, 2.0),
        ];
    }
    for meridiem in ["am", "pm"] {
        if let Some(hour) = body.strip_suffix(meridiem).filter(|h| is_digits(h)) {
            return vec![emitter.clock(hour, meridiem)];
        }
    }
    if let Some(digits) = body.strip_prefix('-').filter(|d| is_digits(d)) {
        return vec![emitter.negative(digits)];
    }
    for (symbol, key) in [("$", "curr-usd"), ("€", "curr-eur")] {
        if let Some(amount) = body.strip_prefix(symbol) {
            let (integer, tail) = match amount.split_once('.') {
                Some((integer, tail)) => (integer, Some(tail)),
                None => (amount, None),
            };
            if is_digits(integer) && tail.is_none_or(is_digits) {
                let hundreds = tail.is_none()
                    && integer.len() == 4
                    && integer.ends_with("00")
                    && !integer.starts_with('0');
                let mut alternatives = vec![emitter.money(
                    symbol,
                    key,
                    integer,
                    tail,
                    hundreds.then_some("hundreds"),
                    1.0,
                )];
                if hundreds {
                    // The same analysis without the hint: wording merging absorbs it.
                    alternatives.push(emitter.money(symbol, key, integer, tail, None, 1.5));
                }
                return alternatives;
            }
        }
    }
    if let Some((left, right)) = body.split_once('/') {
        if is_digits(left) && is_digits(right) {
            return emitter.slash_pair(left, right);
        }
        let parts: Vec<&str> = body.split('/').collect();
        if parts.len() == 3 && parts.iter().all(|p| is_digits(p)) {
            return vec![emitter.full_date(parts[0], parts[1], parts[2])];
        }
    }
    if body.contains('-')
        && body.split('-').all(is_digits)
        && let Some(telephone) = emitter.telephone(body)
    {
        return vec![telephone];
    }
    vec![emitter.word(body)]
}

/// Every path for a sentence: the cartesian product of token alternatives.
fn classify_paths(symbols: &SymbolTable, sentence: &str) -> Vec<Path> {
    let emitter = Emitter { symbols };
    // Segments of alternatives, in input order, with the whitespace between
    // them consumed silently.
    let mut segments: Vec<Vec<Alternative>> = Vec::new();
    let tokens: Vec<&str> = sentence.split(' ').collect();
    let mut index = 0;
    let push_text = |text: &str, segments: &mut Vec<Vec<Alternative>>| {
        segments.push(vec![Alternative {
            arcs: emitter.consume(text),
            weight: 0.0,
        }]);
    };
    while index < tokens.len() {
        if index > 0 {
            push_text(" ", &mut segments);
        }
        let token = tokens[index];
        // A run of spaces, or one at either end, leaves an empty token: the
        // spaces around it are consumed and it is nothing to read.
        if token.is_empty() {
            index += 1;
            continue;
        }
        // Telephone with an internal space: "(412) 553-7833".
        if token.starts_with('(') && index + 1 < tokens.len() {
            let (_, next_body, next_trailing) = split_marks(tokens[index + 1]);
            let joined = format!("{token} {next_body}");
            if let Some(telephone) = emitter.telephone(&joined) {
                segments.push(vec![telephone]);
                for mark in next_trailing {
                    segments.push(vec![emitter.mark(mark)]);
                }
                index += 2;
                continue;
            }
        }
        let (leading, body, trailing) = split_marks(token);
        for mark in &leading {
            segments.push(vec![emitter.mark(mark)]);
        }
        // Headed numbers: a head word followed by digits (and "and" digits).
        let head_scheme = match body {
            "Flight" | "Flights" | "flight" | "flights" => Some("transit"),
            "Gate" | "Room" | "gate" | "room" => Some("room"),
            _ => None,
        };
        if let Some(scheme) = head_scheme {
            let mut numbers = Vec::new();
            let mut coordinators = Vec::new();
            let mut consumed = 0;
            let mut last_trailing = Vec::new();
            let mut cursor = index + 1;
            while cursor < tokens.len() {
                let (_, next_body, next_trailing) = split_marks(tokens[cursor]);
                if is_digits(next_body) {
                    numbers.push(next_body);
                    last_trailing = next_trailing;
                    consumed = cursor - index;
                    cursor += 1;
                    if cursor + 1 < tokens.len()
                        && tokens[cursor] == "and"
                        && is_digits(split_marks(tokens[cursor + 1]).1)
                    {
                        coordinators.push("and");
                        cursor += 1;
                        continue;
                    }
                }
                break;
            }
            if !numbers.is_empty() {
                // The construction (best) against the plain word + number paths.
                let mut alternatives = vec![emitter.headed(body, scheme, &numbers, &coordinators)];
                if numbers.len() > 1 {
                    // The construction over the first number only, the rest plain:
                    // the corpus's nearest rival on H05.
                    let mut partial: Vec<Vec<Alternative>> =
                        vec![vec![emitter.headed(body, scheme, &numbers[..1], &[])]];
                    for number in &numbers[1..] {
                        partial.push(vec![Alternative {
                            arcs: emitter.consume(" "),
                            weight: 0.0,
                        }]);
                        partial.push(vec![emitter.word("and")]);
                        partial.push(vec![Alternative {
                            arcs: emitter.consume(" "),
                            weight: 0.0,
                        }]);
                        partial.push(vec![
                            emitter.quantity(number, 1.0),
                            emitter.identifier_unknown(number, 2.0),
                        ]);
                    }
                    alternatives.extend(cartesian(&partial));
                }
                let mut plain: Vec<Vec<Alternative>> = vec![vec![emitter.word(body)]];
                for (number_index, number) in numbers.iter().enumerate() {
                    plain.push(vec![Alternative {
                        arcs: emitter.consume(" "),
                        weight: 0.0,
                    }]);
                    if number_index > 0 {
                        plain.push(vec![emitter.word("and")]);
                        plain.push(vec![Alternative {
                            arcs: emitter.consume(" "),
                            weight: 0.0,
                        }]);
                    }
                    plain.push(vec![
                        emitter.quantity(number, 1.0),
                        emitter.identifier_unknown(number, 2.0),
                    ]);
                }
                for combination in cartesian(&plain) {
                    alternatives.push(combination);
                }
                segments.push(alternatives);
                for mark in last_trailing {
                    segments.push(vec![emitter.mark(mark)]);
                }
                index += consumed + 1;
                continue;
            }
        }
        segments.push(body_alternatives(&emitter, body));
        for mark in trailing {
            segments.push(vec![emitter.mark(mark)]);
        }
        index += 1;
    }
    cartesian(&segments)
        .into_iter()
        .map(|alternative| Path {
            arcs: alternative.arcs,
            weight: alternative.weight,
        })
        .collect()
}

fn cartesian(segments: &[Vec<Alternative>]) -> Vec<Alternative> {
    let mut combinations = vec![Alternative {
        arcs: Vec::new(),
        weight: 0.0,
    }];
    for segment in segments {
        let mut next = Vec::new();
        for prefix in &combinations {
            for alternative in segment {
                let mut arcs = prefix.arcs.clone();
                arcs.extend(alternative.arcs.iter().copied());
                next.push(Alternative {
                    arcs,
                    weight: prefix.weight + alternative.weight,
                });
            }
        }
        combinations = next;
    }
    combinations
}

// ----------------------------------------------------------- verbalizer

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn cardinal(value: u32) -> Option<String> {
    if value > 9999 {
        return None;
    }
    let below_hundred = |n: u32| -> String {
        if n < 20 {
            ONES[n as usize].to_string()
        } else if n.is_multiple_of(10) {
            TENS[(n / 10) as usize].to_string()
        } else {
            format!("{}-{}", TENS[(n / 10) as usize], ONES[(n % 10) as usize])
        }
    };
    let below_thousand = |n: u32| -> String {
        if n < 100 {
            below_hundred(n)
        } else if n.is_multiple_of(100) {
            format!("{} hundred", ONES[(n / 100) as usize])
        } else {
            format!(
                "{} hundred {}",
                ONES[(n / 100) as usize],
                below_hundred(n % 100)
            )
        }
    };
    Some(if value < 1000 {
        below_thousand(value)
    } else if value.is_multiple_of(1000) {
        format!("{} thousand", ONES[(value / 1000) as usize])
    } else {
        format!(
            "{} thousand {}",
            ONES[(value / 1000) as usize],
            below_thousand(value % 1000)
        )
    })
}

fn ordinal(value: u32) -> Option<String> {
    let word = cardinal(value)?;
    let irregular = [
        ("one", "first"),
        ("two", "second"),
        ("three", "third"),
        ("five", "fifth"),
        ("eight", "eighth"),
        ("nine", "ninth"),
        ("twelve", "twelfth"),
    ];
    let (stem, last) = match word.rfind([' ', '-']) {
        Some(split) => (&word[..=split], &word[split + 1..]),
        None => ("", word.as_str()),
    };
    let last = irregular
        .iter()
        .find(|(c, _)| *c == last)
        .map(|(_, o)| (*o).to_string())
        .unwrap_or_else(|| {
            if let Some(y) = last.strip_suffix('y') {
                format!("{y}ieth")
            } else {
                format!("{last}th")
            }
        });
    Some(format!("{stem}{last}"))
}

/// Pairs reading: "four eighty-two", "four oh five", "sixteen twelve",
/// "sixteen hundred", "twelve"; a
/// zero-led written pair keeps its "oh" ("06" → "oh six"; a bare "6" stays
/// "six").
fn pairs(digits: &str) -> Option<String> {
    let value: u32 = digits.parse().ok()?;
    match digits.len() {
        2 if digits.starts_with('0') => Some(format!("oh {}", ONES.get(value as usize)?)),
        1 | 2 => cardinal(value),
        3 | 4 => {
            let (high, low) = (value / 100, value % 100);
            let low_word = if low == 0 {
                "hundred".to_string()
            } else if low < 10 {
                format!("oh {}", ONES[low as usize])
            } else {
                cardinal(low)?
            };
            Some(format!("{} {}", cardinal(high)?, low_word))
        }
        _ => None,
    }
}

fn digit_by_digit(digits: &str) -> String {
    digits
        .chars()
        .map(|c| ONES[c.to_digit(10).unwrap_or(0) as usize])
        .collect::<Vec<_>>()
        .join(" ")
}

/// The unit word a range says once at the end, plural.
fn range_unit_words(unit: &str) -> Option<&'static str> {
    Some(match unit {
        "curr-usd" => "dollars",
        "curr-eur" => "euros",
        "kilometer" => "kilometers",
        "meter" => "meters",
        "percent" => "percent",
        "foot" => "feet",
        _ => return None,
    })
}

/// A denominator's word after "per", singular.
fn per_unit_words(unit: &str) -> Option<&'static str> {
    Some(match unit {
        "second" => "second",
        "hour" => "hour",
        _ => return None,
    })
}

/// The unit a range or pair says once at the end: the plural unit, then
/// "per" and each denominator (`m/s`: "meters per second").
fn range_unit_phrase(node: &quark::Node) -> Option<Option<String>> {
    let Some(unit) = text_of(node, "unit") else {
        // A lone denominator (`6-8/day`) has no reader here: no path rather
        // than a phrase that drops "per day".
        if node.fields("per_unit").next().is_some() {
            return None;
        }
        return Some(None);
    };
    let mut words = range_unit_words(&unit)?.to_string();
    for denominator in node.fields("per_unit").filter_map(|v| v.text()) {
        words.push_str(" per ");
        words.push_str(per_unit_words(&String::from_utf8_lossy(denominator))?);
    }
    Some(Some(words))
}

fn magnitude_words(magnitude: &str) -> Option<&'static str> {
    Some(match magnitude {
        "3" => "thousand",
        "6" => "million",
        "9" => "billion",
        _ => return None,
    })
}

fn text_of(node: &quark::Node, field: &str) -> Option<String> {
    node.fields(field)
        .next()?
        .text()
        .map(|b| String::from_utf8_lossy(b).into_owned())
}

/// Read a node in the fake verbalizer; `None` = no path.
fn read(node: &quark::Node, tables: &Catalogues) -> Option<String> {
    match node.type_name.as_str() {
        "Quantity" => {
            let sign = text_of(node, "sign")
                .map(|_| "minus ".to_string())
                .unwrap_or_default();
            if let (Some(numerator), Some(denominator)) =
                (text_of(node, "numerator"), text_of(node, "denominator"))
            {
                let n: u32 = numerator.parse().ok()?;
                let d: u32 = denominator.parse().ok()?;
                let den = if d == 2 {
                    if n == 1 {
                        "half".into()
                    } else {
                        "halves".into()
                    }
                } else {
                    ordinal(d)? + if n == 1 { "" } else { "s" }
                };
                return Some(format!("{sign}{} {den}", cardinal(n)?));
            }
            let integer: u32 = text_of(node, "integer")?.parse().ok()?;
            let mut words = format!("{sign}{}", cardinal(integer)?);
            // A count per a unit (`6/day`) or a minor amount with no unit has no
            // reader here: no path rather than a bare number.
            if text_of(node, "unit").is_none()
                && (node.fields("per_unit").next().is_some()
                    || text_of(node, "denomination").is_some())
            {
                return None;
            }
            if let Some(unit) = text_of(node, "unit") {
                // The fake reads whole major-unit amounts only: a rate or a
                // minor-unit amount has no path.
                if node.fields("per_unit").next().is_some()
                    || text_of(node, "denomination").is_some()
                {
                    return None;
                }
                let (major, minor) = match unit.as_str() {
                    "curr-usd" => ("dollar", "cent"),
                    "curr-eur" => ("euro", "cent"),
                    _ => return None,
                };
                if text_of(node, "grouping").is_some() {
                    return None;
                }
                let hundreds = node.attributes("grouping").any(|v| v == b"hundreds");
                if hundreds && integer >= 1100 && integer.is_multiple_of(100) {
                    words = format!("{} hundred", cardinal(integer / 100)?);
                }
                words.push(' ');
                words.push_str(major);
                if integer != 1 {
                    words.push('s');
                }
                if let Some(tail) = text_of(node, "decimal_tail") {
                    let cents: u32 = tail.parse().ok()?;
                    words.push_str(&format!(
                        " and {} {}{}",
                        cardinal(cents)?,
                        minor,
                        if cents == 1 { "" } else { "s" }
                    ));
                }
            }
            Some(words)
        }
        "Identifier" => {
            let scheme = text_of(node, "scheme")?;
            let segments: Vec<String> = node
                .fields("segment")
                .filter_map(|v| v.text())
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .collect();
            match scheme.as_str() {
                "telephone" => {
                    let mut groups: Vec<String> = Vec::new();
                    if let Some(code) = text_of(node, "country_code") {
                        groups.push(digit_by_digit(&code));
                    }
                    groups.extend(segments.iter().map(|s| digit_by_digit(s)));
                    Some(groups.join(", "))
                }
                "transit" | "room" => pairs(&segments.first()?.clone()),
                "unknown" => Some(
                    segments
                        .iter()
                        .map(|s| digit_by_digit(s))
                        .collect::<Vec<_>>()
                        .join(" "),
                ),
                _ => None,
            }
        }
        "TemporalName" => {
            if let Some(order) = text_of(node, "written_order") {
                let month: usize = text_of(node, "month")?.parse().ok()?;
                let day: u32 = text_of(node, "day")?.parse().ok()?;
                let month_name = MONTHS.get(month.checked_sub(1)?)?;
                return match order.as_str() {
                    "md" => Some(format!("{month_name} {}", ordinal(day)?)),
                    "dm" => Some(format!("the {} of {month_name}", ordinal(day)?)),
                    "mdy" => Some(format!(
                        "{month_name} {}, {}",
                        ordinal(day)?,
                        pairs(&text_of(node, "year")?)?
                    )),
                    _ => None,
                };
            }
            if let Some(hour) = text_of(node, "hour") {
                let mut words = cardinal(hour.parse().ok()?)?;
                if let Some(meridiem) = text_of(node, "meridiem") {
                    // Its letters spelled, one run: "P-M" hyphenated.
                    let letters: Vec<String> = meridiem
                        .chars()
                        .map(|letter| format!("{LETTER}{}", letter.to_ascii_uppercase()))
                        .collect();
                    words.push(' ');
                    words.push_str(&letters.join(&JOIN.to_string()));
                }
                return Some(words);
            }
            pairs(&text_of(node, "year")?)
        }
        "DistributivePair" => {
            let role = text_of(node, "role")?;
            let parts: Vec<String> = node
                .fields("part")
                .filter_map(|v| v.node())
                .map(|item| read(item, tables))
                .collect::<Option<_>>()?;
            match role.as_str() {
                "out_of" => Some(parts.join(" out of ")),
                "dimensions" => {
                    let mut words = parts.join(" by ");
                    if let Some(unit) = range_unit_phrase(node)? {
                        words.push(' ');
                        words.push_str(&unit);
                    }
                    Some(words)
                }
                _ => None,
            }
        }
        "Interval" => {
            let from = read(node.fields("from").next()?.node()?, tables)?;
            let to = read(node.fields("to").next()?.node()?, tables)?;
            let intro = text_of(node, "intro");
            // A written intro is consumed and selects the two-part wording:
            // "between … and", "from … to"; bare Intervals read "to".
            let connector = match intro.as_deref() {
                Some("between") => "and",
                _ => "to",
            };
            let mut words = String::new();
            if let Some(intro) = &intro {
                words.push_str(intro);
                words.push(' ');
            }
            words.push_str(&format!("{from} {connector} {to}"));
            if let Some(magnitude) = text_of(node, "magnitude") {
                words.push(' ');
                words.push_str(magnitude_words(&magnitude)?);
            }
            if let Some(unit) = range_unit_phrase(node)? {
                words.push(' ');
                words.push_str(&unit);
            }
            Some(words)
        }
        "HeadedNumber" => {
            let mut words = Vec::new();
            for member in &node.members {
                if let quark::Member::Field {
                    name,
                    value: quark::Value::Node(child),
                } = member
                    && (name == "head" || name == "number" || name == "coordinator")
                {
                    words.push(read(child, tables)?);
                }
            }
            Some(words.join(" "))
        }
        // A wrapped mark says its sound in the tables or nothing, as the
        // grammar's do: a primary mark, said as itself, says nothing wrapped.
        "Text" => text_of(node, "words").or_else(|| {
            text_of(node, "symbol").map(|mark| {
                tables
                    .class_of(crate::normalize::MARK_SOUND_TABLE, &mark)
                    .filter(|sound| *sound != mark)
                    .unwrap_or_default()
                    .to_string()
            })
        }),
        _ => None,
    }
}

fn verbalize_paths(symbols: &SymbolTable, labels: &[Label], tables: &Catalogues) -> Vec<Path> {
    let labels: Vec<u32> = labels.iter().map(|label| *label as u32).collect();
    let Ok(stream) = quark::parse(labels.iter().copied(), symbols) else {
        return Vec::new();
    };
    let Some(node) = stream.single_node() else {
        return Vec::new();
    };
    let Some(spoken) = read(node, tables) else {
        return Vec::new();
    };
    let arcs = spoken
        .bytes()
        .map(|b| Arc {
            ilabel: 0,
            olabel: Label::from(b),
            weight: 0.0,
        })
        .collect();
    vec![Path { arcs, weight: 0.0 }]
}

/// The fake toy grammar over the in-memory backend.
pub fn fake_grammar() -> Grammar {
    fake_grammar_with_tables(FAKE_TABLES)
}

/// [`MINIMAL_TABLES`]' text, which [`FAKE_TABLES`] extends.
macro_rules! minimal_tables {
  () => {
    concat!(
      "# quark TABLES v1\nspell_name_table\t-\tdash\ndigit_group_table\tspell\tpairs\n",
      "linearizer_table\tdecimal_mark\t.\nlinearizer_table\tgroup_mark\t,\n",
      "linearizer_table\tgroup_size\t3\nlinearizer_table\tsecondary_group_size\t3\n",
      "linearizer_table\tmeridiem_once\tlast\n",
      "linearizer_table\tbackward_eras\t\n",
      "mark_sound_table\t-\t,\nmark_sound_table\t--\t,\nmark_sound_table\t\u{2013}\t,\n",
      "mark_sound_table\t\u{2014}\t,\nmark_sound_table\t\u{2424}\t.\n",
      "mark_sound_table\t/\tslash\nmark_sound_table\t<\tless than\n",
      "mark_sound_table\t>\tgreater than\nmark_sound_table\t~\tapproximately\n",
      "mark_sound_table\t%\tpercent\nmark_sound_table\t\u{d7}\ttimes\n",
      "mark_sound_table\t\u{2192}\tto\n",
      "mark_sound_table\t.\t.\nmark_sound_table\t,\t,\nmark_sound_table\t?\t?\n",
      "mark_sound_table\t!\t!\nmark_sound_table\t(\t(\nmark_sound_table\t)\t)\n",
      "mark_sound_table\t;\t;\nmark_sound_table\t:\t:\nmark_sound_table\t\"\t\"\n",
      "mark_sound_table\t'\t\nmark_sound_table\t[\t\nmark_sound_table\t]\t\n",
      "mark_sound_table\t{\t\nmark_sound_table\t}\t\nmark_sound_table\t*\t\n",
      "mark_sound_table\t_\t\nmark_sound_table\t^\t\nmark_sound_table\t|\t\n",
      "mark_sound_table\t\\\t\nmark_sound_table\t#\t\nmark_sound_table\t`\t\n",
      "mark_sound_table\t\u{b6}\t\nmark_sound_table\t\u{2026}\t\nmark_sound_table\t\u{b7}\t\n",
      "mark_sound_table\t\u{2022}\t\nmark_sound_table\t\u{2018}\t\nmark_sound_table\t\u{201c}\t\n",
      "mark_sound_table\t\u{201d}\t\nmark_sound_table\t\u{ab}\t\nmark_sound_table\t\u{bb}\t\n",
      "mark_sound_table\t\u{a7}\t\nmark_sound_table\t\u{2019}\t\n",
      "mark_table\t.\tcloses\nmark_table\t,\tcloses\nmark_table\t?\tcloses\n",
      "mark_table\t!\tcloses\nmark_table\t)\tcloses\nmark_table\t;\tcloses\n",
      "mark_table\t:\tcloses\nmark_table\t(\topens\nmark_table\t\"\tquotes\n",
      "mark_table\t'\tquotes\n",
      "linearizer_table\tlanguage\ten\nlinearizer_table\tapostrophes\t' \u{2019}\n",
      "linearizer_table\tword_separator\tspace\n",
      "top_level_domain_table\tcom\tdelegated\n",
      "linearizer_table\tabbreviated_end\t2\nlinearizer_table\tletter_joiner\t-\n",
    )
  };
}

/// The smallest tables file that loads, of the language `en`: the spell
/// name and digit group tables a `spell()` directive reads, one mark named
/// (its first row) and runs in pairs (its second), the number format (en
/// `10,000.5`), a meridiem both ends of an interval share said once on its
/// end, no era counted backward, the marks' sounds (each of `. , ? ! ( ) ; : "` said as
/// written, the brackets, the curly quotes and the like silent), how the
/// punctuation attaches, the apostrophes, the domain `com` and an
/// abbreviated end said by at least two digits, and the letter joiner `-`.
pub const MINIMAL_TABLES: &[u8] = minimal_tables!().as_bytes();

/// The catalogues of [`MINIMAL_TABLES`] with `rows` after them, each row a
/// line, a row of `rows` replacing one of the same table and key.
pub fn tables(rows: &str) -> Catalogues {
    Catalogues::parse(&format!("{}{rows}", minimal_tables!()))
        .expect("the minimal tables and the rows parse")
}

/// The fake grammar's tables file: [`MINIMAL_TABLES`]' rows, two
/// currencies and the pause mark `-`.
pub const FAKE_TABLES: &[u8] = concat!(
    minimal_tables!(),
    "unit_catalogue\tcurr-eur\tcurrency\n",
    "unit_catalogue\tcurr-usd\tcurrency\n",
    "linearizer_table\tpause_mark\t-\n",
)
.as_bytes();

/// [`fake_grammar`] with another tables file.
pub fn fake_grammar_with_tables(tables: &[u8]) -> Grammar {
    fake_grammar_with(tables, crate::letters::LetterStyle::default())
}

/// [`fake_grammar`] with `tables`, its verbalizer writing spelled letters in
/// `style`.
pub fn fake_grammar_with(tables: &[u8], style: crate::letters::LetterStyle) -> Grammar {
    let symbols = schema::symbol_table();
    let pairs: Vec<(Label, String)> = symbols
        .entries()
        .into_iter()
        .map(|(label, name)| (label as Label, name.to_string()))
        .collect();
    let classifier_symbols = symbols.clone();
    let classifier = FakeTransducer::new()
        .with_symbols(pairs.clone())
        .with_function(move |labels| {
            let bytes: Vec<u8> = labels.iter().map(|label| *label as u8).collect();
            classify_paths(&classifier_symbols, &String::from_utf8_lossy(&bytes))
        });
    let verbalizer_symbols = symbols;
    let sounds = LocaleTables::from_bytes(tables).unwrap();
    let verbalizer = FakeTransducer::new()
        .with_symbols(pairs)
        .with_function(move |labels| {
            verbalize_paths(&verbalizer_symbols, labels, sounds.catalogues())
        });
    let order = OrderTable::parse(ORDER).unwrap();
    let tables = LocaleTables::from_bytes(tables).unwrap();
    let verbalizer =
        Verbalizer::from_parts(Box::new(verbalizer), order, std::sync::Arc::new(tables))
            .unwrap()
            .with_letter_style(style);
    Grammar::from_parts(
        Box::new(classifier),
        std::sync::Arc::new(verbalizer),
        GrammarConfig::new("en"),
    )
    .unwrap()
}

#[cfg(test)]
mod tests;
