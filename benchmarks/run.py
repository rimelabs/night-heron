"""Normalize every fetched benchmark with one system and write its outputs to outputs/.

    python3 run.py night-heron --grammar ../en --model ../en/scorer [--cli night-heron] [--jobs 4]
    python3 run.py zyphra|nemo|wetext [--jobs 4]

Night Heron writes outputs/night-heron.<benchmark>.jsonl, the CLI's --json output: `spoken` is the grammar alone and
`model_spoken` the grammar with the scorer, so one run gives both. A baseline writes outputs/<system>.<benchmark>.txt,
one line per sentence. Each sentence has its whitespace collapsed before any system sees it.
"""

import argparse
import multiprocessing
import subprocess
import sys
import tempfile
from collections.abc import Callable
from importlib import metadata
from pathlib import Path
from typing import NamedTuple

import inputs

HERE = Path(__file__).resolve().parent
OUTPUTS = HERE / "outputs"

normalize = None  # each baseline worker process sets this in start_baseline_worker


# Night Heron


def run_night_heron(args: argparse.Namespace, benchmark: str, sentences: list[str]) -> None:
    """Run the CLI on --jobs shards in parallel and join their JSONL in input order."""
    jobs = max(1, min(args.jobs, len(sentences)))
    size = -(-len(sentences) // jobs)
    with tempfile.TemporaryDirectory() as tmp:
        shards, processes = [], []
        for k in range(jobs):
            source, shard = Path(tmp, f"{k}.txt"), Path(tmp, f"{k}.jsonl")
            source.write_text("".join(s + "\n" for s in sentences[k * size : (k + 1) * size]), "utf-8")
            command = [args.cli, "--grammar", args.grammar, "--json", "--input", str(source), "--output", str(shard)]
            if args.model:
                command += ["--model", args.model]
            processes.append(subprocess.Popen(command))
            shards.append(shard)
        if any(process.wait() for process in processes):
            sys.exit(f"{benchmark}: night-heron failed")
        with open(OUTPUTS / f"night-heron.{benchmark}.jsonl", "w", encoding="utf-8") as out:
            for shard in shards:
                out.write(shard.read_text("utf-8"))


# Baselines


def load_zyphra() -> Callable[[str], str]:
    import zyphra_textnorm

    normalizer = zyphra_textnorm.Normalizer()
    return lambda text: normalizer.normalize(text, "en")


def load_nemo() -> Callable[[str], str]:
    from nemo_text_processing.text_normalization.normalize import Normalizer

    return Normalizer(input_case="cased", lang="en").normalize


def load_wetext() -> Callable[[str], str]:
    from wetext import Normalizer

    return Normalizer(lang="en", operator="tn").normalize


class Baseline(NamedTuple):
    package: str  # as pinned in requirements-baselines.txt
    load: Callable[[], Callable[[str], str]]  # returns its default English normalizer


BASELINES = {
    "zyphra": Baseline("zyphra-textnorm", load_zyphra),
    "nemo": Baseline("nemo_text_processing", load_nemo),
    "wetext": Baseline("wetext", load_wetext),
}


def check_baseline_version(system: str) -> None:
    """Stop unless the installed package is the version pinned in requirements-baselines.txt."""
    package = BASELINES[system].package
    lines = (HERE / "requirements-baselines.txt").read_text().splitlines()
    pinned = dict(line.split("==") for line in lines if "==" in line)[package]
    try:
        installed = metadata.version(package)
    except metadata.PackageNotFoundError:
        sys.exit(f"{package} is not installed: pip install {package}=={pinned}")
    if installed != pinned:
        sys.exit(f"{package} {installed} is installed; the README's table uses {pinned}")


def start_baseline_worker(system: str) -> None:
    """Load the baseline's normalizer once per worker process."""
    global normalize
    normalize = BASELINES[system].load()


def normalize_sentence(text: str) -> str:
    """One output line; an exception is written as a marker that scores as wrong."""
    try:
        return inputs.collapse_whitespace(normalize(text))
    except Exception as error:
        return f"\x00ERROR {type(error).__name__}"


def run_baseline(args: argparse.Namespace, benchmark: str, sentences: list[str]) -> None:
    """Normalize every sentence in --jobs worker processes and write one line per sentence."""
    with multiprocessing.get_context("fork").Pool(args.jobs, start_baseline_worker, (args.system,)) as pool:
        outputs = pool.map(normalize_sentence, sentences, chunksize=256)
    (OUTPUTS / f"{args.system}.{benchmark}.txt").write_text("".join(line + "\n" for line in outputs), "utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("system", choices=["night-heron", *BASELINES])
    parser.add_argument("--cli", default="night-heron", help="the night-heron binary")
    parser.add_argument("--grammar", default="en", help="the unpacked English grammar")
    parser.add_argument("--model", help="the unpacked English scorer")
    parser.add_argument("--jobs", type=int, default=1, help="parallel processes")
    parser.add_argument(
        "--benchmarks", nargs="+", choices=list(inputs.PATHS), help="benchmarks to run (default: every fetched one)"
    )
    args = parser.parse_args()

    benchmarks = [b for b in inputs.fetched_benchmarks() if not args.benchmarks or b in args.benchmarks]
    if args.system != "night-heron":
        check_baseline_version(args.system)
    OUTPUTS.mkdir(exist_ok=True)
    for benchmark in benchmarks:
        sentences = [sentence for sentence, _ in inputs.LOADERS[benchmark]()]
        print(f"{args.system}: {benchmark} ({len(sentences):,} sentences)", flush=True)
        if args.system == "night-heron":
            run_night_heron(args, benchmark, sentences)
        else:
            run_baseline(args, benchmark, sentences)


if __name__ == "__main__":
    main()
