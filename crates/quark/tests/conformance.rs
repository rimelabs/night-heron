//! The conformance corpus (`testdata/conformance.txt`): `parse` / `parse_v`
//! rows with expected renderings or error codes, `nesting` rows with the
//! deepest stream the parser accepts, and `path` rows with
//! arc-exact alignments and code point spans, under a symbol table built
//! from the exported schema (`structures.json`), so every name the
//! schema declares is a symbol here. `verbalize` rows need a grammar and are
//! counted only.

use std::path::PathBuf;

use night_heron_quark::{
    Error, Label, PathArc, Stream, SymbolTable, parse, parse_path, parse_single,
};

fn corpus_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/conformance.txt")
}

/// The symbol table the exported schema implies, in the canonical layout:
/// every type, every emitted field name (a field declared by several types
/// is one label; a derived field has none) plus the attachments, and every
/// attribute, each set sorted.
fn symbol_table() -> SymbolTable {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../structure/data/structures.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let schema: serde_json::Value = serde_json::from_str(&text).unwrap();
    let quark = &schema["quark"];
    let major = quark["major"].as_u64().expect("major") as u32;
    let types_object = quark["types"].as_object().expect("types");
    let types: Vec<&str> = types_object.keys().map(String::as_str).collect();
    // A derived field is computed by the runtime and never emitted, so the
    // generator gives it no FIELD label.
    let mut fields: Vec<&str> = types_object
        .values()
        .flat_map(|entry| entry["fields"].as_object().expect("fields"))
        .filter(|(_, field)| field["derived"].as_bool() != Some(true))
        .map(|(name, _)| name)
        .chain(
            quark["attachments"]
                .as_object()
                .expect("attachments")
                .keys(),
        )
        .map(String::as_str)
        .collect();
    fields.sort_unstable();
    fields.dedup();
    let attributes: Vec<&str> = quark["attributes"]
        .as_object()
        .expect("attributes")
        .keys()
        .map(String::as_str)
        .collect();
    SymbolTable::canonical(major, &types, &fields, &attributes).unwrap()
}

/// A symbol name as the corpus spells it → label.
fn label_of(symbols: &SymbolTable, name: &str) -> Label {
    if name == "<epsilon>" {
        return 0;
    }
    if let Some(hex) = name
        .strip_prefix("<0x")
        .and_then(|rest| rest.strip_suffix('>'))
    {
        return u32::from_str_radix(hex, 16).expect("hex byte");
    }
    if let Some(label) = symbols.label(name) {
        return label;
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii() => c as Label,
        _ => panic!("unknown symbol {name:?}"),
    }
}

fn labels_of(symbols: &SymbolTable, text: &str) -> Vec<Label> {
    text.split(' ')
        .filter(|name| !name.is_empty())
        .map(|name| label_of(symbols, name))
        .collect()
}

fn error_code(error: &Error) -> &'static str {
    match error {
        Error::UnknownLabel { .. } => "UnknownLabel",
        Error::UnbalancedClose { .. } => "UnbalancedClose",
        Error::UnterminatedNode { .. } => "UnterminatedNode",
        Error::MemberOutsideNode { .. } => "MemberOutsideNode",
        Error::BytesOutsideValue { .. } => "BytesOutsideValue",
        Error::TokenInsideNode { .. } => "TokenInsideNode",
        Error::NodeInAttr { .. } => "NodeInAttr",
        Error::InvalidUtf8 { .. } => "InvalidUtf8",
        Error::WhitespaceInValue { .. } => "WhitespaceInValue",
        Error::VersionSymbolInStream { .. } => "VersionSymbolInStream",
        Error::EmptyStream => "EmptyStream",
        Error::MultipleRoots => "MultipleRoots",
        Error::RootNotNode => "RootNotNode",
        Error::AlignmentMismatch { .. } => "AlignmentMismatch",
        Error::InputMismatch { .. } => "InputMismatch",
        Error::ReservedName { .. } => "ReservedName",
        Error::NestingTooDeep { .. } => "NestingTooDeep",
        Error::UnknownName { .. } => "UnknownName",
        Error::DuplicateSymbol { .. } => "DuplicateSymbol",
        Error::MultipleVersionSymbols { .. } => "MultipleVersionSymbols",
        Error::InvalidContentByte { .. } => "InvalidContentByte",
        Error::Render(_) => "Render",
    }
}

