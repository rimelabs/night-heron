# Benchmarks

These scripts reproduce the benchmark table in the
[top-level README](../README.md): Night Heron, with and without its scorer,
against three open-source normalization systems on three public English
benchmarks.

## Requirements

- Python 3.10+, `git`, and the `night-heron` CLI with the English grammar and
  scorer (see the [top-level README](../README.md)).
- For Google TN, `en_train.csv.zip` from the
  [Kaggle competition](https://www.kaggle.com/competitions/text-normalization-challenge-english-language/data),
  which needs a Kaggle account. PolyNorm-Bench and Yomiwake download without one.
- For the baselines, the versions pinned in `requirements-baselines.txt`, ideally
  one virtual environment per system. `run.py` stops if an installed version
  differs.

## Reproduce the table

Run the steps from this directory.

**1. Fetch the benchmarks.** `--google` builds Google TN from the Kaggle archive.
Without it, only PolyNorm-Bench and Yomiwake are fetched.

```sh
python3 fetch.py --google ~/Downloads/en_train.csv.zip
```

**2. Normalize every sentence.** One Night Heron run gives both the grammar alone
and the grammar with the scorer. Google TN takes about an hour on a 32-core CPU.
Add `--benchmarks polynorm yomiwake` to skip it.

```sh
python3 run.py night-heron --grammar ../en --model ../en/scorer --jobs 4
```

Then run each baseline from its own environment:

```sh
python3 run.py zyphra --jobs 8
python3 run.py nemo --jobs 8
python3 run.py wetext --jobs 8
```

**3. Print the table.** Systems without outputs are left out.

```sh
python3 score.py
```

## Scoring

Every system sees each sentence with its runs of whitespace collapsed to one
space. Each rule below is implemented, and stated again, in its own function in
[`score.py`](score.py).

**Google TN and PolyNorm-Bench:** a sentence counts as correct if it matches the
reference normalization exactly, ignoring case, punctuation (hyphens included),
and spacing. On Google TN, the "changed" column counts only the 382,955
sentences whose reference normalization differs from the written text. On
PolyNorm-Bench, the one row with empty text counts as correct for every system,
so scores are out of 540.

**Yomiwake:** a sentence counts as correct if every target span is read as one
of its accepted readings. Yomiwake was built for speech: its official procedure
transcribes each system's audio and checks the transcript with the benchmark's
own checker, which refers any span it cannot settle to a language model that
listens to the audio. Here the same checker reads each system's normalized text
instead of a transcript, and the spans it cannot settle are scored by rule. A
span whose reading depends on how digits are grouped, such as a ZIP code or a
phone number, is compared directly with its accepted readings. A span left as
written, such as "V" in "V-neck", counts as correct if the written form is one
of its accepted readings. Any other unsettled span counts as wrong. The official
procedure may score some spans differently.

## Benchmark sources

The benchmarks are downloaded from their sources and are not redistributed here.

| Benchmark | Source | License |
| --- | --- | --- |
| [Google text normalization data](https://arxiv.org/abs/1611.00068) (Google TN), English train set, 748,066 sentences | `en_train.csv.zip` from the [Kaggle competition](https://www.kaggle.com/competitions/text-normalization-challenge-english-language/data) (account required) | Kaggle competition rules |
| [PolyNorm-Bench](https://arxiv.org/abs/2511.03080), en-US, 540 sentences | [apple-aiml-research/ml-speech-polynorm-bench](https://github.com/apple-aiml-research/ml-speech-polynorm-bench) at `f3c67e0` | CC BY-NC-ND 4.0 |
| [Yomiwake](https://huggingface.co/datasets/fishaudio/yomiwake), en-context, 100 sentences | Hugging Face `fishaudio/yomiwake` at `0b74ea1` (data and checker) | CC BY 4.0 (data), Apache 2.0 (checker) |
