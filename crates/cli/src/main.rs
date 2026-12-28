//! `night-heron`: normalize written text into spoken form with Night Heron,
//! emitting plain spoken text by default or one structured JSON object per line
//! (`--json`), never aborting on a bad line; or run `check`, `speak`, or `fold`
//! subcommands.
//!
//! ```text
//! night-heron --grammar ./en 'Dr. Smith paid $4.20 for 2/3 lb at 3:30pm.'
//! night-heron --grammar ./en --model ./en/scorer "Meet at 42 Oak St. on 4/20."
//! night-heron --grammar ./en --json [--input lines.txt] [--output out.jsonl] \
//!     [--language en] [--fold | --no-fold] \
//!     [--n-best N] [--prune-threshold W] [--state-cap S] [--time] \
//!     [--candidate-spoken] [--paths] \
//!     [--model export/ [--unspeakable-glyphs path] [--tau 0.5] \
//!      [--model-execution cpu|cuda_then_cpu|cuda]]
//! night-heron check --tables tables.tsv [--input structures.txt] \
//!     [--output out.jsonl] [--jsonl [--field structure]] [--locale en]
//! night-heron speak --verbalize verbalize.far --tables tables.tsv \
//!     [--input structures.txt] [--output out.jsonl] [--jsonl [--field structure]]
//! night-heron fold (--unicode-fold '{"preserve_full_width_punctuation": true}' \
//!     | --classifier | both) [--input lines.txt] [--output folded.txt]
//! ```
//!
//! # Plain text vs JSONL output
//!
//! By default, normalizing writes one spoken line per input sentence (using the
//! model's spoken output when `--model` is active, and the grammar's spoken
//! output otherwise). Pass `--json` (or any structured-inspection flag:
//! `--paths`, `--candidate-spoken`, or `--time`) to emit one JSON object per
//! line, in input order:
//!
//! ```json
//! {"input": "...", "status": "Ok"|"NoPath"|"Unsupported"|"Pathological"|"RefusedStateLimit"|"Error",
//!  "spoken": "...",
//!  "regions": [{"span": [start, end], "outcome": "ok"|"unverbalizable"|"invalid_candidate",
//!               "reason": "..."|null, "refused": ["..."], "chosen_structure": "..."|null,
//!               "unverbalizable": {"reason": "NoPath", "type": "Quantity"},
//!               "candidates": [{"rendering": "...", "weight": 7.0, "rank": 0}]}],
//!  "dropped": [{"at": 9, "character": "$", "token": [9, 11]}],
//!  "diagnostics": ["..."]}
//! ```
//!
//! `dropped`, present only when the spoken sentence drops a letter, number, or
//! symbol of the input, lists each such character by code point with the token
//! that held it.
//!
//! `status` is the sentence-level analysis status (`Error` when the pipeline
//! failed on the line; `diagnostics` says why). `span` is in code points, end
//! exclusive. `outcome` is `invalid_candidate` when a grammar-emitted candidate
//! of the region was dropped by the marshaller or a structural rule, else
//! `unverbalizable` when the chosen candidate could not be spoken, else `ok`.
//! `reason` carries the diagnostic or the unverbalizable reason; `refused`,
//! present only when a runtime rule removed a candidate (`same_reading`,
//! `crosses_region`, or `word_cut`), lists each with its reason;
//! `unverbalizable`, present only when the chosen candidate could not be
//! spoken, names that reason by its stable name (as `spoken_reason` below) and
//! the type of the node that could not be spoken (`null` for `Marshal`).
//! `chosen_structure` is the chosen candidate's wire rendering (schema order;
//! `null` when nothing was chosen). `candidates` are in candidate order with
//! the path's total weight and its sentence-level n-best rank (0 = the grammar
//! one-best).
//!
//! With `--time` each object also carries `load_us` (grammar load, repeated on
//! every line), `compose_us`, `n_best_us`, `verbalize_us`, and `total_us`
//! (pipeline normalization only, excluding record construction).
//!
//! With `--candidate-spoken` each candidate record also carries `spoken`: the
//! candidate's own region-level spoken form through the same verbalization path
//! as the chosen candidate. An unspeakable candidate keeps its record with
//! `"spoken": null` plus `spoken_reason`, one of the stable names
//! `"UnknownType" | "NoReader" | "NoPath" | "Marshal"`.
//!
//! With `--paths` each object also carries what the grammar read:
//!
//! ```json
//! {"structure": "# Café # seats <Quantity> @integer 48 </> % .",
//!  "spans": [[0, 4], [5, 10], [11, 13], [13, 14]],
//!  "paths": [{"rank": 0, "weight": 7.0,
//!             "rendering": "# Café # seats <Quantity> @integer 48 </> % .",
//!             "spans": [[0, 4], [5, 10], [11, 13], [13, 14]],
//!             "nodes": [[11, 13]]}]}
//! ```
//!
//! `refused_paths` lists each path removed by a sentence-level rule (such as
//! `glued_mark`) and is absent when no rule removed one.
//!
//! When built with the `scorer` feature, `--model <export directory>` runs the
//! span scorer beside the grammar from the same classification. Every field
//! above keeps the grammar's choice; the JSON object also carries
//! `model_spoken` (the sentence with the model's choices), and each region
//! carries `model`: `null` when the model did not score the region, else:
//!
//! ```json
//! {"decision": "overrode"|"agreed"|"deferred",
//!  "deferral": "below_tau"|"untrained_component"|"glyph_guard"|"no_speakable_bearer"|null,
//!  "probability": 0.93,
//!  "chosen_structure": "...",
//!  "probabilities": [0.93, 0.07, null]}
//! ```
//!
//! The export must be paired with the grammar (`io.json` names the fingerprint
//! of `classify.far`, `tables.tsv`, and `verbalize.far` it was trained
//! against): a mismatch is refused at load with exit status 2. `--tau`
//! overrides the export's deference threshold.
//!
//! # Subcommands
//!
//! - `check` validates structures in quark notation (one per line, or `--jsonl`
//!   objects carrying `--field`) against structural rules under `--locale` and
//!   `--tables` (or `--grammar`), writing one JSON object per non-blank line
//!   with `violations` and `error`.
//! - `speak` verbalizes structures in quark notation through `--verbalize` and
//!   `--tables` (or `--grammar`), writing `spoken`, `words`, `tied_with`,
//!   `reason`, and `error`.
//! - `fold` writes each input line folded by `UnicodeFold` (`--unicode-fold`),
//!   by classifier whitespace/hyphen folding (`--classifier`), or both.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use clap::{Args, Parser, Subcommand};
use night_heron::quark;
use night_heron::structure::constraints::check_all_in;
use night_heron::structure::constraints::locale::Locale;
#[cfg(feature = "scorer")]
use night_heron::structure::envelope::Decider;
use night_heron::structure::envelope::{
    AnalysisStatus, AnalyzedSpan, CodepointRange, Outcome, SentenceAnalysis, SpanDiagnostic,
    UnverbalizableReason,
};
use night_heron::structure::marshal::{Strictness, from_quark, to_quark};
use night_heron::structure::node::Node;
#[cfg(feature = "scorer")]
use night_heron::{Execution, LoadOptions, OnnxScorer, UnspeakableGlyphs, check_pairing};
use night_heron::{
    Grammar, GrammarConfig, LocaleTables, NBestConfig, Scorer, ScorerFailure, Timings, UnicodeFold,
    Verbalizer, grammar_choice_respoken,
};
use night_heron_normalizer::backend::Backend;
use night_heron_normalizer::classify::{ClassifiedPath, chosen_reading, path_reading};
use night_heron_normalizer::dropped;
use night_heron_normalizer::normalize::{LINEARIZER_TABLE, Linearization};
#[cfg(feature = "scorer")]
use night_heron_normalizer::scorer::onnx::UNSPEAKABLE_GLYPHS_NAME;
use night_heron_normalizer::tables::LANGUAGE;
use serde::Serialize;