/// Byte offsets → code point offsets.
fn codepoint_span(sentence: &str, start: usize, end: usize) -> String {
    let to_codepoint = |byte: usize| sentence[..byte].chars().count();
    format!("{}-{}", to_codepoint(start), to_codepoint(end))
}

#[test]
fn conformance_corpus() {
    let path = corpus_path();
    let symbols = symbol_table();
    let text = std::fs::read_to_string(&path).expect("read corpus");
    let mut failures = Vec::new();
    let mut checked = (0, 0, 0);
    for (number, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        let kind = cells[0];
        let where_ = format!("line {}", number + 1);
        match kind {
            "parse" | "parse_v" => {
                checked.0 += 1;
                let input = cells.get(1).copied().unwrap_or("");
                let expected = cells.get(2).copied().unwrap_or("");
                let labels = labels_of(&symbols, input);
                let actual = if kind == "parse" {
                    parse(labels, &symbols).map(|stream| stream.to_string())
                } else {
                    parse_single(labels, &symbols).map(|node| node.to_string())
                };
                match (expected.strip_prefix("ERROR "), actual) {
                    (Some(code), Err(error)) => {
                        if error_code(&error) != code {
                            failures
                                .push(format!("{where_}: expected ERROR {code}, got {error:?}"));
                        }
                    }
                    (Some(code), Ok(rendering)) => failures.push(format!(
                        "{where_}: expected ERROR {code}, parsed {rendering}"
                    )),
                    (None, Err(error)) => {
                        failures.push(format!("{where_}: expected {expected}, got {error:?}"))
                    }
                    (None, Ok(rendering)) => {
                        if rendering != expected {
                            failures.push(format!(
                                "{where_}: expected {expected}\n    actual   {rendering}"
                            ));
                        } else if kind == "parse" {
                            // The rendering parses back to the same stream.
                            let reparsed: Result<Stream, _> = rendering.parse();
                            let original = parse(labels_of(&symbols, input), &symbols).unwrap();
                            if reparsed.as_ref().ok() != Some(&original) {
                                failures.push(format!(
                                    "{where_}: rendering does not round-trip: {reparsed:?}"
                                ));
                            }
                        }
                    }
                }
            }
            "path" | "path_manual" => {
                checked.1 += 1;
                let ilabels = labels_of(&symbols, cells[1]);
                let olabels = labels_of(&symbols, cells[2]);
                let sentence = cells[3];
                let expected = cells[4];
                let expected_spans = cells.get(5).copied().unwrap_or("");
                assert_eq!(
                    ilabels.len(),
                    olabels.len(),
                    "{where_}: arc lists differ in length"
                );
                let arcs: Vec<PathArc> = ilabels
                    .iter()
                    .zip(&olabels)
                    .map(|(i, o)| PathArc {
                        ilabel: *i,
                        olabel: *o,
                    })
                    .collect();
                match parse_path(&arcs, &symbols, sentence.as_bytes()) {
                    Ok(stream) => {
                        let rendering = stream.to_string();
                        if rendering != expected {
                            failures.push(format!(
                                "{where_}: expected {expected}\n    actual   {rendering}"
                            ));
                        }
                        let spans: Vec<String> = stream
                            .tokens
                            .iter()
                            .map(|token| {
                                let span = token.span().expect("aligned");
                                codepoint_span(sentence, span.start, span.end)
                            })
                            .collect();
                        if spans.join(" ") != expected_spans {
                            failures.push(format!(
                                "{where_}: spans expected {expected_spans}, actual {}",
                                spans.join(" ")
                            ));
                        }
                    }
                    Err(error) => failures.push(format!("{where_}: {error:?}")),
                }
            }
            "nesting" => {
                checked.0 += 1;
                let depth: usize = cells[1].parse().expect("a depth");
                let stream = format!(
                    "{}<Sequence> {}",
                    "<Sequence> @item ".repeat(depth - 1),
                    "</> ".repeat(depth)
                );
                let actual = match parse(labels_of(&symbols, &stream), &symbols) {
                    Ok(_) => "ok".to_string(),
                    Err(error) => format!("ERROR {}", error_code(&error)),
                };
                if actual != cells[2] {
                    failures.push(format!(
                        "{where_}: depth {depth}: expected {}, got {actual}",
                        cells[2]
                    ));
                }
            }
            "verbalize" => checked.2 += 1,
            other => failures.push(format!("{where_}: unknown row kind {other:?}")),
        }
    }
    eprintln!(
        "conformance: {} parse and nesting rows, {} path rows checked; {} verbalize rows left to the grammar test",
        checked.0, checked.1, checked.2
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
