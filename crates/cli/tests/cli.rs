//! CLI integration contract against the synthetic toy grammar fixtures:
//! plain-text and `--json` output, `-g/--grammar`, positional text, `--fold`,
//! `--paths`, `--candidate-spoken`, `--time`, bad-line resilience, `check`,
//! `speak`, `fold`, and (under the `scorer` feature) `--model`/`--tau` pairing.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_night-heron")
}

fn toy_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/toy")
}

fn toy_fars() -> (PathBuf, PathBuf, PathBuf) {
    let dir = toy_dir();
    (
        dir.join("classify.far"),
        dir.join("verbalize.far"),
        dir.join("tables.tsv"),
    )
}

/// Explicit arguments opening the toy FARs as English in JSONL mode.
fn toy_json() -> Vec<String> {
    let (classify, verbalize, tables) = toy_fars();
    [
        ("--classify", classify),
        ("--verbalize", verbalize),
        ("--tables", tables),
    ]
    .into_iter()
    .flat_map(|(flag, path)| [flag.to_string(), path.display().to_string()])
    .chain([
        "--language".to_string(),
        "en".to_string(),
        "--json".to_string(),
    ])
    .collect()
}

/// `arguments` as string slices.
fn as_str(arguments: &[String]) -> Vec<&str> {
    arguments.iter().map(String::as_str).collect()
}

/// `toy_json()` followed by `more`.
fn toy_json_with(more: &[&str]) -> Vec<String> {
    let mut arguments = toy_json();
    arguments.extend(more.iter().map(|argument| (*argument).to_string()));
    arguments
}

fn scratch(name: &str) -> PathBuf {
    let directory = std::env::temp_dir();
    directory.join(format!("night-heron-cli-{}-{name}", std::process::id()))
}

/// [`run_jsonl`] of `check` with the toy grammar's tables and `arguments`.
fn check(test: &str, arguments: &[&str], input: &[u8]) -> Vec<serde_json::Value> {
    let (_, _, tables) = toy_fars();
    let tables = tables.to_str().unwrap();
    run_jsonl(
        test,
        &[&["check", "--tables", tables], arguments].concat(),
        input,
    )
}

fn run_raw(test: &str, arguments: &[&str], input: &[u8]) -> String {
    // Tests run in parallel in one process: scratch names carry the test name.
    let input_path = scratch(&format!("{test}-input.txt"));
    let output_path = scratch(&format!("{test}-output.txt"));
    std::fs::write(&input_path, input).unwrap();
    let output = Command::new(binary())
        .args(arguments)
        .arg("--input")
        .arg(&input_path)
        .arg("--output")
        .arg(&output_path)
        .output()
        .expect("run night-heron");
    assert!(
        output.status.success(),
        "night-heron exited with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read_to_string(&output_path).unwrap()
}

fn run_jsonl(test: &str, arguments: &[&str], input: &[u8]) -> Vec<serde_json::Value> {
    let output = run_raw(test, arguments, input);
    output
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON object per line"))
        .collect()
}

#[test]
fn grammar_dir_shorthand_and_positional_text_emit_plain_spoken_text() {
    let dir = toy_dir();
    let output = Command::new(binary())
        .args(["-g", dir.to_str().unwrap(), "Café seats 48."])
        .output()
        .expect("run night-heron");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Café seats forty-eight.\n"
    );

    // Multiple positional arguments produce one spoken line per argument.
    let multi = Command::new(binary())
        .args([
            "--grammar",
            dir.to_str().unwrap(),
            "Café seats 48.",
            "Flight 482 is delayed.",
        ])
        .output()
        .expect("run night-heron");
    assert!(multi.status.success());
    assert_eq!(
        String::from_utf8(multi.stdout).unwrap(),
        "Café seats forty-eight.\nFlight four eighty-two is delayed.\n"
    );
}

