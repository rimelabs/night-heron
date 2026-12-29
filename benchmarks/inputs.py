"""The benchmarks, as fetch.py leaves them in data/.

Each loader returns (sentence, reference) pairs in a fixed order: the sentence is what every system normalizes, and
the reference is what score.py compares the output with. Every output file follows the same order.
"""

import json
import sys
from pathlib import Path

DATA = Path(__file__).resolve().parent / "data"
GOOGLE = DATA / "google-tn" / "sentences.tsv"
POLYNORM = DATA / "polynorm-bench" / "polynorm_bench" / "en-US" / "en-US_groundtruth.jsonl"
YOMIWAKE = DATA / "yomiwake"


def collapse_whitespace(text: str) -> str:
    """Collapse runs of whitespace, as every system sees each sentence."""
    return " ".join(text.split())


def load_google() -> list[tuple[str, str]]:
    """Every Google TN sentence, with its reference normalization."""
    with open(GOOGLE, encoding="utf-8") as f:
        return [tuple(line.rstrip("\n").split("\t")[1:]) for line in f]


def load_polynorm() -> list[tuple[str, str]]:
    """The 539 PolyNorm-Bench sentences with text, with their reference normalizations. The benchmark's one row with
    empty text is left out: no system is run on it, and score.py counts it as correct for every system."""
    with open(POLYNORM, encoding="utf-8") as f:
        rows = [json.loads(line) for line in f]
    return [(collapse_whitespace(r["original_text"]), r["normalized_text"]) for r in rows if r["original_text"].strip()]


def load_yomiwake() -> list[tuple[str, dict]]:
    """The 100 scored en-context sentences (spares excluded), in id order, each with its item as Yomiwake's own code
    loads it: the target spans and their accepted readings."""
    sys.path.insert(0, str(YOMIWAKE / "eval"))
    from yomiwake_eval import items

    loaded = items.load_items(str(YOMIWAKE / "data" / "en-context" / "test.jsonl"), ["en-context"], include_spare=False)
    return [(collapse_whitespace(item["text"]), item) for _, item in sorted(loaded["en-context"].items())]


LOADERS = {"google": load_google, "polynorm": load_polynorm, "yomiwake": load_yomiwake}
PATHS = {"google": GOOGLE, "polynorm": POLYNORM, "yomiwake": YOMIWAKE}


def fetched_benchmarks() -> list[str]:
    """The benchmarks fetched into data/, in the README's order."""
    return [name for name, path in PATHS.items() if path.exists()]
