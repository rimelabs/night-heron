# Night Heron

Two-stage text normalization for text-to-speech: weighted finite-state
transducer (WFST) grammars compiled with OpenFST, paired with an optional
neural ONNX span scorer for contextual disambiguation.

- **Language scope (`v0.1.0`):** English (`en`) grammar and span scorer release
  bundles.
- **Toolchain:** Rust `1.92+`, Edition `2024`, plus a C++17 compiler for
  vendored OpenFST `1.8.5`.
- **Platform support:**
  - **Linux (`x86_64`):** Supported (primary CI target).
  - **macOS (`aarch64` / `x86_64`):** Experimental (Intel macOS requires
    `ort-load-dynamic` + `ORT_DYLIB_PATH` when using the ONNX scorer).
  - **Windows (MSVC):** Unsupported because vendored OpenFST `1.8.5` assumes a
    POSIX environment; use WSL2 on Windows.
- **License:** Apache License, Version 2.0 ([LICENSE](LICENSE)), with
  third-party attributions in [NOTICE](NOTICE).

## Benchmarks

Evaluated on three public English text-normalization benchmarks against
Zyphra TextNorm `0.4.1`, NVIDIA NeMo text processing `1.2.0`, and `wetext`
`0.2.1` (all systems with default English settings, scored by sentence
accuracy):