#[test]
fn stdin_defaults_to_plain_spoken_text_and_json_emits_records() {
    let dir = toy_dir();
    let mut child = Command::new(binary())
        .args(["--grammar", dir.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn night-heron");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"Caf\xc3\xa9 seats 48.\nHello world.\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Café seats forty-eight.\nHello world.\n"
    );

    // `--json` with positional text emits a structured JSON record.
    let json_output = Command::new(binary())
        .args(["-g", dir.to_str().unwrap(), "--json", "Café seats 48."])
        .output()
        .expect("run night-heron");
    assert!(json_output.status.success());
    let record: serde_json::Value =
        serde_json::from_str(std::str::from_utf8(&json_output.stdout).unwrap())
            .expect("valid JSON record");
    assert_eq!(record["input"], "Café seats 48.");
    assert_eq!(record["status"], "Ok");
    assert_eq!(record["spoken"], "Café seats forty-eight.");
}

#[test]
fn positional_text_conflicts_with_input_flag() {
    let dir = toy_dir();
    let output = Command::new(binary())
        .args([
            "--grammar",
            dir.to_str().unwrap(),
            "--input",
            "-",
            "Café seats 48.",
        ])
        .output()
        .expect("run night-heron");
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn fold_and_no_fold_control_unicode_folding_before_normalization() {
    let dir = toy_dir();
    // Decomposed `e` + acute + full-width digits `４８`.
    let raw = "Cafe\u{0301} seats \u{ff14}\u{ff18}.";

    let folded = Command::new(binary())
        .args(["-g", dir.to_str().unwrap(), "--fold", raw])
        .output()
        .expect("run night-heron --fold");
    assert!(folded.status.success());
    assert_eq!(
        String::from_utf8(folded.stdout).unwrap(),
        "Café seats forty-eight.\n"
    );

    // `--no-fold` after `--fold` disables folding again.
    let unfolded = Command::new(binary())
        .args(["-g", dir.to_str().unwrap(), "--fold", "--no-fold", raw])
        .output()
        .expect("run night-heron --fold --no-fold");
    assert!(unfolded.status.success());
    assert_ne!(
        String::from_utf8(unfolded.stdout).unwrap(),
        "Café seats forty-eight.\n"
    );
}

#[test]
fn language_is_inferred_from_tables_and_invalid_language_is_refused() {
    let (classify, verbalize, tables) = toy_fars();
    // Omitting `--language` infers `en` from `tables.tsv`.
    let output = Command::new(binary())
        .args([
            "--classify",
            classify.to_str().unwrap(),
            "--verbalize",
            verbalize.to_str().unwrap(),
            "--tables",
            tables.to_str().unwrap(),
            "Café seats 48.",
        ])
        .output()
        .expect("run night-heron");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Café seats forty-eight.\n"
    );

    // An empty or unknown `--language` is still refused with exit status 2.
    for bad in ["", "not_a_language"] {
        let status = Command::new(binary())
            .args([
                "-g",
                toy_dir().to_str().unwrap(),
                "--language",
                bad,
                "Hello world.",
            ])
            .output()
            .expect("run night-heron");
        assert_eq!(status.status.code(), Some(2), "language={bad:?}");
    }
}

#[test]
fn toy_fars_read_the_toy_rows() {
    let (classify, verbalize, tables) = toy_fars();
    // `--time` implies JSONL output.
    let records = run_jsonl(
        "toy",
        &[
            "--classify",
            classify.to_str().unwrap(),
            "--verbalize",
            verbalize.to_str().unwrap(),
            "--tables",
            tables.to_str().unwrap(),
            "--language",
            "en",
            "--n-best",
            "12",
            "--prune-threshold",
            "8",
            "--time",
        ],
        b"Caf\xc3\xa9 seats 48.\nThe total is 12345.\nFlight 482 is delayed.\nHello world.\n",
    );
    assert_eq!(records.len(), 4);

    // T04: one region over `48` (code points 11..13), the Quantity chosen, the
    // Identifier alternative present, and the spoken form.
    let t04 = &records[0];
    assert_eq!(t04["input"], "Café seats 48.");
    assert_eq!(t04["status"], "Ok");
    assert_eq!(t04["spoken"], "Café seats forty-eight.");
    let regions = t04["regions"].as_array().unwrap();
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0]["span"], serde_json::json!([11, 13]));
    assert_eq!(regions[0]["outcome"], "ok");
    assert_eq!(regions[0]["chosen_structure"], "<Quantity> @integer 48 </>");
    let candidates = regions[0]["candidates"].as_array().unwrap();
    assert_eq!(candidates[0]["rank"], 0);
    assert_eq!(candidates[0]["rendering"], "<Quantity> @integer 48 </>");
    assert!(candidates.iter().any(|candidate| {
        candidate["rendering"] == "<Identifier> @scheme unknown @separator none @segment 48 </>"
    }));
    for field in [
        "load_us",
        "compose_us",
        "n_best_us",
        "verbalize_us",
        "total_us",
    ] {
        assert!(t04[field].is_u64(), "{field} missing under --time");
    }

    // F01: the chosen Quantity has no reader path; the region says so and
    // the written form is shipped.
    let f01 = &records[1];
    let region = &f01["regions"][0];
    assert_eq!(region["outcome"], "unverbalizable");
    assert!(region["reason"].as_str().unwrap().contains("NoPath"));
    assert_eq!(f01["spoken"], "The total is 12345.");

    // H01: the construction is chosen over the whole head + number span.
    let h01 = &records[2];
    assert_eq!(h01["regions"][0]["span"], serde_json::json!([0, 10]));
    assert!(
        h01["regions"][0]["chosen_structure"]
            .as_str()
            .unwrap()
            .starts_with("<HeadedNumber>")
    );
    assert_eq!(h01["spoken"], "Flight four eighty-two is delayed.");

    // T01: no regions, the line copied.
    assert_eq!(records[3]["regions"].as_array().unwrap().len(), 0);
    assert_eq!(records[3]["spoken"], "Hello world.");
    assert_eq!(records[3]["diagnostics"].as_array().unwrap().len(), 0);
}