#[derive(Parser, Debug)]
#[command(
    name = "night-heron",
    about = "Normalize written text into spoken form with Night Heron",
    version,
    subcommand_negates_reqs = true,
    args_conflicts_with_subcommands = true
)]
struct Arguments {
    #[command(subcommand)]
    command: Option<Command>,

    /// Grammar directory containing `classify.far`, `verbalize.far`, and
    /// `tables.tsv` (and `unspeakable_glyphs.txt` when using `--model`).
    #[arg(short = 'g', long = "grammar", value_name = "DIR")]
    grammar: Option<PathBuf>,

    /// The classifier FAR (`TOKENIZE_AND_CLASSIFY`); overrides
    /// `<DIR>/classify.far`.
    #[arg(long)]
    classify: Option<PathBuf>,

    /// The verbalizer FAR (`ALL`, `ORDER`); overrides `<DIR>/verbalize.far`.
    #[arg(long)]
    verbalize: Option<PathBuf>,

    /// The grammar's tables file (`tables.tsv`); overrides `<DIR>/tables.tsv`.
    #[arg(long)]
    tables: Option<PathBuf>,

    /// Input file, one sentence per line (`-` for standard input; defaults to
    /// `-` when no positional TEXT is provided).
    #[arg(short = 'i', long)]
    input: Option<PathBuf>,

    /// Output file (`-` for standard output).
    #[arg(short = 'o', long, default_value = "-")]
    output: PathBuf,

    /// Emit one structured JSON object per line instead of plain spoken text.
    /// Implied by `--paths`, `--candidate-spoken`, and `--time`.
    #[arg(long)]
    json: bool,

    /// Fold stylistic Unicode variants (full-width forms, ligatures,
    /// compatibility punctuation) with `UnicodeFold::default()` before
    /// normalization.
    #[arg(long, overrides_with = "no_fold")]
    fold: bool,

    /// Do not fold Unicode variants before normalization (default; preserves
    /// 1:1 input codepoint offsets).
    #[arg(long, overrides_with = "fold")]
    no_fold: bool,

    /// Distinct n-best label sequences to search.
    #[arg(long, default_value_t = NBestConfig::default().n)]
    n_best: usize,

    /// Prune band over the best path's weight.
    #[arg(long, default_value_t = default_prune_threshold())]
    prune_threshold: f32,

    /// Determinization state cap.
    #[arg(long, default_value_t = NBestConfig::default().state_cap)]
    state_cap: usize,

    /// Append per-line wall-clock fields (microseconds); implies `--json`.
    #[arg(long)]
    time: bool,

    /// Add each candidate's own region-level spoken form (`spoken`, with
    /// `spoken_reason` when it cannot be spoken) to every candidate record;
    /// implies `--json`.
    #[arg(long)]
    candidate_spoken: bool,

    /// Add the chosen reading of the sentence (`structure`, `spans`) and the
    /// classifier's paths (`paths`) to every line; implies `--json`.
    #[arg(long)]
    paths: bool,

    /// Classifier FAR built with row markers: with `--candidate-spoken`, each
    /// candidate record names the rows behind it (`rows`, `rows_taken_off`).
    #[arg(long, requires = "candidate_spoken", hide = true)]
    rows: Option<PathBuf>,

    /// A span scorer export directory (`span_scorer.onnx`, `io.json`, and
    /// sidecars), paired with the grammar: the model chooses beside the
    /// grammar (`model_spoken`, per-region `model`).
    #[cfg(feature = "scorer")]
    #[arg(long)]
    model: Option<PathBuf>,

    /// Unspeakable glyphs file for the span scorer's glyph guard (defaults to
    /// `unspeakable_glyphs.txt` inside `--grammar` or beside `--verbalize`).
    #[cfg(feature = "scorer")]
    #[arg(long, requires = "model")]
    unspeakable_glyphs: Option<PathBuf>,

    /// The model's deference threshold, in [0, 1]; defaults to the export's
    /// (`io.json`).
    #[cfg(feature = "scorer")]
    #[arg(long, requires = "model")]
    tau: Option<f64>,

    /// Where the model runs: `cpu`, `cuda_then_cpu`, or `cuda`.
    #[cfg(feature = "scorer")]
    #[arg(
        long,
        default_value_t = Execution::default(),
        value_parser = str::parse::<Execution>,
        requires = "model"
    )]
    model_execution: Execution,

    /// BCP 47 language tag whose locale parameters the structural rules
    /// consult (defaults to the language recorded in `tables.tsv`, or `en`).
    #[arg(
        long,
        value_parser = clap::builder::NonEmptyStringValueParser::new()
    )]
    language: Option<String>,

    /// Sentences to normalize directly (one output line per argument).
    /// Omit to read lines from `--input` (standard input by default).
    #[arg(value_name = "TEXT", conflicts_with = "input")]
    text: Vec<String>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Check structures against the structural rules and print each
    /// violation with its code.
    Check(CheckArguments),
    /// Fold each line by the Unicode fold, as the classifier reads it, or
    /// both.
    Fold(FoldArguments),
    /// Say each structure as the verbalizer does.
    Speak(SpeakArguments),
}