| System | [Google TN](https://arxiv.org/abs/1611.00068) (748,066 sents, all) | Google TN (382,955 changed) | [PolyNorm-Bench](https://arxiv.org/abs/2511.03080) (540 sents) | [Yomiwake](https://huggingface.co/datasets/fishaudio/yomiwake) (100 context sents) |
| --- | ---: | ---: | ---: | ---: |
| **Night Heron (grammar + scorer)** | **86.2%** | **74.7%** | **79.4%** | **96%** |
| **Night Heron (grammar only)** | 85.6% | — | 76.9% | 73% |
| Zyphra TextNorm `0.4.1` | 76.4% | 56.3% | 48.5% | 61% |
| NVIDIA NeMo `1.2.0` | 76.8% | 56.8% | 37.4% | 37% |
| `wetext` `0.2.1` | 71.8% | 46.5% | 35.9% | 33% |

- **Latency:** **3.7 ms** median per sentence with the neural scorer on GPU;
  **<5 ms** for 99% of sentences with the grammar alone on CPU (no GPU
  required).
- **Scoring notes:**
  - **Google text normalization data** (Sproat & Jaitly, 2016; 748,066
    Wikipedia sentences, Kestrel references) and **PolyNorm-Bench** (Wong et
    al., 2025; 540 sentences across 27 categories): exact sentence match
    ignoring case, punctuation, and spacing. Under stricter matching that also
    compares punctuation and hyphens on PolyNorm-Bench, Zyphra scores 43.5% and
    Night Heron 40.6%, largely because Night Heron hyphenates compound numbers
    (`twenty-one` vs. `twenty one`).
  - **Yomiwake** (Fish Audio; 100 context-dependent sentences): a sentence
    counts as correct if every target span matches one of the benchmark's
    listed accepted readings, evaluated directly (without delegating the 40
    digit-grouping spans to an external language model). The neural span scorer
    accounts for +23 points over grammar-only (`73%` → `96%`).

## 1. Download English Assets

Prebuilt English grammar and neural span-scorer archives are published on
[GitHub Releases](https://github.com/rimelabs/night-heron/releases/tag/v0.1.0):

```sh
# English WFST grammar (~2 MiB) — required
curl -fsSLO https://github.com/rimelabs/night-heron/releases/download/v0.1.0/night-heron-en-grammar-v0.1.0.tar.gz

# Optional neural span scorer (~245 MiB) — for contextual disambiguation
curl -fsSLO https://github.com/rimelabs/night-heron/releases/download/v0.1.0/night-heron-en-scorer-v0.1.0.tar.gz

# SHA-256 integrity checksums
curl -fsSLO https://github.com/rimelabs/night-heron/releases/download/v0.1.0/SHA256SUMS

sha256sum -c --ignore-missing SHA256SUMS
# macOS: shasum -a 256 -c SHA256SUMS
tar -xzf night-heron-en-grammar-v0.1.0.tar.gz   # unpacks to ./en/
tar -xzf night-heron-en-scorer-v0.1.0.tar.gz    # unpacks to ./en/scorer/
```

`SHA256SUMS` verifies archive integrity. The `far_fingerprint` MD5 digest inside
`en/scorer/io.json` is strictly a pairing identifier that ensures a scorer
export is loaded only alongside the exact grammar it was trained for.

| Crate Version | Asset Release Tag | Contract Versions |
| --- | --- | --- |
| `0.1.x` | `v0.1.0` | `quark_major = 1`, `# quark TABLES v1`, `hss_components v1`, `component_policy v2`, `fallback_tier_masking v2` |

## 2. Try It First with the CLI

Install the `night-heron` binary from crates.io (`--locked` keeps dependency
versions reproducible):

```sh
# Full CLI (vendored OpenFST 1.8.5 + CPU ONNX scorer via prebuilt binaries from cdn.pyke.io)
cargo install --locked night-heron-cli

# Lightweight grammar-only CLI (zero ONNX Runtime dependency)
cargo install --locked night-heron-cli --no-default-features

# System / dynamic ONNX Runtime (airgapped builds, Nix/distros, Intel macOS, or CUDA)
cargo install --locked night-heron-cli --no-default-features --features scorer,ort-load-dynamic
```

Run it against the unpacked `./en` directory:

```sh
# Grammar-only one-liner
night-heron --grammar ./en 'Dr. Smith paid $4.20 for 2/3 lb at 3:30pm.'

# Contextual disambiguation with the ONNX span scorer (CPU out of the box)
night-heron --grammar ./en --model ./en/scorer "Meet at 42 Oak St. on 4/20."

# Pipe lines and inspect spans, candidate structures, and scorer decisions as JSONL
echo "Call 555-0147 or visit example.org." \
  | night-heron --grammar ./en --model ./en/scorer --json --paths --candidate-spoken

# Explicit spelling via the spell(...) directive
night-heron --grammar ./en "Confirm code spell(AB12-C) at spell(example.org)."
```

Additional subcommands (`check`, `speak`, `fold`) inspect structural
constraints, verbalize individual quark structures, and run Unicode folding;
run `night-heron --help` for full usage.

## 3. Use as a Rust Library

Add `night-heron` to your `Cargo.toml`:

```sh
# Grammar-only (default; no ONNX Runtime dependency)
cargo add night-heron

# With optional ONNX span scorer (CPU prebuilt binaries by default)
cargo add night-heron --features scorer
```

### Grammar-Only Normalization

```rust
use night_heron::{Grammar, UnicodeFold};

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let grammar = Grammar::open_dir("./en", "en")?;
  let input = UnicodeFold::default().fold("Dr. Smith paid $4.20 on 4/20.");
  let normalized = grammar.normalize(&input)?;
  println!("{}", normalized.text);
  Ok(())
}
```

`Grammar::normalize` preserves 1:1 codepoint offsets from its input string so
every `AnalyzedSpan` range indexes the string passed to it. Because
`UnicodeFold::fold` can expand ligatures or compatibility punctuation 1:N, apply
it before `normalize` whenever you normalize raw user text.

### Contextual Disambiguation with `OnnxScorer`

```rust
use std::path::Path;

use night_heron::{
  Grammar, LoadOptions, OnnxScorer, UnspeakableGlyphs,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let grammar = Grammar::open_dir("./en", "en")?;
  let fingerprint = grammar
    .fingerprint()
    .expect("disk-opened grammar carries a fingerprint");
  let glyphs = UnspeakableGlyphs::from_bytes(
    &std::fs::read("./en/unspeakable_glyphs.txt")?,
  )?;
  let scorer = OnnxScorer::load(
    Path::new("./en/scorer"),
    fingerprint,
    glyphs,
    LoadOptions::default(),
  )?;
  let grammar = grammar.with_scorer(Box::new(scorer));
  let normalized = grammar.normalize("Meet at 42 Oak St. on 4/20.")?;
  println!("{}", normalized.text);
  Ok(())
}
```

## 4. Workspace Crates & Feature Flags

| Crate | Purpose |
| --- | --- |
| `night-heron` | Curated library facade (recommended entrypoint for Rust callers) |
| `night-heron-cli` | Standalone `night-heron` command-line binary |
| `night-heron-normalizer` | Core OpenFST runtime, C++ lookahead bridge, and optional ONNX span scorer |
| `night-heron-structure` | Pure-Rust typed linguistic AST, structural Datalog constraint checker, and embedded CLDR/libphonenumber locale metadata |
| `night-heron-quark` | Pure-Rust wire format parser, serializer, and human-readable notation |

### Feature Flags

OpenFST `1.8.5` is compiled from vendored source via `openfst-sys` (packagers
can override with `OPENFST_DIR` or `OPENFST_USE_PKG_CONFIG=1`, targeting
OpenFST `1.8.5`).

| Feature | `night-heron` / `night-heron-normalizer` | `night-heron-cli` | Behavior |
| --- | --- | --- | --- |
| `default` | `["ort-download-binaries"]` | `["scorer", "ort-download-binaries"]` | Library crates stay grammar-only until `scorer` is enabled; the CLI includes the CPU ONNX scorer out of the box. |
| `scorer` | opt-in | enabled by default | Enables `OnnxScorer`, `LoadOptions`, `Execution`, and CLI `--model` / `--tau` flags. Pins `ort = "=2.0.0-rc.15"` (`api-24`, ONNX Runtime `1.24.0+`) internally (zero `ort` types appear in the public API). |
| `ort-download-binaries` | default (no-op without `scorer`) | default | Downloads prebuilt ONNX Runtime binaries at build time via `rustls`. |
| `ort-load-dynamic` | opt-in (enables `scorer`) | opt-in | Loads a system `libonnxruntime` shared library (`1.24.0+`, matching `api-24`) at runtime via `ORT_DYLIB_PATH` with zero network access at build time. Combine with `--no-default-features --features scorer,ort-load-dynamic` for offline, Nix, distro, or Intel macOS builds. |
| `cuda` | opt-in (enables `scorer`) | opt-in | Enables ONNX Runtime CUDA execution provider (`Execution::Cuda` and `Execution::CudaThenCpu`). |

**Process-wide `ort::Environment` note:** `OnnxScorer::load` initializes a
process-global `ort::Environment` (ONNX Runtime allows only one environment per
process). Applications that manage their own ONNX Runtime environment or
session pool can supply a custom `Inference` implementation through
`night_heron_normalizer::scorer::onnx::OnnxScorer::load_with`.

**Build-time binary download disclosure:** When `scorer` and
`ort-download-binaries` are both enabled, `ort-sys` downloads prebuilt ONNX
Runtime libraries at build time from `cdn.pyke.io` (maintained by the `ort`
project, not Microsoft). Use `--no-default-features --features scorer,ort-load-dynamic`
with `ORT_DYLIB_PATH` in airgapped or reproducible system environments.

**CUDA `cargo install` caveat:** With `ort-download-binaries`, ONNX Runtime
CUDA provider shared libraries are placed in Cargo's build directory rather than
copied into `~/.cargo/bin`. For CUDA with `night-heron-cli`, install with
`--no-default-features --features scorer,cuda,ort-load-dynamic` and point
`ORT_DYLIB_PATH` (and `LD_LIBRARY_PATH` if needed) at a CUDA-enabled
`libonnxruntime.so`.

## 5. License & Third-Party Notices

Night Heron is licensed under the **Apache License, Version 2.0**
([LICENSE](LICENSE)). Third-party software, models, and embedded data sources
(OpenFST `1.8.5` / `openfst-rs`, Unicode CLDR `48.2.3` and Confusables `18.0.0`,
Google `libphonenumber` `9.0.40`, Public Suffix List under MPL-2.0 §§3.2–3.3,
`jhu-clsp/ettin-encoder-68m`, `ort` / Microsoft ONNX Runtime, HuggingFace
`tokenizers`, `mime-db`, and Google `libaddressinput`) are documented in
[NOTICE](NOTICE).
