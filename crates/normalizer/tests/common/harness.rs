//! The corpus harness: runs the toy corpus (`toy_sentences.tsv`) through a
//! grammar and checks every column structurally.

use std::path::PathBuf;
use std::sync::Arc;

use night_heron_normalizer::backend::NBestConfig;
use night_heron_normalizer::quark;
use night_heron_normalizer::structure::distance::distance_in_kind;
use night_heron_normalizer::structure::envelope::{
    AnalysisStatus, Outcome, Refusal, SentenceToken, SpanDiagnostic, UnverbalizableReason,
};
use night_heron_normalizer::structure::marshal::{Strictness, from_quark, to_quark};
use night_heron_normalizer::structure::signature::signature;
use night_heron_normalizer::testing::compare::{
    normalize_spoken, streams_structurally_equal, structurally_equal,
};
use night_heron_normalizer::{Grammar, LocaleTables, Verbalizer};

/// The workspace's synthetic toy fixtures directory.
pub fn toy_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/toy")
}

/// The quark conformance corpus in the sibling `quark` crate.
pub fn conformance_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../quark/testdata/conformance.txt")
}

/// The toy classifier and verbalizer FARs.
pub fn toy_fars() -> (PathBuf, PathBuf) {
    let dir = toy_dir();
    (dir.join("classify.far"), dir.join("verbalize.far"))
}

/// The toy grammar's tables (`tables.tsv`).
pub fn toy_tables() -> Arc<LocaleTables> {
    read_tables(&toy_dir().join("tables.tsv"))
}

/// A grammar's tables file, read.
pub fn read_tables(path: &std::path::Path) -> Arc<LocaleTables> {
    let bytes =
        std::fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    Arc::new(
        LocaleTables::from_bytes(&bytes)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display())),
    )
}

/// A verbalizer FAR opened with its grammar's tables.
pub fn open_verbalizer(verbalize: &std::path::Path, tables: Arc<LocaleTables>) -> Arc<Verbalizer> {
    Arc::new(
        Verbalizer::open(verbalize, tables)
            .unwrap_or_else(|error| panic!("open {}: {error}", verbalize.display())),
    )
}

/// The toy grammar opened from its FARs, with its tables.
pub fn toy_grammar() -> Grammar {
    Grammar::open_dir(toy_dir(), "en").expect("open toy grammar directory")
}

/// Corpus comparisons run modulo the marshal round-trip: a shared unit is
/// stored distributed into the endpoints and rendered factored, so an
/// endpoint-carried wire (`$50-$75`) and the factored form are one
/// structure; the typed layer does not remember the written placement. The
/// expected side is therefore canonicalized exactly as the actual side is
/// (`from_quark` then `to_quark`); a rendering that does not marshal is
/// compared as written.
fn canonical(node: &quark::Node) -> quark::Node {
    from_quark(node, Strictness::Strict)
        .map(|typed| to_quark(&typed))
        .unwrap_or_else(|_| node.clone())
}

fn canonical_stream(stream: &quark::Stream) -> quark::Stream {
    quark::Stream::new(
        stream
            .tokens
            .iter()
            .map(|token| match token {
                quark::Token::Node(node) => quark::Token::Node(canonical(node)),
                other => other.clone(),
            })
            .collect(),
    )
}

/// One corpus row.
#[derive(Debug, Clone)]
pub struct Row {
    pub id: String,
    pub sentence: String,
    pub expected_one_best_structure: String,
    pub expected_spoken: String,
    pub other_candidates: String,
    pub distance_of_alternatives: String,
    pub forbidden: String,
    pub expected_spans: String,
    pub notes: String,
}

/// Path of the toy corpus.
pub fn corpus_path() -> PathBuf {
    toy_dir().join("toy_sentences.tsv")
}

/// Read the corpus.
pub fn read_corpus() -> Vec<Row> {
    let path = corpus_path();
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    read_rows(&text)
}