/// A record with the `--candidate-spoken` fields stripped from every
/// candidate, for byte-stability comparison against a flagless run.
fn strip_candidate_spoken(record: &serde_json::Value) -> serde_json::Value {
    let mut stripped = record.clone();
    if let Some(regions) = stripped["regions"].as_array_mut() {
        for region in regions {
            if let Some(candidates) = region["candidates"].as_array_mut() {
                for candidate in candidates {
                    let object = candidate.as_object_mut().unwrap();
                    object.remove("spoken");
                    object.remove("spoken_reason");
                }
            }
        }
    }
    stripped
}

#[test]
fn candidate_spoken_is_byte_stable_and_matches_the_chosen_region() {
    let input: &[u8] = b"Caf\xc3\xa9 seats 48.\nFlight 482 is delayed.\n";
    let without = run_jsonl("candidate-spoken-off", &as_str(&toy_json()), input);
    let with = run_jsonl(
        "candidate-spoken-on",
        &as_str(&toy_json_with(&["--candidate-spoken"])),
        input,
    );
    assert_eq!(without.len(), with.len());
    for (bare, flagged) in without.iter().zip(&with) {
        assert_eq!(*bare, strip_candidate_spoken(flagged));
        for region in bare["regions"].as_array().unwrap() {
            for candidate in region["candidates"].as_array().unwrap() {
                assert!(candidate.get("spoken").is_none());
                assert!(candidate.get("spoken_reason").is_none());
            }
        }
    }
    let expected = [["forty-eight"], ["Flight four eighty-two"]];
    assert_eq!(with.len(), expected.len());
    for (record, expected) in with.iter().zip(expected) {
        let sentence = record["spoken"].as_str().unwrap();
        let regions = record["regions"].as_array().unwrap();
        assert_eq!(regions.len(), expected.len());
        for (region, expected) in regions.iter().zip(expected) {
            let Some(chosen_structure) = region["chosen_structure"].as_str() else {
                continue;
            };
            let chosen = region["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|candidate| candidate["rendering"] == chosen_structure)
                .expect("the chosen candidate is among the candidates");
            let spoken = chosen["spoken"].as_str().expect("chosen spoken");
            assert_eq!(spoken, expected);
            assert!(
                sentence.contains(spoken),
                "{spoken:?} is not the region's contribution to {sentence:?}"
            );
            assert!(chosen.get("spoken_reason").is_none());
        }
    }
    for record in &with {
        for region in record["regions"].as_array().unwrap() {
            for candidate in region["candidates"].as_array().unwrap() {
                assert!(
                    candidate["spoken"].is_string() || candidate["spoken"].is_null(),
                    "spoken present on every candidate: {candidate}"
                );
            }
        }
    }
}

#[test]
fn candidate_spoken_reports_stable_reasons() {
    let (classify, verbalize, tables) = toy_fars();
    // `--candidate-spoken` implies JSONL output.
    let records = run_jsonl(
        "candidate-spoken-reasons",
        &[
            "--classify",
            classify.to_str().unwrap(),
            "--verbalize",
            verbalize.to_str().unwrap(),
            "--tables",
            tables.to_str().unwrap(),
            "--language",
            "en",
            "--n-best",
            "12",
            "--prune-threshold",
            "8",
            "--candidate-spoken",
        ],
        b"The total is 12345.\nCaf\xc3\xa9 seats 48.\n",
    );
    let f01 = &records[0]["regions"][0];
    assert_eq!(f01["outcome"], "unverbalizable");
    let chosen = f01["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["rendering"] == f01["chosen_structure"])
        .unwrap();
    assert!(chosen["spoken"].is_null());
    assert_eq!(chosen["spoken_reason"], "NoPath");
    let t04 = &records[1]["regions"][0];
    let chosen = t04["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["rendering"] == t04["chosen_structure"])
        .unwrap();
    assert_eq!(chosen["spoken"], "forty-eight");
    assert_eq!(records[1]["spoken"], "Café seats forty-eight.");
    let candidates = t04["candidates"].as_array().unwrap();
    assert!(candidates.len() > 1, "the toy 48 span has rivals");
    for candidate in candidates {
        assert!(
            candidate["spoken"].is_string() || candidate["spoken"].is_null(),
            "spoken present on every candidate: {candidate}"
        );
    }
}

#[test]
fn paths_carry_the_chosen_reading_and_the_classifiers_paths() {
    let (classify, verbalize, tables) = toy_fars();
    let grammar = [
        "--classify",
        classify.to_str().unwrap(),
        "--verbalize",
        verbalize.to_str().unwrap(),
        "--tables",
        tables.to_str().unwrap(),
        "--language",
        "en",
    ];
    let input = b"Caf\xc3\xa9 seats 48.\nThe total is 12345.\nPaid $4.20 today.\n";
    let records = run_jsonl("paths", &[&grammar[..], &["--paths"]].concat(), input);
    let t04 = &records[0];
    assert_eq!(
        t04["structure"],
        "# Café # seats <Quantity> @integer 48 </> % ."
    );
    assert_eq!(
        t04["spans"],
        serde_json::json!([[0, 4], [5, 10], [11, 13], [13, 14]])
    );
    let paths = t04["paths"].as_array().unwrap();
    assert_eq!(paths[0]["rank"], 0);
    assert_eq!(paths[0]["rendering"], t04["structure"]);
    assert_eq!(paths[0]["nodes"], serde_json::json!([[11, 13]]));
    assert!(paths.iter().any(|path| {
        path["rendering"]
            == "# Café # seats <Identifier> @scheme unknown @separator none @segment 48 </> % ."
    }));
    for (rank, path) in paths.iter().enumerate() {
        assert_eq!(path["rank"], rank, "paths by rank");
    }
    assert!(paths.iter().all(|path| path["weight"].is_f64()));
    assert_eq!(
        records[1]["regions"][0]["unverbalizable"],
        serde_json::json!({"reason": "NoPath", "type": "Quantity"})
    );
    let ranks = |field: &str| -> Vec<u64> {
        records[2][field]
            .as_array()
            .unwrap()
            .iter()
            .map(|path| path["rank"].as_u64().unwrap())
            .collect()
    };
    assert_eq!(ranks("paths"), [0, 1]);
    assert_eq!(ranks("refused_paths"), [2, 3]);
    assert!(
        records[2]["refused_paths"]
            .as_array()
            .unwrap()
            .iter()
            .all(|path| path["refused"] == "glued_mark")
    );
    let plain = run_jsonl("paths-plain", &[&grammar[..], &["--json"]].concat(), input);
    for field in PATH_FIELDS {
        assert!(plain[0].get(field).is_none(), "{field} without --paths");
    }
    assert_eq!(strip_paths(&records[0]), plain[0]);
}

/// The fields `--paths` adds to a record.
const PATH_FIELDS: [&str; 4] = ["structure", "spans", "paths", "refused_paths"];

/// A record without the `--paths` fields.
fn strip_paths(record: &serde_json::Value) -> serde_json::Value {
    let mut stripped = record.clone();
    for field in PATH_FIELDS {
        stripped.as_object_mut().unwrap().remove(field);
    }
    stripped
}

#[test]
fn speak_says_each_structure_or_why_not() {
    let dir = toy_dir();
    let records = run_jsonl(
        "speak",
        &["speak", "--grammar", dir.to_str().unwrap()],
        b"<Quantity> @integer 48 </>\n<Quantity> @integer 12345 </>\n\nnot a node\n",
    );
    assert_eq!(records.len(), 3, "a blank line is skipped: {records:#?}");
    assert_eq!(records[0]["structure"], "<Quantity> @integer 48 </>");
    assert_eq!(records[0]["spoken"], "forty-eight");
    assert_eq!(records[0]["words"], "forty-eight");
    assert_eq!(records[0]["tied_with"], serde_json::Value::Null);
    assert_eq!(records[0]["reason"], serde_json::Value::Null);
    assert_eq!(records[0]["error"], serde_json::Value::Null);
    assert_eq!(records[1]["spoken"], serde_json::Value::Null);
    assert_eq!(records[1]["reason"], "NoPath");
    assert_eq!(records[2]["spoken"], serde_json::Value::Null);
    assert!(
        records[2]["error"]
            .as_str()
            .is_some_and(|error| error.starts_with("not a node"))
    );
}

#[test]
fn bad_lines_never_abort_the_run() {
    let records = run_jsonl(
        "bad-lines",
        &as_str(&toy_json()),
        b"Caf\xc3\xa9 seats 48.\nbad \xff byte here\nnul \x00 here\n\nFlight 482 is delayed.",
    );
    assert_eq!(records.len(), 5, "one object per input line, in order");
    assert_eq!(records[0]["spoken"], "Café seats forty-eight.");
    assert_eq!(records[0]["regions"][0]["outcome"], "ok");

    let bad_utf8 = &records[1];
    assert_eq!(bad_utf8["input"], "bad \u{fffd} byte here");
    assert!(
        bad_utf8["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d.as_str().unwrap().contains("not valid UTF-8"))
    );

    // A line with no analysis ships its written form, the default fallback.
    let nul = &records[2];
    assert_eq!(nul["status"], "Unsupported");
    assert_eq!(nul["spoken"], "nul \u{0} here");
    assert!(
        nul["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d.as_str().unwrap().contains("Unsupported"))
    );

    assert_eq!(records[3]["input"], "");
    assert_eq!(records[3]["status"], "NoPath");
    assert_eq!(records[0]["status"], "Ok");
    assert_eq!(records[4]["spoken"], "Flight four eighty-two is delayed.");
    assert!(
        records[4].get("total_us").is_none(),
        "no timing fields without --time"
    );
    // No model fields without --model.
    for record in &records {
        assert!(record.get("model_spoken").is_none());
        for region in record["regions"].as_array().unwrap() {
            assert!(region.get("model").is_none());
        }
    }
}

/// Run the driver expecting it to refuse: exit status 2, nothing written.
/// Returns its standard error.
#[cfg(feature = "scorer")]
fn refused(test: &str, arguments: &[&str]) -> String {
    let input_path = scratch(&format!("{test}-input.txt"));
    let output_path = scratch(&format!("{test}-output.jsonl"));
    std::fs::write(&input_path, b"Caf\xc3\xa9 seats 48.\n").unwrap();
    let _ = std::fs::remove_file(&output_path);
    let output = Command::new(binary())
        .args(arguments)
        .arg("--input")
        .arg(&input_path)
        .arg("--output")
        .arg(&output_path)
        .output()
        .expect("run night-heron");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        !output_path.exists(),
        "a refused run wrote {}",
        output_path.display()
    );
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A model export holding only `io.json`, paired with `far_fingerprint`.
#[cfg(feature = "scorer")]
fn export_paired_with(test: &str, far_fingerprint: &str) -> PathBuf {
    let directory = scratch(&format!("{test}-export"));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("io.json"),
        format!(
            r#"{{"deference": {{"recommended_threshold": {{"tau": 0.5}},
           "component_training_counts_far": {{"far_fingerprint": "{far_fingerprint}"}},
           "component_policy": {{"version": 2}}}}}}"#
        ),
    )
    .unwrap();
    directory
}

