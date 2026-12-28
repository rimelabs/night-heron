# `night-heron`

Two-stage text normalization for text-to-speech: compiled OpenFST weighted
finite-state transducer (WFST) grammars paired with an optional neural ONNX
span scorer for contextual disambiguation.

This crate is the curated library facade over `night-heron-normalizer`,
`night-heron-structure`, and `night-heron-quark`. For a ready-to-run binary,
install [`night-heron-cli`](https://crates.io/crates/night-heron-cli).

- **Platform support:** Linux `x86_64` supported; macOS experimental; Windows
  MSVC unsupported (OpenFST requires a POSIX environment — use WSL2).
- **Toolchain:** Rust `1.92+`, Edition `2024`, and a C++17 compiler for
  vendored OpenFST `1.8.5`.
- **Assets:** Download prebuilt English (`en`) grammar and span-scorer archives
  from [GitHub Releases](https://github.com/rimelabs/night-heron/releases).

## Quickstart

Add `night-heron` to your project:

```sh
# Grammar-only (default; zero ONNX Runtime dependency)
cargo add night-heron

# With optional neural span scorer (CPU prebuilt ONNX Runtime by default)
cargo add night-heron --features scorer
```

### Grammar-only normalization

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
every span range in `normalized.analysis.spans` indexes the string passed to
it. Apply `UnicodeFold` beforehand when normalizing raw user text.

### Contextual disambiguation with `OnnxScorer`

```rust
use std::path::Path;

use night_heron::{Grammar, LoadOptions, OnnxScorer, UnspeakableGlyphs};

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

## Feature flags

| Feature | Default | Effect |
| --- | --- | --- |
| `ort-download-binaries` | yes (no-op without `scorer`) | Downloads prebuilt ONNX Runtime binaries from `cdn.pyke.io` via `rustls` when `scorer` is enabled. |
| `scorer` | no | Enables `OnnxScorer`, `LoadOptions`, `Execution`, `ExportContract`, `JudgedSpans`, `UnspeakableGlyphs`, `SpanScorerError`, and `check_pairing`. |
| `ort-load-dynamic` | no | Enables `scorer` and loads a system `libonnxruntime` shared library via `ORT_DYLIB_PATH` at runtime (use with `--no-default-features --features scorer,ort-load-dynamic` for offline/Nix/distro or Intel macOS builds). |
| `cuda` | no | Enables `scorer` and ONNX Runtime's CUDA execution provider (`Execution::Cuda`, `Execution::CudaThenCpu`). |

## License

Licensed under the Apache License, Version 2.0. See `LICENSE` and `NOTICE`.
