# night-heron-normalizer

Core neurosymbolic text-normalization runtime for [Night Heron](https://github.com/rimelabs/night-heron),
combining compiled OpenFST WFST grammars and Datalog structural constraints
with an optional neural ONNX span scorer.
Most Rust callers should depend on the curated `night-heron` facade crate; depend
on `night-heron-normalizer` directly when you need lower-level pipeline modules
or custom `Inference` / `Backend` hooks.

## Pipeline Overview

1. **Fold (`whitespace`)** — maps non-ASCII whitespace, zero-width space, and
   compatibility hyphens to ASCII 1:1 per code point so span offsets stay aligned
   with the input string. Use [`UnicodeFold`](src/unicode_fold.rs) beforehand when
   folding stylistic ASCII variants (ligatures, full-width characters, or native
   digits) that can expand 1:N.
2. **Classify (`classify`)** — composes the sentence with `classify.far`'s
   `TOKENIZE_AND_CLASSIFY` transducer via the OpenFST lookahead bridge and
   extracts the n-best paths.
3. **Parse & Shape Rules (`classify/refusal.rs`)** — parses paths as quark
   streams, closes regions into spans, and applies language-agnostic shape rules
   (`glued_mark`, `word_cut`, `unsaid_mark`).
4. **Structural Rules (`night-heron-structure`)** — checks candidate structures
   against the locale's Datalog constraints and drops invalid readings.
5. **Merge Wording Variants (`classify`)** — merges candidates that speak
   identically into the cheaper reading while preserving distinct readings.
6. **Score (`scorer`)** — selects one candidate per span using
   `GrammarWeightScorer` by default, or the optional neural `scorer::onnx::OnnxScorer`
   paired with the grammar's `GrammarFingerprint`.
7. **Verbalize (`verbalizer`, `tables`)** — serializes the chosen structure in
   `ORDER` with derived locale-table fields and speaks it through `verbalize.far`.
8. **Linearize (`normalize`)** — joins spoken spans and punctuation according to
   `linearizer_table` rules.

## Grammar Artifacts

A grammar directory opened with `Grammar::open_dir(dir, language)` contains:

| File | Role |
| --- | --- |
| `classify.far` | Classifier FST archive (`TOKENIZE_AND_CLASSIFY`, `#quark=1` output symbol table) |
| `verbalize.far` | Verbalizer FST archive (`ALL`, `ORDER`, and optional `NUMBER_WORDS`) |
| `tables.tsv` | Locale tables (`# quark TABLES v1`: unit catalogue, linearizer, mark, spell, and domain tables) |
| `unspeakable_glyphs.txt` | Optional glyph-guard list used alongside an ONNX span scorer |

## Feature Flags

OpenFST 1.8.5 is always compiled from vendored source via `openfst-sys` (or
pointed at an installed OpenFST via `OPENFST_DIR` / `OPENFST_USE_PKG_CONFIG=1`).

- `default = ["ort-download-binaries"]` — grammar-only by default (no ONNX
  Runtime dependency until `scorer` is enabled).
- `scorer` — enables `scorer::onnx` (`OnnxScorer`, `LoadOptions`, `Execution`,
  `ExportContract`, `check_pairing`).
- `ort-download-binaries` — when `scorer` is enabled, downloads prebuilt ONNX
  Runtime binaries via `rustls` from `cdn.pyke.io`.
- `ort-load-dynamic` — enables `scorer` and loads a system `libonnxruntime`
  shared library at runtime via `ORT_DYLIB_PATH` with no build-time downloads.
- `cuda` — enables `scorer` with the ONNX Runtime CUDA execution provider.

## License

Licensed under the Apache License, Version 2.0. See the repository `LICENSE` and
crate-local [NOTICE](NOTICE) for third-party attributions.
