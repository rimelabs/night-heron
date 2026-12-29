"""Print the benchmark table for every system with outputs in outputs/.

    python3 score.py

Each benchmark's scoring rule is in the docstring of its function below. A missing output file leaves its cells
empty; an output file with too few or too many lines is an error.
"""

import json
import re
import sys
import unicodedata
from collections.abc import Iterator
from pathlib import Path

import inputs

OUTPUTS = Path(__file__).resolve().parent / "outputs"

# Row label -> (output file stem, JSON field for Night Heron's JSONL, or None for a baseline's text file).
SYSTEMS = {
    "Night Heron, grammar + scorer": ("night-heron", "model_spoken"),
    "Night Heron, grammar only": ("night-heron", "spoken"),
    "Zyphra TextNorm 0.4.1": ("zyphra", None),
    "NVIDIA NeMo text processing 1.2.0": ("nemo", None),
    "wetext 0.2.1": ("wetext", None),
}


# Reading outputs


def read_night_heron(path: Path, field: str) -> Iterator[str]:
    """One field of the CLI's JSONL, line by line; reports lines whose analysis did not succeed."""
    failed = 0
    with open(path, encoding="utf-8") as f:
        for number, line in enumerate(f, 1):
            record = json.loads(line)
            if field not in record:
                sys.exit(f"{path.name}:{number}: no {field!r}; was night-heron run with --model?")
            failed += record["status"] != "Ok"
            yield record[field] or ""
    if failed:
        print(f"{path.name}: {failed} lines with a status other than Ok", file=sys.stderr)


def read_baseline(path: Path) -> Iterator[str]:
    with open(path, encoding="utf-8") as f:
        for line in f:
            yield line.rstrip("\n")


def read_outputs(label: str, benchmark: str) -> Iterator[str] | None:
    stem, field = SYSTEMS[label]
    path = OUTPUTS / f"{stem}.{benchmark}.{'jsonl' if field else 'txt'}"
    if not path.exists():
        return None
    return read_night_heron(path, field) if field else read_baseline(path)


# Scoring


def fold(text: str) -> str:
    """Ignore case, punctuation (hyphens included), and spacing: casefold, turn every Unicode punctuation mark into
    a space, and collapse whitespace."""
    spaced = "".join(" " if unicodedata.category(c).startswith("P") else c for c in text.casefold())
    return " ".join(spaced.split())


def score_google(lines: Iterator[str]) -> list[str]:
    """Google TN: a sentence is correct if its folded output equals its folded reference. The reference writes a
    token read as silence as "sil", which is dropped. "Changed" counts only the 382,955 sentences whose folded
    reference differs from the folded written text."""
    right = changed = changed_right = 0
    rows = inputs.load_google()
    for output, (written, reference) in zip(lines, rows, strict=True):
        reference = fold(re.sub(r"(?<!\S)sil(?!\S)", " ", reference))
        correct = fold(output) == reference
        right += correct
        if fold(written) != reference:
            changed += 1
            changed_right += correct
    return [f"{100 * right / len(rows):.1f}%", f"{100 * changed_right / changed:.1f}%"]


def score_polynorm(lines: Iterator[str]) -> list[str]:
    """PolyNorm-Bench: a sentence is correct if its folded output equals its folded reference. The benchmark's one row
    with empty text is not run and counts as correct for every system, so scores are out of 540."""
    rows = inputs.load_polynorm()
    right = sum(fold(output) == fold(reference) for output, (_, reference) in zip(lines, rows, strict=True))
    return [f"{100 * (right + 1) / (len(rows) + 1):.1f}%"]


def score_yomiwake(lines: Iterator[str]) -> list[str]:
    """Yomiwake: a sentence is correct if every target span is read as one of its accepted readings.

    Each system's normalized text is passed to the benchmark's checker as both recognizer transcripts ("mai" and
    "dg"). Spans the checker cannot settle, which the official procedure refers to a language model listening to the
    audio, are scored by rule: digit-grouping spans are compared with their accepted readings, a span left as written
    is correct if the written form is accepted, and any other unsettled span is wrong."""
    rows = inputs.load_yomiwake()  # also puts the matcher on the import path
    from yomiwake_eval import align_en, constants, rules

    def span_passes(item: dict, target: int, decision: dict) -> bool:
        if decision["mai"]["how"] == "surface_echo":
            return decision["mai"]["heard"] in item["targets"][target]["accepted"]
        if decision["mai"]["how"] == "number_grouping":
            key = align_en.SpanKey(item, target, constants.EN_POLICY)
            return key.match(decision["mai"]["heard"].split(), "gemini")[0] == "ACC"
        return decision["asr_verdict"] == "PASS"

    right = 0
    for output, (_, item) in zip(lines, rows, strict=True):
        decisions = rules.en_asr_decisions(item, {"mai": output, "dg": output})
        right += all(span_passes(item, t, decisions[t]) for t in range(len(item["targets"])))
    return [str(right)]


# Benchmark -> (scoring function, its columns in the table).
BENCHMARKS = {
    "google": (score_google, ["Google TN, all", "Google TN, changed"]),
    "polynorm": (score_polynorm, ["PolyNorm-Bench"]),
    "yomiwake": (score_yomiwake, ["Yomiwake"]),
}


def main() -> None:
    columns = [column for _, names in BENCHMARKS.values() for column in names]
    print("| System | " + " | ".join(columns) + " |")
    print("| --- |" + " ---: |" * len(columns))
    fetched = inputs.fetched_benchmarks()
    for label in SYSTEMS:
        cells = []
        for benchmark, (score, names) in BENCHMARKS.items():
            lines = read_outputs(label, benchmark) if benchmark in fetched else None
            cells += score(lines) if lines else ["-"] * len(names)
        if any(cell != "-" for cell in cells):
            print(f"| {label} | " + " | ".join(cells) + " |")


if __name__ == "__main__":
    main()
