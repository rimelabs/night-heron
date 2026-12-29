# Night Heron

Night Heron is Rime's neurosymbolic text normalization system, which integrates
a weighted finite-state grammar, declarative constraints, and a compact neural
scorer. The grammar and constraints determine the valid readings of each
ambiguous span, and the scorer selects among them on the basis of sentential
context. Across three public benchmarks, Night Heron scores 9 to 35 percentage
points higher than the strongest of three widely used open-source normalization
systems, at a median latency of 3.7 ms per sentence.

This repository contains the Rust runtime and the `night-heron` command-line
tool. Release `v0.1.0` ships the English grammar and scorer under Apache 2.0.
The grammar runs on its own, on a CPU, without the scorer.

## Benchmarks

Sentence accuracy on three public English benchmarks, the Google text
normalization data (Google TN), PolyNorm-Bench, and Yomiwake, against three
open-source normalization systems with their default English settings:

| System | [Google TN](https://arxiv.org/abs/1611.00068), all (748,066) | Google TN, changed (382,955) | [PolyNorm-Bench](https://arxiv.org/abs/2511.03080) (540) | [Yomiwake](https://huggingface.co/datasets/fishaudio/yomiwake) (100) |
| --- | ---: | ---: | ---: | ---: |
| **Night Heron, grammar + scorer** | **86.2%** | **74.7%** | **79.4%** | **100** |
| Night Heron, grammar only | 85.6% | 73.3% | 76.9% | 77 |
| Zyphra TextNorm `0.4.1` | 76.4% | 56.3% | 48.5% | 65 |
| NVIDIA NeMo text processing `1.2.0` | 76.8% | 56.8% | 37.4% | 41 |
| `wetext` `0.2.1` | 71.8% | 46.5% | 35.9% | 36 |

On Google TN and PolyNorm-Bench, a sentence counts as correct if it matches the
reference normalization exactly, ignoring case, punctuation, and spacing. The
"changed" column counts only the sentences whose reference normalization differs
from the written text. On Yomiwake, a sentence counts as correct if every target
span is read as one of the benchmark's listed accepted readings.

[`benchmarks/`](benchmarks/) reproduces this table and gives the full scoring
rules. The median latency of 3.7 ms per sentence was measured inside Rime's TTS
engine, with the scorer on a GPU.

## Quick start

### 1. Install the command-line tool

Building requires Rust `1.92+` (Edition `2024`) and a C++17 compiler for the
vendored OpenFst `1.8.5`. Linux `x86_64` is supported and is the primary CI
target. macOS `aarch64` and `x86_64` are experimental, and Intel macOS needs
`ort-load-dynamic` and `ORT_DYLIB_PATH` for the scorer.

```sh
# Grammar and scorer (vendored OpenFst, with a CPU ONNX Runtime downloaded at build time from cdn.pyke.io)
cargo install --locked night-heron-cli

# Grammar only (no ONNX Runtime)
cargo install --locked night-heron-cli --no-default-features

# System ONNX Runtime (offline builds, Nix and distributions, Intel macOS, or CUDA)
cargo install --locked night-heron-cli --no-default-features --features scorer,ort-load-dynamic
```

### 2. Download the English grammar and scorer

Both are published on
[GitHub Releases](https://github.com/rimelabs/night-heron/releases/tag/v0.1.0):

```sh
# English grammar (~2 MiB), required
curl -fsSLO https://github.com/rimelabs/night-heron/releases/download/v0.1.0/night-heron-en-grammar-v0.1.0.tar.gz

# English scorer (~245 MiB), optional
curl -fsSLO https://github.com/rimelabs/night-heron/releases/download/v0.1.0/night-heron-en-scorer-v0.1.0.tar.gz

# SHA-256 checksums
curl -fsSLO https://github.com/rimelabs/night-heron/releases/download/v0.1.0/SHA256SUMS

sha256sum -c --ignore-missing SHA256SUMS   # macOS: shasum -a 256 -c SHA256SUMS
tar -xzf night-heron-en-grammar-v0.1.0.tar.gz   # unpacks to ./en/
tar -xzf night-heron-en-scorer-v0.1.0.tar.gz    # unpacks to ./en/scorer/
```

The scorer is trained for one grammar. `far_fingerprint` in
`en/scorer/io.json` names it, and the runtime refuses to pair the scorer with
any other.

### 3. Normalize text

```sh
# Grammar only
night-heron --grammar ./en 'Dr. Smith paid $4.20 for 2/3 lb at 3:30pm.'

# Grammar and scorer (CPU by default)
night-heron --grammar ./en --model ./en/scorer "Meet at 42 Oak St. on 4/20."

# One JSON object per line: spans, candidate structures, and the scorer's choice
echo "Call 555-0147 or visit example.org." \
  | night-heron --grammar ./en --model ./en/scorer --json --paths --candidate-spoken

# Spell a span letter by letter with spell(...)
night-heron --grammar ./en "Confirm code spell(AB12-C) at spell(example.org)."
```

The `check`, `speak`, and `fold` subcommands check structures against the
constraints, verbalize structures written in Quark, and apply the Unicode fold.
See `night-heron --help` for every option.

## Using Night Heron from Rust

```sh
# Grammar only (the default, with no ONNX Runtime)
cargo add night-heron

# Grammar and scorer (CPU ONNX Runtime downloaded at build time)
cargo add night-heron --features scorer
```

### Grammar only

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

`Grammar::normalize` keeps code-point offsets 1:1 with its input, so every
`AnalyzedSpan` range indexes the string passed to it. `UnicodeFold::fold` can
expand one character into several (ligatures, compatibility punctuation), so
apply it before `normalize`, not after.

### Grammar and scorer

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

## Workspace

### Crates

| Crate | Purpose |
| --- | --- |
| `night-heron` | Library facade, the recommended entry point for Rust callers |
| `night-heron-cli` | The `night-heron` command-line tool |
| `night-heron-normalizer` | OpenFst runtime, C++ lookahead bridge, and the optional ONNX scorer |
| `night-heron-structure` | Typed structures, the Datalog constraint checker, and embedded CLDR and libphonenumber metadata |
| `night-heron-quark` | Quark parser, serializer, and notation |

### Feature flags

| Feature | Library crates | `night-heron-cli` | Behavior |
| --- | --- | --- | --- |
| `default` | `["ort-download-binaries"]` | `["scorer", "ort-download-binaries"]` | Library crates stay grammar-only until `scorer` is enabled. The CLI includes the CPU scorer. |
| `scorer` | opt-in | default | Enables `OnnxScorer`, `LoadOptions`, `Execution`, and the CLI's `--model` and `--tau`. Pins `ort = "=2.0.0-rc.15"` (ONNX Runtime `1.24.0+`). No `ort` types appear in the public API. |
| `ort-download-binaries` | default (no-op without `scorer`) | default | Downloads prebuilt ONNX Runtime binaries at build time. |
| `ort-load-dynamic` | opt-in (enables `scorer`) | opt-in | Loads a system `libonnxruntime` (`1.24.0+`) at run time from `ORT_DYLIB_PATH`, with no network access at build time. |
| `cuda` | opt-in (enables `scorer`) | opt-in | Enables the CUDA execution provider (`Execution::Cuda`, `Execution::CudaThenCpu`). |

### Build notes

- **OpenFst:** `openfst-sys` compiles OpenFst `1.8.5` from vendored source. Set
  `OPENFST_DIR` or `OPENFST_USE_PKG_CONFIG=1` to use an installed OpenFst
  `1.8.5` instead.
- **Build-time download:** with `scorer` and `ort-download-binaries`, `ort-sys`
  downloads ONNX Runtime from `cdn.pyke.io` (run by the `ort` project, not
  Microsoft). For offline or reproducible builds, use
  `--no-default-features --features scorer,ort-load-dynamic` with
  `ORT_DYLIB_PATH`.
- **One ONNX Runtime environment per process:** `OnnxScorer::load` creates the
  process-wide `ort::Environment`. To use your own environment or session pool,
  supply an `Inference` implementation through
  `night_heron_normalizer::scorer::onnx::OnnxScorer::load_with`.
- **CUDA with `cargo install`:** the downloaded CUDA provider libraries stay in
  Cargo's build directory. Install with
  `--no-default-features --features scorer,cuda,ort-load-dynamic` and point
  `ORT_DYLIB_PATH` (and `LD_LIBRARY_PATH` if needed) at a CUDA-enabled
  `libonnxruntime.so`.

## Resources

- [Night Heron: Rime's neurosymbolic approach to text normalization](https://www.rime.ai/labs/night-heron):
  the blog post, covering the design, the four stages, and the benchmark results.
- [`openfst-rs`](https://github.com/rimelabs/openfst-rs): the safe Rust bindings
  for OpenFst that Night Heron runs on.
- [`benchmarks/`](benchmarks/): scripts that reproduce the benchmark table.

## License

Night Heron is licensed under the Apache License, Version 2.0 (see
[LICENSE](LICENSE)). Third-party software, models, and data, with their
versions and licenses, are listed in [NOTICE](NOTICE).
