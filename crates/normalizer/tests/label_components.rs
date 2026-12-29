//! The span scorer's label encoding over a synthetic fixture of candidate
//! renderings covering core types, nested constructions, attributes, escapes,
//! and empty values. Each fixture line holds a rendering with the components
//! and canonical string produced by [`encode`].

use std::path::PathBuf;
use std::str::FromStr;

use night_heron_normalizer::quark::Node;
use night_heron_normalizer::scorer::components::encode;
use serde_json::{Value, json};

/// The fixture line of `rendering`: the rendering, its components as
/// `[position, component]` pairs and its canonical.
fn encoded(rendering: &str) -> Value {
    let node = Node::from_str(rendering).unwrap_or_else(|error| panic!("{rendering}: {error}"));
    let label = encode(&node).unwrap_or_else(|error| panic!("{rendering}: {error}"));
    json!({
      "rendering": rendering,
      "components": label.components,
      "canonical": label.canonical,
    })
}

#[test]
fn encodes_every_fixture_rendering_as_recorded() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/label_components.jsonl");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let recorded: Vec<Value> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect();
    let actual: Vec<Value> = recorded
        .iter()
        .map(|line| encoded(line["rendering"].as_str().expect("a rendering")))
        .collect();
    if let Ok(out) = std::env::var("NIGHT_HERON_LABEL_COMPONENTS_OUT") {
        let lines: Vec<String> = actual.iter().map(Value::to_string).collect();
        std::fs::write(&out, lines.join("\n") + "\n")
            .unwrap_or_else(|error| panic!("write {out}: {error}"));
        return;
    }
    let mismatches: Vec<String> = recorded
        .iter()
        .zip(&actual)
        .filter(|(recorded, actual)| recorded != actual)
        .map(|(recorded, actual)| format!("recorded {recorded}\nencoded  {actual}"))
        .collect();
    assert!(
        !recorded.is_empty() && mismatches.is_empty(),
        "{} lines, {} encoded otherwise:\n{}",
        recorded.len(),
        mismatches.len(),
        mismatches.join("\n")
    );
}