/// The toy grammar's fingerprint with `tables` as its tables' bytes.
#[cfg(feature = "scorer")]
fn toy_fingerprint(tables: &[u8]) -> String {
    use night_heron::{ArtifactDigest, GrammarFingerprint, VerbalizerFingerprint};
    let (classify, verbalize, _) = toy_fars();
    let digest =
        |path: &PathBuf| ArtifactDigest::of_bytes(&std::fs::read(path).expect("read toy FAR"));
    GrammarFingerprint {
        classifier: digest(&classify),
        verbalizer: VerbalizerFingerprint {
            tables: ArtifactDigest::of_bytes(tables),
            verbalizer: digest(&verbalize),
        },
    }
    .to_string()
}

#[cfg(feature = "scorer")]
fn toy_model_arguments<'a>(
    fars: &'a (PathBuf, PathBuf, PathBuf),
    export: &'a Path,
) -> Vec<&'a str> {
    let (classify, verbalize, tables) = fars;
    vec![
        "--classify",
        classify.to_str().unwrap(),
        "--verbalize",
        verbalize.to_str().unwrap(),
        "--tables",
        tables.to_str().unwrap(),
        "--language",
        "en",
        "--model",
        export.to_str().unwrap(),
    ]
}

#[cfg(feature = "scorer")]
#[test]
fn a_model_paired_with_another_grammar_is_refused() {
    let fars = toy_fars();
    let toy = toy_fingerprint(&std::fs::read(&fars.2).unwrap());
    let export = export_paired_with("unpaired", "2712028f500e483dcaf4e5b0cd054bd8");
    let stderr = refused("unpaired", &toy_model_arguments(&fars, &export));
    assert!(stderr.contains("cannot pair the model"), "{stderr}");
    assert!(
        stderr.contains("2712028f500e483dcaf4e5b0cd054bd8"),
        "{stderr}"
    );
    assert!(stderr.contains(&toy), "{stderr}");
}