#[derive(Args, Debug)]
struct SpeakArguments {
    /// Grammar directory containing `verbalize.far` and `tables.tsv`.
    #[arg(short = 'g', long = "grammar", value_name = "DIR")]
    grammar: Option<PathBuf>,
    /// The verbalizer FAR (`ALL`, `ORDER`); overrides `<DIR>/verbalize.far`.
    #[arg(long)]
    verbalize: Option<PathBuf>,
    /// The grammar's tables file (`tables.tsv`); overrides `<DIR>/tables.tsv`.
    #[arg(long)]
    tables: Option<PathBuf>,
    #[command(flatten)]
    structures: StructureArguments,
}

/// Where structures are read from and their records written to.
#[derive(Args, Debug)]
struct StructureArguments {
    /// Input file, one structure per line (`-` for standard input).
    #[arg(long, default_value = "-")]
    input: PathBuf,
    /// Output file, one JSON object per line (`-` for standard output).
    #[arg(long, default_value = "-")]
    output: PathBuf,
    /// Read one JSON object per line, the structure in `--field`.
    #[arg(long)]
    jsonl: bool,
    /// The field of a `--jsonl` object that holds the structure.
    #[arg(long, default_value = "structure")]
    field: String,
}

#[derive(Args, Debug)]
struct FoldArguments {
    /// The Unicode fold's options, a JSON object
    /// (`{"preserve_full_width_punctuation": true}`; `{}` for the defaults).
    #[arg(long, required_unless_present = "classifier", value_parser = parse_unicode_fold)]
    unicode_fold: Option<UnicodeFold>,
    /// Then fold as the classifier reads the line.
    #[arg(long)]
    classifier: bool,
    /// Input file, one sentence per line (`-` for standard input).
    #[arg(long, default_value = "-")]
    input: PathBuf,
    /// Output file, one folded sentence per line (`-` for standard output).
    #[arg(long, default_value = "-")]
    output: PathBuf,
}

#[derive(Args, Debug)]
struct CheckArguments {
    #[command(flatten)]
    structures: StructureArguments,
    /// Grammar directory containing `tables.tsv`.
    #[arg(short = 'g', long = "grammar", value_name = "DIR")]
    grammar: Option<PathBuf>,
    /// The grammar's tables file (`tables.tsv`), whose eras that count
    /// backward the rules read; overrides `<DIR>/tables.tsv`.
    #[arg(long)]
    tables: Option<PathBuf>,
    /// The BCP 47 locale whose parameters the rules consult (defaults to the
    /// language recorded in `tables.tsv`, or `en`).
    #[arg(
        long,
        value_parser = clap::builder::NonEmptyStringValueParser::new()
    )]
    locale: Option<String>,
}

/// Resolved paths for the three grammar artifacts.
#[derive(Debug, PartialEq, Eq)]
struct GrammarPaths {
    classify: PathBuf,
    verbalize: PathBuf,
    tables: PathBuf,
}

/// Per-line normalization and output-shaping options.
#[derive(Clone, Copy)]
struct LineOptions {
    fold: bool,
    timed: bool,
    candidate_spoken: bool,
    paths: bool,
}

#[derive(Serialize)]
struct CandidateRecord {
    rendering: String,
    weight: f64,
    rank: u32,
    /// `--candidate-spoken` only: absent without the flag, `null` when the
    /// candidate cannot be spoken (see `spoken_reason`).
    #[serde(skip_serializing_if = "Option::is_none")]
    spoken: Option<Option<String>>,
    /// `--candidate-spoken` only, and only beside `"spoken": null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    spoken_reason: Option<&'static str>,
    /// `--rows` only: the rows of the grammar's weights that add to the
    /// candidate's weight, each once per time; `null` where the rows
    /// classifier does not derive its path.
    #[serde(skip_serializing_if = "Option::is_none")]
    rows: Option<Option<Vec<String>>>,
    /// `--rows` only: the rows that take their weight off it more times than
    /// they add it, each once per time; `null` beside `"rows": null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    rows_taken_off: Option<Option<Vec<String>>>,
}

/// Stable `spoken_reason` names: consumers key on these strings; never
/// rename one, only add.
fn reason_name(reason: &UnverbalizableReason) -> &'static str {
    match reason {
        UnverbalizableReason::UnknownType { .. } => "UnknownType",
        UnverbalizableReason::NoReader { .. } => "NoReader",
        UnverbalizableReason::NoPath { .. } => "NoPath",
        UnverbalizableReason::Marshal { .. } => "Marshal",
    }
}

/// What the span scorer did on a region.
#[cfg(feature = "scorer")]
#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ModelDecision {
    /// The model chose a candidate other than the grammar's.
    Overrode,
    /// The model chose the grammar's candidate.
    Agreed,
    /// The model left the grammar's choice in place (see `deferral`).
    Deferred,
}

#[cfg(feature = "scorer")]
#[derive(Serialize)]
struct ModelRecord {
    decision: ModelDecision,
    /// The deferral's stable name when `decision` is `deferred`.
    deferral: Option<String>,
    /// The model's argmax label probability.
    probability: Option<f64>,
    /// The model-selected candidate's rendering.
    chosen_structure: Option<String>,
    /// Per candidate, in candidate order; `null` when masked.
    probabilities: Vec<Option<f64>>,
}

/// Why a region's chosen candidate could not be spoken.
#[derive(Serialize)]
struct UnverbalizableRecord {
    /// The reason's stable name (`reason_name`).
    reason: &'static str,
    /// The type of the node that could not be spoken; `None` for `Marshal`.
    #[serde(rename = "type")]
    type_name: Option<String>,
}

impl UnverbalizableRecord {
    fn of(reason: &UnverbalizableReason) -> Self {
        let type_name = match reason {
            UnverbalizableReason::UnknownType { name } => Some(name.clone()),
            UnverbalizableReason::NoReader { type_name, .. }
            | UnverbalizableReason::NoPath { type_name } => Some(type_name.clone()),
            UnverbalizableReason::Marshal { .. } => None,
        };
        UnverbalizableRecord {
            reason: reason_name(reason),
            type_name,
        }
    }
}

