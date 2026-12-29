"""Fetch the benchmarks into data/. Nothing here is redistributed with this repository.

    python3 fetch.py                                     # PolyNorm-Bench (GitHub) and Yomiwake (Hugging Face)
    python3 fetch.py --google path/to/en_train.csv.zip   # also Google TN, built from the Kaggle archive

Google TN's en_train.csv.zip is on the Kaggle competition page, which needs an account and acceptance of the rules:
https://www.kaggle.com/competitions/text-normalization-challenge-english-language/data
"""

import argparse
import csv
import io
import os
import subprocess
import zipfile
from collections import defaultdict
from pathlib import Path

import inputs


def clone_at_commit(destination: Path, url: str, commit: str) -> None:
    if not destination.exists():
        # Large files (Yomiwake's audio) stay as Git LFS pointers: scoring reads only text.
        env = {**os.environ, "GIT_LFS_SKIP_SMUDGE": "1"}
        subprocess.run(["git", "clone", "--quiet", url, str(destination)], check=True, env=env)
    subprocess.run(["git", "-C", str(destination), "checkout", "--quiet", commit], check=True)
    print(f"{destination.name}: {commit[:12]}")


def join_tokens(tokens: list[str]) -> str:
    """Google TN's tokens as running text: no space before closing punctuation or after an opening bracket."""
    text = ""
    for i, token in enumerate(tokens):
        glued = i == 0 or token in ".,;:!?)]}%" or tokens[i - 1] in "([{"
        text += ("" if glued else " ") + token
    return inputs.collapse_whitespace(text)


def fetch_google(archive: Path) -> None:
    """Every sentence of the English train set: its `before` tokens as written, its `after` tokens as reference."""
    sentences = defaultdict(list)
    with zipfile.ZipFile(archive) as z, z.open("en_train.csv") as raw:
        for row in csv.DictReader(io.TextIOWrapper(raw, encoding="utf-8", newline="")):
            sentences[row["sentence_id"]].append((row["before"], row["after"]))
    inputs.GOOGLE.parent.mkdir(parents=True, exist_ok=True)
    kept = 0
    with open(inputs.GOOGLE, "w", encoding="utf-8") as out:
        for key in sorted(sentences, key=int):
            tokens = sentences[key]
            if any(c in text for pair in tokens for text in pair for c in "\t\n\r"):
                continue
            written = join_tokens([before for before, _ in tokens])
            if written:
                out.write(f"{key}\t{written}\t{join_tokens([after for _, after in tokens])}\n")
                kept += 1
    print(f"google-tn: {kept:,} sentences")


def fetch_polynorm() -> None:
    clone_at_commit(
        inputs.POLYNORM.parents[2],
        "https://github.com/apple-aiml-research/ml-speech-polynorm-bench",
        "f3c67e047bea6b7c40bc2466c0fdaad51d8ce67d",
    )


def fetch_yomiwake() -> None:
    clone_at_commit(
        inputs.YOMIWAKE,
        "https://huggingface.co/datasets/fishaudio/yomiwake",
        "0b74ea181315cf39cf5b9b1bc229245a68bd3c9a",
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--google", type=Path, help="en_train.csv.zip from the Kaggle competition")
    args = parser.parse_args()
    inputs.DATA.mkdir(exist_ok=True)
    if args.google:
        fetch_google(args.google)
    fetch_polynorm()
    fetch_yomiwake()


if __name__ == "__main__":
    main()