#[cfg(feature = "scorer")]
#[test]
fn a_model_paired_with_other_tables_is_refused() {
    // The toy archives with other locale tables are another grammar.
    let fars = toy_fars();
    let export = export_paired_with("other-tables", &toy_fingerprint(b"# quark TABLES v1\n"));
    let stderr = refused("other-tables", &toy_model_arguments(&fars, &export));
    assert!(stderr.contains("cannot pair the model"), "{stderr}");
}

#[cfg(feature = "scorer")]
#[test]
fn a_paired_model_passes_the_gate() {
    // The pairing holds and unspeakable glyphs load, so loading proceeds to
    // the sidecars this minimal export lacks.
    let fars = toy_fars();
    let export = export_paired_with("paired", &toy_fingerprint(&std::fs::read(&fars.2).unwrap()));
    let glyphs_path = scratch("paired-unspeakable-glyphs.txt");
    std::fs::write(&glyphs_path, b"#\n$\n%\n").unwrap();
    let mut arguments = toy_model_arguments(&fars, &export);
    arguments.extend(["--unspeakable-glyphs", glyphs_path.to_str().unwrap()]);
    let stderr = refused("paired", &arguments);
    assert!(!stderr.contains("cannot pair the model"), "{stderr}");
    assert!(stderr.contains("cannot load the model"), "{stderr}");
    assert!(stderr.contains("fallback_tier_masking.json"), "{stderr}");
}