/// One classifier path (`--paths`).
#[derive(Serialize)]
struct PathRecord {
    rank: u32,
    weight: f64,
    rendering: String,
    spans: Vec<[usize; 2]>,
    nodes: Vec<[usize; 2]>,
    /// The rule that removed the path from the sentence, where one did.
    #[serde(skip_serializing_if = "Option::is_none")]
    refused: Option<&'static str>,
}

#[derive(Serialize)]
struct RegionRecord {
    span: [usize; 2],
    outcome: &'static str,
    reason: Option<String>,
    /// The region's candidates a runtime rule removed, each
    /// `rendering: reason`; absent when none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    refused: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unverbalizable: Option<UnverbalizableRecord>,
    chosen_structure: Option<String>,
    candidates: Vec<CandidateRecord>,
    /// `--model` only: absent without it, `null` when the model did not
    /// score the region.
    #[cfg(feature = "scorer")]
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<Option<ModelRecord>>,
}

#[derive(Serialize)]
struct LineRecord {
    input: String,
    /// The analysis status: `Ok`, `NoPath`, `Unsupported`, `Pathological`,
    /// `RefusedStateLimit`; `Error` when the pipeline itself failed on the
    /// line (the diagnostics say why).
    status: &'static str,
    spoken: String,
    /// `--model` only: the sentence spoken with the model's choices.
    #[serde(skip_serializing_if = "Option::is_none")]
    model_spoken: Option<String>,
    /// `--paths` only: the sentence as chosen, in the notation.
    #[serde(skip_serializing_if = "Option::is_none")]
    structure: Option<String>,
    /// `--paths` only: the spans of `structure`'s tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    spans: Option<Vec<[usize; 2]>>,
    /// `--paths` only: the classifier's paths, by rank.
    #[serde(skip_serializing_if = "Option::is_none")]
    paths: Option<Vec<PathRecord>>,
    /// `--paths` only: the classifier's paths a rule removed from the
    /// sentence, by rank, each with its rule (`refused`); absent when none.
    #[serde(skip_serializing_if = "Option::is_none")]
    refused_paths: Option<Vec<PathRecord>>,
    regions: Vec<RegionRecord>,
    /// Each letter, number, or symbol of the input the spoken sentence drops:
    /// its code point, the character, and the token that held it; absent when
    /// none.
    #[serde(skip_serializing_if = "Option::is_none")]
    dropped: Option<Vec<DroppedRecord>>,
    diagnostics: Vec<String>,
    #[serde(skip)]
    scorer_diagnostics: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    load_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    compose_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    n_best_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verbalize_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_us: Option<u64>,
}

/// A dropped character (`LineRecord::dropped`).
#[derive(Serialize)]
struct DroppedRecord {
    at: usize,
    character: char,
    token: [usize; 2],
}

/// The grammar and, when built with `scorer` and `--model`, the paired span
/// scorer.
struct Loaded {
    grammar: Grammar,
    #[cfg(feature = "scorer")]
    scorer: Option<OnnxScorer>,
}