/// Parse corpus rows from TSV text. Plain `\t` splitting, **no CSV-style
/// quoting**: `"` and `'` are ordinary bytes (unit tables carry them as
/// written forms; a quoting reader silently swallows every row from the
/// first `"` on).
pub fn read_rows(text: &str) -> Vec<Row> {
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("header").split('\t').collect();
    let column = |name: &str| {
        header
            .iter()
            .position(|h| *h == name)
            .unwrap_or_else(|| panic!("column {name}"))
    };
    let columns = [
        column("id"),
        column("sentence"),
        column("expected_one_best_structure"),
        column("expected_spoken"),
        column("other_candidates"),
        column("distance_of_alternatives"),
        column("forbidden"),
        column("expected_spans"),
        column("notes"),
    ];
    lines
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            let cell = |index: usize| cells.get(columns[index]).copied().unwrap_or("").to_string();
            Row {
                id: cell(0),
                sentence: cell(1),
                expected_one_best_structure: cell(2),
                expected_spoken: cell(3),
                other_candidates: cell(4),
                distance_of_alternatives: cell(5),
                forbidden: cell(6),
                expected_spans: cell(7),
                notes: cell(8),
            }
        })
        .collect()
}

/// `"<span text>" <node>` entries separated by `;`. Inside the quotes the
/// span text uses the quark notation's escape convention: a backslash escapes
/// the next character (`\"` a literal quote, `\\` a backslash), with
/// `\n`/`\t`/`\r`/`\xNN` as in `quark::Stream::from_str`, one rule on both
/// sides.
pub fn quoted_entries(text: &str) -> Vec<(String, String)> {
    // Sequential scan rather than a `;`-presplit: a `;` may occur inside an
    // entry's parenthesized tail, so an entry ends at the `;` whose next
    // non-space character opens the next quote.
    let mut entries = Vec::new();
    let mut rest = text.trim_start_matches([';', ' ', '\t']);
    while !rest.is_empty() {
        let after_quote = rest.strip_prefix('"').expect("quoted span text");
        let (span_text, tail) = split_quoted(after_quote).expect("closing quote on the span text");
        let mut node_end = tail.len();
        let mut search = 0;
        while let Some(position) = tail[search..].find(';') {
            let at = search + position;
            if tail[at + 1..].trim_start().starts_with('"') {
                node_end = at;
                break;
            }
            search = at + 1;
        }
        entries.push((span_text, tail[..node_end].trim().to_string()));
        rest = tail[node_end..].trim_start_matches([';', ' ', '\t']);
    }
    entries
}

/// The spans of an `expected_spans` cell (`12-16 1/31;20-23 5pm`), each
/// start, end and text. A `;` splits only before the next entry's
/// `start-end `, so a span's own text may hold one
/// (`6-25 example.com/a=b;c=d`).
pub fn expected_spans(cell: &str) -> Vec<(usize, usize, String)> {
    fn starts_an_entry(text: &str) -> bool {
        let Some((start, rest)) = text.split_once('-') else {
            return false;
        };
        let Some((end, _)) = rest.split_once(' ') else {
            return false;
        };
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        digits(start) && digits(end)
    }
    let mut entries = Vec::new();
    let mut entry_start = 0;
    for (at, _) in cell.match_indices(';') {
        if starts_an_entry(&cell[at + 1..]) {
            entries.push(&cell[entry_start..at]);
            entry_start = at + 1;
        }
    }
    entries.push(&cell[entry_start..]);
    entries
        .into_iter()
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (range, text) = entry.split_once(' ').unwrap_or((entry, ""));
            let (start, end) = range.split_once('-').expect("start-end");
            (
                start.parse().unwrap(),
                end.parse().unwrap(),
                text.to_string(),
            )
        })
        .collect()
}

