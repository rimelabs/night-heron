# `night-heron-cli` (`night-heron`)

Command-line text normalizer for [Night Heron](https://github.com/rimelabs/night-heron)
WFST grammars and the optional neural ONNX span scorer.

## Installation

```sh
# Full CLI (vendored OpenFST 1.8.5 + CPU ONNX scorer via prebuilt binaries from cdn.pyke.io)
cargo install --locked night-heron-cli

# Grammar-only CLI (zero ONNX Runtime dependency)
cargo install --locked night-heron-cli --no-default-features

# System / dynamic ONNX Runtime (offline, Nix/distro, Intel macOS, or CUDA)
cargo install --locked night-heron-cli --no-default-features --features scorer,ort-load-dynamic
```

Requires Rust `1.92+` and a C++17 compiler. Linux `x86_64` is supported; macOS
is experimental; Windows MSVC is unsupported (use WSL2).

## Usage

Download and unpack the English grammar (and optional scorer) release archives
from [GitHub Releases](https://github.com/rimelabs/night-heron/releases), then
run `night-heron`:

```sh
# Normalize inline sentences to plain spoken text
night-heron --grammar ./en 'Dr. Smith paid $4.20 for 2/3 lb at 3:30pm.'

# Contextual disambiguation with a paired ONNX span scorer
night-heron --grammar ./en --model ./en/scorer "Meet at 42 Oak St. on 4/20."

# Pipe lines from stdin and inspect spans, candidates, and scorer decisions as JSONL
echo "Call 555-0147 or visit example.org." \
  | night-heron --grammar ./en --model ./en/scorer --json --paths --candidate-spoken

# Fold stylistic Unicode variants (full-width digits, ligatures) before normalizing
night-heron --grammar ./en --fold "Café seats ４８."

# Explicit file paths instead of --grammar <DIR>
night-heron --classify ./en/classify.far --verbalize ./en/verbalize.far \
  --tables ./en/tables.tsv --language en --json --input lines.txt --output out.jsonl
```

By default, `night-heron` reads standard input (`--input -`) when no positional
`TEXT` arguments are passed, infers `--language` from `tables.tsv`, and writes
one spoken line per input sentence to standard output (`--output -`). Pass
`--json` (or `--paths`, `--candidate-spoken`, or `--time`) for structured JSONL
output. Exit status `1` indicates that one or more input lines failed
normalization (all lines are still processed and written). Exit status `2`
indicates invalid arguments, a missing or unpaired artifact, or an I/O failure.

### Subcommands

| Subcommand | Purpose |
| --- | --- |
| *(default)* | Normalize sentences through a grammar (and optional `--model` scorer). |
| `check` | Validate quark structures against structural rules (`--grammar <DIR>` or `--tables <PATH>` + optional `--locale`). |
| `speak` | Verbalize quark structures (`--grammar <DIR>` or `--verbalize <PATH> --tables <PATH>`). |
| `fold` | Apply `UnicodeFold` (`--unicode-fold <JSON>`) and/or classifier whitespace folding (`--classifier`). |

Run `night-heron --help` or `night-heron <subcommand> --help` for full options.

## Feature flags

| Feature | Default | Effect |
| --- | --- | --- |
| `scorer` | yes | Enables `--model`, `--unspeakable-glyphs`, `--tau`, and `--model-execution`. |
| `ort-download-binaries` | yes | Downloads prebuilt CPU ONNX Runtime libraries from `cdn.pyke.io` via `rustls`. |
| `ort-load-dynamic` | no | Enables `scorer` and loads a system `libonnxruntime` shared library via `ORT_DYLIB_PATH`. |
| `cuda` | no | Enables `scorer` and CUDA execution (`--model-execution cuda` / `cuda_then_cpu`); pair with `--no-default-features --features scorer,cuda,ort-load-dynamic` and `ORT_DYLIB_PATH` when installing with `cargo install`. |

## License

Licensed under the Apache License, Version 2.0. See `LICENSE` and `NOTICE`.