/// The prune band of the default search (`NBestConfig::default`).
fn default_prune_threshold() -> f32 {
    NBestConfig::default().prune_band.unwrap_or(f32::INFINITY)
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn resolve_grammar_paths(arguments: &Arguments) -> Result<GrammarPaths, String> {
    let classify = arguments.classify.clone().or_else(|| {
        arguments
            .grammar
            .as_ref()
            .map(|dir| dir.join("classify.far"))
    });
    let verbalize = arguments.verbalize.clone().or_else(|| {
        arguments
            .grammar
            .as_ref()
            .map(|dir| dir.join("verbalize.far"))
    });
    let tables = arguments
        .tables
        .clone()
        .or_else(|| arguments.grammar.as_ref().map(|dir| dir.join("tables.tsv")));
    match (classify, verbalize, tables) {
        (Some(classify), Some(verbalize), Some(tables)) => Ok(GrammarPaths {
            classify,
            verbalize,
            tables,
        }),
        _ => Err("specify --grammar <DIR> or all of --classify, --verbalize, and --tables".into()),
    }
}

fn language_from_tables(tables: &LocaleTables) -> String {
    tables
        .catalogues()
        .class_of(LINEARIZER_TABLE, LANGUAGE)
        .filter(|tag| !tag.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "en".to_string())
}

fn load(arguments: &Arguments) -> Result<Loaded, String> {
    let paths = resolve_grammar_paths(arguments)?;
    let grammar = load_grammar(arguments, &paths)?;
    #[cfg(not(feature = "scorer"))]
    {
        Ok(Loaded { grammar })
    }
    #[cfg(feature = "scorer")]
    {
        let Some(model) = &arguments.model else {
            return Ok(Loaded {
                grammar,
                scorer: None,
            });
        };
        // The grammar opens from the bytes that were fingerprinted, so the
        // pairing checked is the pairing executed.
        let fingerprint = grammar
            .fingerprint()
            .ok_or("--model requires fingerprinted grammar artifacts")?;
        check_pairing(model, fingerprint)
            .map_err(|error| format!("cannot pair the model: {error}"))?;
        let unspeakable_glyphs_path = arguments
            .unspeakable_glyphs
            .clone()
            .or_else(|| {
                arguments
                    .grammar
                    .as_ref()
                    .map(|dir| dir.join(UNSPEAKABLE_GLYPHS_NAME))
                    .filter(|path| path.exists())
            })
            .or_else(|| {
                paths
                    .verbalize
                    .parent()
                    .map(|parent| parent.join(UNSPEAKABLE_GLYPHS_NAME))
            })
            .ok_or("cannot locate unspeakable_glyphs.txt; pass --unspeakable-glyphs")?;
        let unspeakable_glyphs =
            UnspeakableGlyphs::from_bytes(&read_file(&unspeakable_glyphs_path)?)
                .map_err(|error| format!("cannot load the model: {error}"))?;
        let scorer = OnnxScorer::load(
            model,
            fingerprint,
            unspeakable_glyphs,
            LoadOptions {
                execution: arguments.model_execution,
                tau: arguments.tau,
                intra_op_threads: None,
                n_best: arguments.n_best,
            },
        )
        .map_err(|error| format!("cannot load the model: {error}"))?;
        eprintln!(
            "night-heron: model {} paired with the grammar {}, tau {}",
            scorer.version(),
            scorer.grammar_fingerprint(),
            scorer.tau()
        );
        Ok(Loaded {
            grammar,
            scorer: Some(scorer),
        })
    }
}

fn grammar_config(arguments: &Arguments, language: String) -> GrammarConfig {
    GrammarConfig {
        n_best: NBestConfig {
            n: arguments.n_best,
            prune_band: Some(arguments.prune_threshold),
            state_cap: arguments.state_cap,
        },
        keep_paths: arguments.paths,
        ..GrammarConfig::new(language)
    }
}

/// The grammar, opened from the bytes of its three files.
fn load_grammar(arguments: &Arguments, paths: &GrammarPaths) -> Result<Grammar, String> {
    let backend = night_heron_normalizer::openfst_backend::OpenFstBackend;
    let tables = LocaleTables::from_bytes(&read_file(&paths.tables)?)
        .map_err(|error| format!("cannot read the tables: {error}"))?;
    let language = arguments
        .language
        .clone()
        .unwrap_or_else(|| language_from_tables(&tables));
    let config = grammar_config(arguments, language);
    let verbalizer =
        Verbalizer::from_bytes_with(&backend, &read_file(&paths.verbalize)?, Arc::new(tables))
            .map_err(|error| format!("cannot open the verbalizer: {error}"))?;
    let grammar = Grammar::from_bytes_with(
        &backend,
        &read_file(&paths.classify)?,
        Arc::new(verbalizer),
        config,
    )
    .map_err(|error| format!("cannot open the grammar: {error}"))?;
    let Some(rows) = &arguments.rows else {
        return Ok(grammar);
    };
    let classifier = backend
        .open(rows)
        .and_then(|archive| archive.get(&grammar.config().classify_key))
        .map_err(|error| format!("cannot open the rows: {error}"))?;
    grammar
        .with_rows(classifier)
        .map_err(|error| format!("cannot read the rows: {error}"))
}

/// The record of one region as the grammar chose.
fn region_record(
    grammar: &Grammar,
    span: &AnalyzedSpan,
    candidate_spoken: bool,
    timings: &mut Timings,
) -> RegionRecord {
    let (mut invalid, mut refused) = (Vec::new(), Vec::new());
    for diagnostic in &span.diagnostics {
        match diagnostic {
            SpanDiagnostic::InvalidCandidate {
                rendering,
                refusal,
                reason,
            } => invalid.push(format!("{rendering}: {}: {reason}", refusal.name())),
            SpanDiagnostic::Refused {
                rendering,
                refusal,
                reason,
            } => refused.push(format!("{rendering}: {}: {reason}", refusal.name())),
        }
    }
    let (outcome, reason) = if !invalid.is_empty() {
        ("invalid_candidate", Some(invalid.join("; ")))
    } else {
        match &span.outcome {
            Outcome::Unverbalizable { reason, .. } => {
                ("unverbalizable", Some(format!("{reason:?}")))
            }
            Outcome::Spoken { .. } => ("ok", None),
            Outcome::Pending => ("unverbalizable", Some("pending".into())),
        }
    };
    let unverbalizable = match &span.outcome {
        Outcome::Unverbalizable { reason, .. } => Some(UnverbalizableRecord::of(reason)),
        _ => None,
    };
    let names_rows = grammar.names_rows();
    RegionRecord {
        span: [span.range.start, span.range.end],
        outcome,
        reason,
        refused,
        unverbalizable,
        chosen_structure: span
            .chosen()
            .map(|candidate| to_quark(&candidate.node).to_string()),
        candidates: span
            .candidates
            .iter()
            .map(|candidate| {
                let (spoken, spoken_reason) = if candidate_spoken {
                    let started = Instant::now();
                    let result = grammar.verbalize(&candidate.node);
                    timings.verbalize_us += started.elapsed().as_micros() as u64;
                    match result {
                        Ok(text) => (Some(Some(text)), None),
                        Err(reason) => (Some(None), Some(reason_name(&reason))),
                    }
                } else {
                    (None, None)
                };
                CandidateRecord {
                    rendering: to_quark(&candidate.node).to_string(),
                    weight: candidate.source.grammar_weight,
                    rank: candidate.source.grammar_rank,
                    spoken,
                    spoken_reason,
                    rows: names_rows
                        .then(|| candidate.source.rows.as_ref().map(|rows| times(rows, 1))),
                    rows_taken_off: names_rows
                        .then(|| candidate.source.rows.as_ref().map(|rows| times(rows, -1))),
                }
            })
            .collect(),
        #[cfg(feature = "scorer")]
        model: None,
    }
}

/// The rows of `rows` whose count has the sign `sign`, each once per time.
fn times(rows: &[(String, i32)], sign: i32) -> Vec<String> {
    rows.iter()
        .filter(|(_, count)| count.signum() == sign)
        .flat_map(|(row, count)| std::iter::repeat_n(row.clone(), count.unsigned_abs() as usize))
        .collect()
}

/// What the model did on one region: `model_span` is the region as the
/// model chose, `grammar_span` the same region as the grammar chose.
/// `None` when the model did not score it.
#[cfg(feature = "scorer")]
fn model_record(model_span: &AnalyzedSpan, grammar_span: &AnalyzedSpan) -> Option<ModelRecord> {
    let (decision, deferral) = match &model_span.decision.decider {
        Decider::Model { .. } => {
            if model_span.decision.chosen == grammar_span.decision.chosen {
                (ModelDecision::Agreed, None)
            } else {
                (ModelDecision::Overrode, None)
            }
        }
        Decider::DeferralPolicy { policy } => {
            (ModelDecision::Deferred, Some(policy.name().to_string()))
        }
        _ => return None,
    };
    let probabilities: Vec<Option<f64>> = model_span
        .candidates
        .iter()
        .map(|candidate| candidate.model_score)
        .collect();
    Some(ModelRecord {
        decision,
        deferral,
        probability: probabilities.iter().flatten().copied().reduce(f64::max),
        chosen_structure: model_span
            .chosen()
            .map(|candidate| to_quark(&candidate.node).to_string()),
        probabilities,
    })
}

fn status_name(status: AnalysisStatus) -> &'static str {
    match status {
        AnalysisStatus::Ok => "Ok",
        AnalysisStatus::NoPath => "NoPath",
        AnalysisStatus::Unsupported => "Unsupported",
        AnalysisStatus::Pathological => "Pathological",
        AnalysisStatus::RefusedStateLimit => "RefusedStateLimit",
    }
}