#[cfg(feature = "scorer")]
#[test]
fn a_paired_model_autodiscovers_unspeakable_glyphs_in_grammar_dir() {
    let fars = toy_fars();
    let bundle_dir = scratch("paired-grammar-dir");
    std::fs::create_dir_all(&bundle_dir).unwrap();
    std::fs::copy(&fars.0, bundle_dir.join("classify.far")).unwrap();
    std::fs::copy(&fars.1, bundle_dir.join("verbalize.far")).unwrap();
    std::fs::copy(&fars.2, bundle_dir.join("tables.tsv")).unwrap();
    std::fs::write(bundle_dir.join("unspeakable_glyphs.txt"), b"#\n$\n%\n").unwrap();
    let export = export_paired_with(
        "paired-dir",
        &toy_fingerprint(&std::fs::read(&fars.2).unwrap()),
    );
    let stderr = refused(
        "paired-dir",
        &[
            "--grammar",
            bundle_dir.to_str().unwrap(),
            "--model",
            export.to_str().unwrap(),
        ],
    );
    assert!(!stderr.contains("cannot pair the model"), "{stderr}");
    assert!(stderr.contains("cannot load the model"), "{stderr}");
    assert!(stderr.contains("fallback_tier_masking.json"), "{stderr}");
}

#[cfg(feature = "scorer")]
#[test]
fn model_flags_need_a_paired_grammar() {
    // A threshold needs a model.
    let (classify, verbalize, tables) = toy_fars();
    let stderr = refused(
        "tau-alone",
        &[
            "--classify",
            classify.to_str().unwrap(),
            "--verbalize",
            verbalize.to_str().unwrap(),
            "--tables",
            tables.to_str().unwrap(),
            "--language",
            "en",
            "--tau",
            "0.5",
        ],
    );
    assert!(stderr.contains("--model"), "{stderr}");
}