/// Decode a quark-escaped quoted span text: returns (decoded text, the rest
/// after the closing quote), or `None` when the quote never closes or an
/// escape is incomplete.
fn split_quoted(rest: &str) -> Option<(String, &str)> {
    // Bytes, decoded as UTF-8 once the quote closes: `\xc2\xa0` is one
    // character, as `quark::Stream::from_str` reads it.
    let mut decoded: Vec<u8> = Vec::new();
    let mut characters = rest.char_indices();
    while let Some((offset, c)) = characters.next() {
        match c {
            '"' => {
                let decoded = String::from_utf8(decoded).ok()?;
                return Some((decoded, &rest[offset + 1..]));
            }
            '\\' => {
                let (_, escaped) = characters.next()?;
                match escaped {
                    'n' => decoded.push(b'\n'),
                    't' => decoded.push(b'\t'),
                    'r' => decoded.push(b'\r'),
                    'x' => {
                        let (_, high) = characters.next()?;
                        let (_, low) = characters.next()?;
                        decoded.push(u8::from_str_radix(&format!("{high}{low}"), 16).ok()?);
                    }
                    other => decoded.extend_from_slice(other.encode_utf8(&mut [0; 4]).as_bytes()),
                }
            }
            other => decoded.extend_from_slice(other.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    None
}

/// Rebuild the one-best stream from the envelope: the sentence layer with
/// each span's chosen candidate.
fn one_best_stream(
    analysis: &night_heron_normalizer::structure::envelope::SentenceAnalysis,
) -> quark::Stream {
    let mut tokens = Vec::new();
    for token in &analysis.tokens {
        tokens.push(match token {
            SentenceToken::Word { text, .. } => {
                quark::Token::Word(quark::Leaf::new(text.as_bytes()))
            }
            SentenceToken::Punctuation { mark, .. } => {
                quark::Token::Mark(quark::Leaf::new(mark.as_bytes()))
            }
            SentenceToken::Directive { text, .. } => {
                quark::Token::Directive(quark::Leaf::new(text.as_bytes()))
            }
            SentenceToken::Span { span_index, .. } => match analysis.spans[*span_index].chosen() {
                Some(candidate) => quark::Token::Node(to_quark(&candidate.node)),
                None => quark::Token::Word(quark::Leaf::new("<no candidate>")),
            },
        });
    }
    quark::Stream::new(tokens)
}

/// The forbidden-reading check: every `forbidden` entry is
/// absent from the candidates of its span at the configured band and again
/// at a wide band (n 50, band 20), so absence is structural.
pub fn check_forbidden(
    grammar: &Grammar,
    row: &Row,
    analysis: &night_heron_normalizer::structure::envelope::SentenceAnalysis,
) -> Vec<String> {
    let mut failures = Vec::new();
    let mut fail = |message: String| failures.push(message);
    // The wide band makes absence structural (unbuildable), not a pruning
    // artefact.
    let wide = NBestConfig {
        n: 50,
        prune_band: Some(20.0),
        state_cap: 250_000,
    };
    let wide_analysis = match grammar.classify_with(&row.sentence, &wide) {
        Ok(analysis) => Some(analysis),
        Err(error) => {
            fail(format!("wide-band classify failed: {error}"));
            None
        }
    };
    for (span_text, rendering) in quoted_entries(&row.forbidden) {
        let rendering = rendering
            .split(" (")
            .next()
            .unwrap_or(&rendering)
            .trim()
            .to_string();
        let expected_node: quark::Node = match rendering.parse() {
            Ok(node) => node,
            Err(error) => {
                fail(format!("forbidden {rendering} does not parse: {error}"));
                continue;
            }
        };
        for span in analysis
            .spans
            .iter()
            .filter(|span| span.text(&analysis.input) == span_text)
        {
            if span.candidates.iter().any(|candidate| {
                structurally_equal(&to_quark(&candidate.node), &canonical(&expected_node))
            }) {
                fail(format!(
                    "forbidden reading present on {span_text:?}: {rendering}"
                ));
            }
        }
        if let Some(wide_analysis) = &wide_analysis {
            for span in wide_analysis
                .spans
                .iter()
                .filter(|span| span.text(&wide_analysis.input) == span_text)
            {
                if span.candidates.iter().any(|candidate| {
                    structurally_equal(&to_quark(&candidate.node), &canonical(&expected_node))
                }) {
                    fail(format!(
                        "forbidden reading present on {span_text:?} at the wide band (n 50, band 20): {rendering}"
                    ));
                }
            }
        }
    }

    failures
}

/// The span the runtime read as `span_text`, by index.
fn span_reading(
    analysis: &night_heron_normalizer::structure::envelope::SentenceAnalysis,
    span_text: &str,
) -> Option<usize> {
    analysis
        .spans
        .iter()
        .position(|span| span.text(&analysis.input) == span_text)
}

/// The alternatives check, the gold contract on a span's candidates: every
/// `other_candidates` entry on a span of the analysis is a candidate of that
/// span (or was merged into the cheaper candidate that says its words), a
/// different label than the chosen candidate (another signature), at its
/// `distance_of_alternatives` from it. An entry on text no span covers is
/// offered on another segmentation, which a span's candidates do not hold.
/// The failures, empty when it passes.
pub fn check_alternatives(
    row: &Row,
    analysis: &night_heron_normalizer::structure::envelope::SentenceAnalysis,
) -> Vec<String> {
    let mut failures = Vec::new();
    let mut fail = |message: String| failures.push(message);
    let alternatives = quoted_entries(&row.other_candidates);
    let distances: Vec<&str> = row
        .distance_of_alternatives
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if alternatives.len() != distances.len() {
        fail("other_candidates and distance_of_alternatives differ in length".into());
    }
    for ((span_text, rendering), expected_distance) in alternatives.iter().zip(&distances) {
        let Some(span_index) = span_reading(analysis, span_text) else {
            continue;
        };
        let span = &analysis.spans[span_index];
        let expected_node: quark::Node = match rendering.parse() {
            Ok(node) => node,
            Err(error) => {
                fail(format!("alternative {rendering} does not parse: {error}"));
                continue;
            }
        };
        let Some(alternative) = span.candidates.iter().find(|candidate| {
            structurally_equal(&to_quark(&candidate.node), &canonical(&expected_node))
        }) else {
            // Offered, and merged into the cheaper candidate that says its words.
            if span.diagnostics.iter().any(|diagnostic| {
                matches!(diagnostic, SpanDiagnostic::Refused {
                  refusal: Refusal::SameReading, rendering, ..
                } if rendering.parse().is_ok_and(|merged: quark::Node| {
                  structurally_equal(&merged, &canonical(&expected_node))
                }))
            }) {
                continue;
            }
            let have: Vec<String> = span
                .candidates
                .iter()
                .map(|c| to_quark(&c.node).to_string())
                .collect();
            fail(format!(
                "alternative missing on {span_text:?}: {rendering}\n    candidates: {have:?}\n    diagnostics: {:?}",
                span.diagnostics
            ));
            continue;
        };
        let Some(chosen) = span.chosen() else {
            continue;
        };
        let distance = format!("{:?}", distance_in_kind(&chosen.node, &alternative.node));
        if distance != *expected_distance {
            fail(format!(
                "distance to {rendering}: expected {expected_distance}, actual {distance}"
            ));
        }
        // A listed alternative is a different label, never a wording variant
        // (wording variants merge into one candidate).
        if signature(&chosen.node) == signature(&alternative.node) {
            fail(format!(
                "alternative {rendering} shares the chosen candidate's signature {}",
                signature(&chosen.node)
            ));
        }
    }
    failures
}

/// The nearest-rival check, for a corpus whose rows list each span's every
/// rival: every `other_candidates` entry is on a span of the analysis, and a
/// span's first entry is its nearest rival. The failures, empty when it
/// passes.
pub fn check_nearest_rivals(
    row: &Row,
    analysis: &night_heron_normalizer::structure::envelope::SentenceAnalysis,
) -> Vec<String> {
    let mut failures = Vec::new();
    let mut first_seen_for_span: Vec<usize> = Vec::new();
    for (span_text, rendering) in quoted_entries(&row.other_candidates) {
        let Some(span_index) = span_reading(analysis, &span_text) else {
            failures.push(format!("alternative on {span_text:?}: no such span"));
            continue;
        };
        if first_seen_for_span.contains(&span_index) {
            continue;
        }
        first_seen_for_span.push(span_index);
        let span = &analysis.spans[span_index];
        let Ok(expected_node) = rendering.parse::<quark::Node>() else {
            continue; // `check_alternatives` reports it.
        };
        let listed = span.candidates.iter().position(|candidate| {
            structurally_equal(&to_quark(&candidate.node), &canonical(&expected_node))
        });
        let rival = span.decision.nearest_rival.map(|rival| rival.candidate);
        if listed.is_some() && rival != listed {
            let ranked: Vec<String> = span
                .candidates
                .iter()
                .map(|c| {
                    format!(
                        "rank {} weight {} {}",
                        c.source.grammar_rank,
                        c.source.grammar_weight,
                        to_quark(&c.node)
                    )
                })
                .collect();
            failures.push(format!(
        "nearest rival on {span_text:?}: expected candidate {listed:?}, actual {rival:?}\n    candidates: {ranked:#?}"
      ));
        }
    }
    failures
}

/// Check one row; the failures, empty when it passes.
pub fn check_row(grammar: &Grammar, row: &Row) -> Vec<String> {
    let mut failures = Vec::new();
    let mut fail = |message: String| failures.push(message);
    let normalized = match grammar.normalize(&row.sentence) {
        Ok(normalized) => normalized,
        Err(error) => return vec![format!("normalize failed: {error}")],
    };
    let analysis = &normalized.analysis;
    if analysis.status != AnalysisStatus::Ok {
        fail(format!(
            "status {:?}: {:?}",
            analysis.status, analysis.diagnostics
        ));
    }

    // One-best structure.
    match row.expected_one_best_structure.parse::<quark::Stream>() {
        Ok(expected) => {
            let actual = one_best_stream(analysis);
            let expected = canonical_stream(&expected);
            if !streams_structurally_equal(&expected, &actual) {
                fail(format!(
                    "one-best\n    expected {expected}\n    actual   {actual}"
                ));
            }
        }
        Err(error) => fail(format!(
            "expected_one_best_structure does not parse: {error}"
        )),
    }

    // Spans.
    let expected_spans = expected_spans(&row.expected_spans);
    let actual_spans: Vec<(usize, usize, String)> = analysis
        .spans
        .iter()
        .map(|span| {
            (
                span.range.start,
                span.range.end,
                span.text(&analysis.input).to_string(),
            )
        })
        .collect();
    if expected_spans != actual_spans {
        fail(format!(
            "spans expected {expected_spans:?}, actual {actual_spans:?}"
        ));
    }

    for failure in check_alternatives(row, analysis)
        .into_iter()
        .chain(check_nearest_rivals(row, analysis))
    {
        fail(failure);
    }

    for failure in check_forbidden(grammar, row, analysis) {
        fail(failure);
    }

    // Spoken form or the recorded outcome.
    if let Some(rest) = row.expected_spoken.strip_prefix("!unverbalizable") {
        let mut parts = rest.split_whitespace();
        let (reason, type_name) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let outcomes: Vec<&Outcome> = analysis.spans.iter().map(|span| &span.outcome).collect();
        let matched = outcomes.iter().any(|outcome| match outcome {
            Outcome::Unverbalizable {
                reason: UnverbalizableReason::NoPath { type_name: t },
                ..
            } => reason == "NoPath" && t == type_name,
            Outcome::Unverbalizable {
                reason: UnverbalizableReason::NoReader { type_name: t, .. },
                ..
            } => reason == "NoReader" && t == type_name,
            Outcome::Unverbalizable {
                reason: UnverbalizableReason::UnknownType { name },
                ..
            } => reason == "UnknownType" && name == type_name,
            _ => false,
        });
        if !matched {
            fail(format!(
                "expected an Unverbalizable {reason} {type_name} outcome, got {outcomes:?}; spoken {:?}",
                normalized.text
            ));
        }
    } else {
        let expected = normalize_spoken(&row.expected_spoken);
        let actual = normalize_spoken(&normalized.text);
        if expected != actual {
            fail(format!(
                "spoken\n    expected {expected:?}\n    actual   {actual:?}"
            ));
        }
        for span in &analysis.spans {
            if let Outcome::Unverbalizable { reason, .. } = &span.outcome {
                fail(format!(
                    "span {:?} unverbalizable: {reason:?}",
                    span.text(&analysis.input)
                ));
            }
        }
    }
    failures
}

/// Run every row; panic with a report when any fails. A row listed in
/// `expected_failures` is reported, not counted, and is an error when it
/// passes, so the list cannot rot.
pub fn run_corpus(grammar: &Grammar, expected_failures: &[&str]) {
    let rows = read_corpus();
    let mut report = String::new();
    let mut failed = 0;
    let mut unexpected_passes = Vec::new();
    for row in &rows {
        let failures = check_row(grammar, row);
        let expected_to_fail = expected_failures.contains(&row.id.as_str());
        if failures.is_empty() {
            if expected_to_fail {
                unexpected_passes.push(row.id.clone());
            }
            continue;
        }
        if expected_to_fail {
            report.push_str(&format!("[expected-fail] {}: {}\n", row.id, row.sentence));
            continue;
        }
        failed += 1;
        report.push_str(&format!("FAIL {}: {}\n", row.id, row.sentence));
        for failure in failures {
            report.push_str(&format!("  - {failure}\n"));
        }
    }
    eprintln!("corpus: {} rows, {failed} failed\n{report}", rows.len());
    assert!(failed == 0, "{failed} corpus rows failed:\n{report}");
    assert!(
        unexpected_passes.is_empty(),
        "rows marked expected-fail now pass: {unexpected_passes:?}"
    );
}