/// One line through the pipeline; every failure becomes a record with
/// diagnostics rather than an abort. With a scorer the line is classified
/// once: the model chooses, and the grammar's choices are respoken from
/// the same analysis.
fn run_line(
    grammar: &Grammar,
    scorer: Option<&dyn Scorer>,
    raw: &[u8],
    options: LineOptions,
) -> LineRecord {
    let mut diagnostics = Vec::new();
    let decoded = match std::str::from_utf8(raw) {
        Ok(text) => text.to_string(),
        Err(_) => {
            diagnostics.push("input line is not valid UTF-8; decoded lossily".into());
            String::from_utf8_lossy(raw).into_owned()
        }
    };
    let input = if options.fold {
        UnicodeFold::default().fold(&decoded)
    } else {
        decoded
    };
    let mut timings = Timings::default();
    let started = Instant::now();
    let mut record = LineRecord {
        input: input.clone(),
        status: "Error",
        spoken: String::new(),
        model_spoken: None,
        structure: None,
        spans: None,
        paths: None,
        refused_paths: None,
        regions: Vec::new(),
        dropped: None,
        diagnostics,
        scorer_diagnostics: Vec::new(),
        load_us: None,
        compose_us: None,
        n_best_us: None,
        verbalize_us: None,
        total_us: None,
    };
    let result = match scorer {
        Some(scorer) => grammar.normalize_timed_with_scorer(&input, &mut timings, Some(scorer)),
        None => grammar.normalize_timed(&input, &mut timings),
    };
    // Timings cover normalization only, not building the record.
    let (total, measured) = (started.elapsed(), timings);
    // The grammar's view, re-spoken where a model chose.
    let result = result.and_then(|normalized| {
        let respoken = scorer
            .is_some()
            .then(|| grammar_choice_respoken(grammar, &normalized.analysis, &mut timings))
            .transpose()?;
        Ok((normalized, respoken))
    });
    match result {
        Ok((normalized, respoken)) => {
            // What the record's `spoken` drops: the grammar's view's.
            let dropped = dropped::dropped(
                respoken
                    .as_ref()
                    .map_or(&normalized.analysis, |respoken| &respoken.analysis),
                &normalized.tables,
            );
            record.dropped = (!dropped.is_empty()).then(|| {
                dropped
                    .into_iter()
                    .map(|dropped| DroppedRecord {
                        at: dropped.at,
                        character: dropped.character,
                        token: range(dropped.token),
                    })
                    .collect()
            });
            let classified = normalized.paths;
            // The grammar's view, and the model's when a model chose.
            let (spoken, analysis, model): (
                String,
                SentenceAnalysis,
                Option<(String, SentenceAnalysis)>,
            ) = match respoken {
                Some(respoken) => (
                    respoken.text,
                    respoken.analysis,
                    Some((normalized.text, normalized.analysis)),
                ),
                None => (normalized.text, normalized.analysis, None),
            };
            record.status = status_name(analysis.status);
            record.spoken = spoken;
            record
                .diagnostics
                .extend(analysis.diagnostics.iter().cloned());
            if analysis.status != AnalysisStatus::Ok {
                record
                    .diagnostics
                    .push(format!("analysis status {:?}", analysis.status));
            }
            for failure in &normalized.scorer_failures {
                let message = format_scorer_failure(failure);
                record.diagnostics.push(message.clone());
                record.scorer_diagnostics.push(message);
            }
            #[cfg(feature = "scorer")]
            for (index, span) in analysis.spans.iter().enumerate() {
                let mut region =
                    region_record(grammar, span, options.candidate_spoken, &mut timings);
                if let Some((_, model_analysis)) = &model {
                    region.model = Some(
                        model_analysis
                            .spans
                            .get(index)
                            .and_then(|model_span| model_record(model_span, span)),
                    );
                }
                record.regions.push(region);
            }
            #[cfg(not(feature = "scorer"))]
            for span in &analysis.spans {
                record.regions.push(region_record(
                    grammar,
                    span,
                    options.candidate_spoken,
                    &mut timings,
                ));
            }
            record.model_spoken = model.map(|(text, _)| text);
            if options.paths {
                let (structure, spans) = chosen_reading(&analysis, &classified);
                record.structure = Some(structure.to_string());
                record.spans = Some(spans.into_iter().map(range).collect());
                let (refused, kept): (Vec<_>, Vec<_>) =
                    classified.iter().partition(|path| path.refused.is_some());
                let record_of = |path| path_record(&analysis, path);
                record.paths = Some(kept.into_iter().map(record_of).collect());
                record.refused_paths =
                    (!refused.is_empty()).then(|| refused.into_iter().map(record_of).collect());
            }
        }
        Err(error) => record
            .diagnostics
            .push(format!("normalize failed: {error}")),
    }
    if options.timed {
        record.compose_us = Some(measured.compose_us);
        record.n_best_us = Some(measured.n_best_us);
        record.verbalize_us = Some(measured.verbalize_us);
        record.total_us = Some(total.as_micros() as u64);
    }
    record
}

fn range(range: CodepointRange) -> [usize; 2] {
    [range.start, range.end]
}

fn path_record(analysis: &SentenceAnalysis, path: &ClassifiedPath) -> PathRecord {
    let (reading, spans) = path_reading(analysis, path);
    PathRecord {
        rank: path.rank,
        weight: path.weight,
        rendering: reading.to_string(),
        spans: spans.into_iter().map(range).collect(),
        nodes: path.nodes.iter().copied().map(range).collect(),
        refused: path.refused.map(|refusal| refusal.name()),
    }
}

/// The bytes of `--input`, `-` for standard input.
fn read_input(path: &Path) -> Vec<u8> {
    if path.as_os_str() == "-" {
        let mut buffer = Vec::new();
        if let Err(error) = std::io::Read::read_to_end(&mut std::io::stdin(), &mut buffer) {
            eprintln!("night-heron: cannot read standard input: {error}");
            std::process::exit(2);
        }
        buffer
    } else {
        match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("night-heron: cannot read {}: {error}", path.display());
                std::process::exit(2);
            }
        }
    }
}