#[test]
fn missing_grammar_arguments_exit_two() {
    let output = Command::new(binary())
        .arg("Hello world.")
        .output()
        .expect("run night-heron");
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--grammar"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn line_normalization_failure_processes_all_lines_and_exits_one() {
    let dir = toy_dir();
    // An invalid prune threshold (`NaN`) causes OpenFST n-best search to fail
    // per line: every line is still processed, diagnostics are reported, and
    // the process exits with status 1.
    let plain = Command::new(binary())
        .args([
            "-g",
            dir.to_str().unwrap(),
            "--prune-threshold",
            "NaN",
            "Café seats 48.",
            "Hello world.",
        ])
        .output()
        .expect("run night-heron");
    assert_eq!(plain.status.code(), Some(1), "{plain:?}");
    let stderr = String::from_utf8_lossy(&plain.stderr);
    assert!(stderr.contains("normalize failed"), "{stderr}");
    assert_eq!(
        String::from_utf8(plain.stdout).unwrap().lines().count(),
        2,
        "every line still emits an output line"
    );

    let json = Command::new(binary())
        .args([
            "-g",
            dir.to_str().unwrap(),
            "--json",
            "--prune-threshold",
            "NaN",
            "Café seats 48.",
            "Hello world.",
        ])
        .output()
        .expect("run night-heron --json");
    assert_eq!(json.status.code(), Some(1), "{json:?}");
    let records: Vec<serde_json::Value> = String::from_utf8(json.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid JSON line"))
        .collect();
    assert_eq!(records.len(), 2);
    for record in &records {
        assert_eq!(record["status"], "Error");
        assert!(
            record["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|diag| diag.as_str().unwrap().contains("normalize failed")),
            "{record}"
        );
    }
}

#[test]
fn invalid_arguments_exit_two() {
    let status = Command::new(binary())
        .arg("--no-such-flag")
        .status()
        .expect("run night-heron");
    assert_eq!(status.code(), Some(2));
}

#[test]
fn check_reports_each_structures_violations_with_their_codes() {
    let records = check(
        "check",
        &["--locale", "en"],
        b"<Quantity> @integer 4 @magnitude 6 </>\n<Quantity> @integer 48 </>\n\nnot a node\n<Quantity> @integer 4 @magnitude 13 @magnitude_written B </>\n",
    );
    assert_eq!(records.len(), 4, "a blank line is skipped: {records:#?}");
    assert_eq!(
        records[0]["violations"],
        serde_json::json!([{"code": "N5", "message": "Quantity: magnitude goes with its written form"}])
    );
    assert_eq!(records[0]["error"], serde_json::Value::Null);
    assert_eq!(records[1]["violations"], serde_json::json!([]));
    assert_eq!(records[1]["structure"], "<Quantity> @integer 48 </>");
    assert!(
        records[2]["error"]
            .as_str()
            .is_some_and(|error| error.starts_with("not a node"))
    );
    assert!(
        records[3]["error"]
            .as_str()
            .is_some_and(|error| error.contains("not in the vocabulary"))
    );
}

#[test]
fn check_refuses_a_line_that_is_not_utf8_and_skips_unicode_blank_lines() {
    // `us\xffer` would read as a valid handle if decoded lossily.
    let records = check(
        "check-bytes",
        &["--locale", "en"],
        b"<Identifier> @scheme electronic @electronic_kind handle @username us\xffer </>\n\xe3\x80\x80\n<Quantity> @integer 48 </>\n",
    );
    assert_eq!(records.len(), 2, "a U+3000 line is blank: {records:#?}");
    assert_eq!(records[0]["error"], "not valid UTF-8");
    assert_eq!(records[0]["violations"], serde_json::json!([]));
    assert_eq!(records[1]["error"], serde_json::Value::Null);
}

#[test]
fn check_keeps_a_jsonl_records_fields_and_reads_the_named_field() {
    let records = check(
        "check-jsonl",
        &["--locale", "en", "--jsonl", "--field", "rendering"],
        br#"{"id": 7, "rendering": "<Text> @written Dr. </>"}
{"id": 8}
"#,
    );
    assert_eq!(records[0]["id"], 7);
    assert_eq!(records[0]["violations"][0]["code"], "B37");
    assert_eq!(records[1]["id"], 8);
    assert_eq!(records[1]["error"], "no string field \"rendering\"");
}

#[test]
fn check_consults_the_locales_parameters() {
    // Ordinal suffix `rd` for 3 (`3rd`): licensed in English via CLDR,
    // not licensed in French.
    let ordinal = b"<SequencePosition> @value 3 @construction plain @written_form arabic_suffixed @suffix_written rd </>\n";
    let english = check("check-en", &["--locale", "en"], ordinal);
    assert_eq!(english[0]["violations"], serde_json::json!([]));
    let french = check("check-fr", &["--locale", "fr"], ordinal);
    assert_eq!(french[0]["violations"][0]["code"], "S4");

    // `--grammar` shorthand infers `--tables` and `--locale` from `tables.tsv`.
    let dir = toy_dir();
    let inferred = run_jsonl(
        "check-grammar-dir",
        &["check", "--grammar", dir.to_str().unwrap()],
        ordinal,
    );
    assert_eq!(inferred[0]["violations"], serde_json::json!([]));
}

/// `fold` over `input` with the Unicode fold's options `options`, returning
/// the output's lines.
fn fold(test: &str, options: serde_json::Value, input: &str) -> Vec<String> {
    let input_path = scratch(&format!("{test}-input.txt"));
    let output_path = scratch(&format!("{test}-output.txt"));
    std::fs::write(&input_path, input).unwrap();
    let status = Command::new(binary())
        .args(["fold", "--unicode-fold", &options.to_string(), "--input"])
        .arg(&input_path)
        .arg("--output")
        .arg(&output_path)
        .status()
        .expect("run night-heron fold");
    assert!(status.success(), "night-heron fold exited with {status}");
    let output = std::fs::read_to_string(&output_path).unwrap();
    output.lines().map(str::to_string).collect()
}

#[test]
fn fold_applies_the_unicode_fold_options() {
    let preserve = serde_json::json!({"preserve_full_width_punctuation": true});
    assert_eq!(
        fold("fold-preserve", preserve, "９：００Ｈ…\n\nplain\n"),
        ["9：00H...", "", "plain"]
    );
    assert_eq!(
        fold("fold-defaults", serde_json::json!({}), "９：００\n"),
        ["9:00"]
    );
    // Options that are not the fold's are refused.
    let status = Command::new(binary())
        .args([
            "fold",
            "--unicode-fold",
            "{\"preserve_full_width_punctuation\": 1}",
        ])
        .status()
        .expect("run night-heron fold");
    assert_eq!(status.code(), Some(2));
}

#[test]
fn fold_classifier_folds_as_the_classifier_reads() {
    let input_path = scratch("fold-classifier-input.txt");
    let output_path = scratch("fold-classifier-output.txt");
    std::fs::write(&input_path, "CX\u{2011}5\u{a0}cars\u{3000}ok\ttab\n").unwrap();
    let status = Command::new(binary())
        .args(["fold", "--classifier", "--input"])
        .arg(&input_path)
        .arg("--output")
        .arg(&output_path)
        .status()
        .expect("run night-heron fold");
    assert!(status.success(), "night-heron fold exited with {status}");
    // Non-ASCII spaces and the Unicode hyphens fold, one code point each; an
    // ASCII tab stays.
    assert_eq!(
        std::fs::read_to_string(&output_path).unwrap(),
        "CX-5 cars ok\ttab\n"
    );
    // Neither `--unicode-fold` nor `--classifier`: nothing to fold by.
    let status = Command::new(binary())
        .args(["fold", "--input"])
        .arg(&input_path)
        .status()
        .expect("run night-heron fold");
    assert_eq!(status.code(), Some(2));
}