/// `--output`, `-` for standard output.
fn open_output(path: &Path) -> BufWriter<Box<dyn Write>> {
    let output: Box<dyn Write> = if path.as_os_str() == "-" {
        Box::new(std::io::stdout())
    } else {
        match std::fs::File::create(path) {
            Ok(file) => Box::new(file),
            Err(error) => {
                eprintln!("night-heron: cannot create {}: {error}", path.display());
                std::process::exit(2);
            }
        }
    };
    BufWriter::new(output)
}

/// The input's lines, without line endings.
fn lines(input: &[u8]) -> Vec<&[u8]> {
    let mut lines = input.split(|byte| *byte == b'\n').collect::<Vec<_>>();
    if lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines
        .into_iter()
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .collect()
}

fn write_line(output: &mut impl Write, line: &str) {
    if let Err(error) = writeln!(output, "{line}") {
        eprintln!("night-heron: cannot write output: {error}");
        std::process::exit(2);
    }
}

/// One line of structures: the record to write, and the structure when
/// the line holds one.
fn structure_line(
    raw: &[u8],
    arguments: &StructureArguments,
) -> (
    serde_json::Map<String, serde_json::Value>,
    Result<Node, String>,
) {
    let text = String::from_utf8_lossy(raw);
    let (record, structure) = if std::str::from_utf8(raw).is_err() {
        let mut record = serde_json::Map::new();
        if !arguments.jsonl {
            record.insert("structure".into(), text.to_string().into());
        }
        (record, Err("not valid UTF-8".to_string()))
    } else if arguments.jsonl {
        match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(serde_json::Value::Object(record)) => {
                let structure = record
                    .get(&arguments.field)
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
                    .ok_or_else(|| format!("no string field {:?}", arguments.field));
                (record, structure)
            }
            Ok(_) => (serde_json::Map::new(), Err("not a JSON object".to_string())),
            Err(error) => (serde_json::Map::new(), Err(format!("not JSON: {error}"))),
        }
    } else {
        let mut record = serde_json::Map::new();
        record.insert("structure".into(), text.to_string().into());
        (record, Ok(text.to_string()))
    };
    let node = structure.and_then(|structure| {
        let wire: quark::Node = structure
            .parse()
            .map_err(|error| format!("not a node: {error}"))?;
        from_quark(&wire, Strictness::Strict).map_err(|error| error.to_string())
    });
    (record, node)
}

/// The input's lines that hold more than Unicode whitespace.
fn structure_lines(input: &[u8]) -> Vec<&[u8]> {
    lines(input)
        .into_iter()
        .filter(|line| {
            !std::str::from_utf8(line).is_ok_and(|text| text.chars().all(char::is_whitespace))
        })
        .collect()
}

/// `check`: every structure of the input against the structural rules, in
/// batches of one run each.
fn run_check(arguments: &CheckArguments) {
    const BATCH: usize = 256;
    let tables_path = arguments
        .tables
        .clone()
        .or_else(|| arguments.grammar.as_ref().map(|dir| dir.join("tables.tsv")))
        .unwrap_or_else(|| {
            eprintln!("night-heron: specify --tables <PATH> or --grammar <DIR>");
            std::process::exit(2);
        });
    let tables = read_file(&tables_path)
        .and_then(|bytes| {
            LocaleTables::from_bytes(&bytes)
                .map_err(|error| format!("cannot read the tables: {error}"))
        })
        .unwrap_or_else(|error| {
            eprintln!("night-heron: {error}");
            std::process::exit(2);
        });
    let locale_tag = arguments
        .locale
        .clone()
        .unwrap_or_else(|| language_from_tables(&tables));
    let locale = Locale::get(&locale_tag).unwrap_or_else(|error| {
        eprintln!("night-heron: {error}");
        std::process::exit(2);
    });
    let backward_eras: Vec<&str> = Linearization::of(tables.catalogues())
        .backward_eras()
        .collect();
    let input = read_input(&arguments.structures.input);
    let mut output = open_output(&arguments.structures.output);
    for batch in structure_lines(&input).chunks(BATCH) {
        let mut records = Vec::with_capacity(batch.len());
        let mut nodes = Vec::new();
        for raw in batch {
            let (mut record, node) = structure_line(raw, &arguments.structures);
            record.insert("violations".into(), serde_json::Value::Array(Vec::new()));
            record.insert("error".into(), serde_json::Value::Null);
            match node {
                Ok(node) => nodes.push((records.len(), node)),
                Err(error) => {
                    record.insert("error".into(), error.into());
                }
            }
            records.push(record);
        }
        let results = check_all_in(nodes.iter().map(|(_, node)| node), locale, &backward_eras);
        for ((index, _), result) in nodes.iter().zip(results) {
            let violations: Vec<serde_json::Value> = result
                .err()
                .unwrap_or_default()
                .into_iter()
                .map(|violation| {
                    serde_json::json!({
                        "code": violation.code,
                        "message": violation.message
                    })
                })
                .collect();
            records[*index].insert("violations".into(), violations.into());
        }
        for record in records {
            let json = serde_json::Value::Object(record).to_string();
            write_line(&mut output, &json);
        }
    }
    if let Err(error) = output.flush() {
        eprintln!("night-heron: cannot write output: {error}");
        std::process::exit(2);
    }
}

/// `speak`: every structure of the input said by the verbalizer.
fn run_speak(arguments: &SpeakArguments) {
    let verbalize_path = arguments.verbalize.clone().or_else(|| {
        arguments
            .grammar
            .as_ref()
            .map(|dir| dir.join("verbalize.far"))
    });
    let tables_path = arguments
        .tables
        .clone()
        .or_else(|| arguments.grammar.as_ref().map(|dir| dir.join("tables.tsv")));
    let (Some(verbalize_path), Some(tables_path)) = (verbalize_path, tables_path) else {
        eprintln!("night-heron: specify --grammar <DIR> or both --verbalize and --tables");
        std::process::exit(2);
    };
    let backend = night_heron_normalizer::openfst_backend::OpenFstBackend;
    let verbalizer = read_file(&tables_path)
        .and_then(|bytes| {
            LocaleTables::from_bytes(&bytes)
                .map_err(|error| format!("cannot read the tables: {error}"))
        })
        .and_then(|tables| {
            Verbalizer::from_bytes_with(&backend, &read_file(&verbalize_path)?, Arc::new(tables))
                .map_err(|error| format!("cannot open the verbalizer: {error}"))
        });
    let verbalizer = match verbalizer {
        Ok(verbalizer) => verbalizer,
        Err(message) => {
            eprintln!("night-heron: {message}");
            std::process::exit(2);
        }
    };
    let input = read_input(&arguments.structures.input);
    let mut output = open_output(&arguments.structures.output);
    for raw in structure_lines(&input) {
        let (mut record, node) = structure_line(raw, &arguments.structures);
        let (words, tied_with, reason, error) = match node {
            Ok(node) => match verbalizer.verbalize(&node) {
                Ok(spoken) => match verbalizer.tied_spoken(&node) {
                    Ok(tied_with) => (Some(spoken), tied_with, None, None),
                    // Said, but whether another form ties could not be decided.
                    Err(reason) => (
                        Some(spoken),
                        None,
                        None,
                        Some(format!("tie check: {}", reason_name(&reason))),
                    ),
                },
                Err(reason) => (None, None, Some(reason_name(&reason)), None),
            },
            Err(error) => (None, None, None, Some(error)),
        };
        let spoken = words
            .as_ref()
            .map(|words| Linearization::of(verbalizer.catalogues()).join(words.split_whitespace()));
        let words = words.map(|words| words.split_whitespace().collect::<Vec<_>>().join(" "));
        record.insert("spoken".into(), spoken.into());
        record.insert("words".into(), words.into());
        record.insert("tied_with".into(), tied_with.into());
        record.insert("reason".into(), reason.into());
        record.insert("error".into(), error.into());
        write_line(&mut output, &serde_json::Value::Object(record).to_string());
    }
    if let Err(error) = output.flush() {
        eprintln!("night-heron: cannot write output: {error}");
        std::process::exit(2);
    }
}

/// The Unicode fold whose options are the JSON object `options`.
fn parse_unicode_fold(options: &str) -> Result<UnicodeFold, String> {
    serde_json::from_str(options).map_err(|error| error.to_string())
}

/// `fold`: every line of the input folded by the Unicode fold
/// (`--unicode-fold`), then as the classifier reads it (`--classifier`).
fn run_fold(arguments: &FoldArguments) {
    let fold = arguments.unicode_fold;
    let input = read_input(&arguments.input);
    let mut output = open_output(&arguments.output);
    for raw in lines(&input) {
        let text = String::from_utf8_lossy(raw);
        let text = match fold {
            Some(fold) => fold.fold(&text),
            None => text.into_owned(),
        };
        let text = if arguments.classifier {
            night_heron_normalizer::whitespace::fold(&text)
        } else {
            text
        };
        write_line(&mut output, &text);
    }
    if let Err(error) = output.flush() {
        eprintln!("night-heron: cannot write output: {error}");
        std::process::exit(2);
    }
}

fn format_scorer_failure(failure: &ScorerFailure) -> String {
    match failure.cause() {
        Some(cause) => format!(
            "span scorer {} failure on a span ({cause}); the grammar's choice stands",
            failure.name()
        ),
        None => format!(
            "span scorer {} failure on a span; the grammar's choice stands",
            failure.name()
        ),
    }
}

#[cfg(feature = "scorer")]
fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing_subscriber::filter::LevelFilter::WARN)
        .with_writer(std::io::stderr)
        .with_target(false)
        .without_time()
        .try_init();
}

fn main() {
    #[cfg(feature = "scorer")]
    init_tracing();
    let arguments = Arguments::parse();
    match &arguments.command {
        Some(Command::Check(check)) => return run_check(check),
        Some(Command::Fold(fold)) => return run_fold(fold),
        Some(Command::Speak(speak)) => return run_speak(speak),
        None => {}
    }
    let load_started = Instant::now();
    let loaded = match load(&arguments) {
        Ok(loaded) => loaded,
        Err(message) => {
            eprintln!("night-heron: {message}");
            std::process::exit(2);
        }
    };
    let load_us = load_started.elapsed().as_micros() as u64;
    for warning in loaded.grammar.load_warnings() {
        eprintln!("night-heron: tables: {warning}");
    }
    #[cfg(feature = "scorer")]
    let scorer_ref: Option<&dyn Scorer> =
        loaded.scorer.as_ref().map(|scorer| scorer as &dyn Scorer);
    #[cfg(not(feature = "scorer"))]
    let scorer_ref: Option<&dyn Scorer> = None;

    let emit_json = arguments.json
        || arguments.paths
        || arguments.candidate_spoken
        || arguments.time
        || arguments.rows.is_some();
    let options = LineOptions {
        fold: arguments.fold && !arguments.no_fold,
        timed: arguments.time,
        candidate_spoken: arguments.candidate_spoken,
        paths: arguments.paths,
    };

    let owned_input;
    let input_lines: Vec<&[u8]> = if !arguments.text.is_empty() {
        arguments.text.iter().map(String::as_bytes).collect()
    } else {
        let input_path = arguments.input.as_deref().unwrap_or_else(|| Path::new("-"));
        owned_input = read_input(input_path);
        lines(&owned_input)
    };

    let mut output = open_output(&arguments.output);
    let mut any_line_failed = false;
    for raw in input_lines {
        let mut record = run_line(&loaded.grammar, scorer_ref, raw, options);
        if record.status == "Error" {
            any_line_failed = true;
        }
        if emit_json {
            if arguments.time {
                record.load_us = Some(load_us);
            }
            let json = serde_json::to_string(&record)
                .expect("the record serializes: every field is a string, number, array, or null");
            write_line(&mut output, &json);
        } else {
            if record.status == "Error" {
                for diagnostic in &record.diagnostics {
                    eprintln!("night-heron: {diagnostic}");
                }
            } else {
                for diagnostic in &record.scorer_diagnostics {
                    eprintln!("night-heron: {diagnostic}");
                }
            }
            let spoken = record.model_spoken.as_deref().unwrap_or(&record.spoken);
            write_line(&mut output, spoken);
        }
    }
    if let Err(error) = output.flush() {
        eprintln!("night-heron: cannot write output: {error}");
        std::process::exit(2);
    }
    if any_line_failed {
        std::process::exit(1);
    }
}
