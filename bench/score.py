"""Score the CLI's JSON report against the spike's ground truth and apply the quality gate.

Usage: python3 bench/score.py RESULTS.json [--truth spike/testset2/truth.json] [--baseline bench/baseline.json]
Exit code 0 when the gate passes, 1 when it fails. Scoring follows spike/score2.py.
"""

import argparse
import json
import statistics
import sys
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MAX_MEAN = 0.045
MAX_CAT_DELTA = 0.01
NOT_CORE = {"dark-inverted", "random3", "random3-retina2x"}
UMED = {"monlam-dutsa1", "monlam-dutsa2", "monlam-paytsik", "monlam-tikrang", "monlam-tiktong", "monlam-chouk",
        "monlam-choukmatik", "sambhota-yigchung"}
VARIANTS = {"prose1": "prose", "prose3": "prose", "mantra3": "mantra", "tinted-mantra": "mantra"}


def norm(s: str) -> str:
    s = unicodedata.normalize("NFD", s).replace("༌", "་")
    return "".join(s.split())


def lev(a: str, b: str) -> int:
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb)))
        prev = cur
    return prev[-1]


def cer(hyp: str, ref: str) -> float:
    r = norm(ref)
    return min(1.0, lev(norm(hyp), r) / max(1, len(r)))


def category(stem: str) -> str:
    v = stem.split("__")[1]
    return VARIANTS.get(v, v)


def summarize(rows: dict) -> dict:
    by_cat: dict[str, list[float]] = {}
    for stem, c in rows.items():
        cat = category(stem)
        by_cat.setdefault(cat, []).append(c)
        if cat in ("prose", "mantra"):
            by_cat.setdefault("umed" if stem.split("__")[0] in UMED else "uchen", []).append(c)
    core = [c for stem, c in rows.items() if category(stem) not in NOT_CORE]
    return {
        "cer_core": statistics.mean(core) if core else 1.0,
        "by_cat": {k: statistics.mean(v) for k, v in by_cat.items()},
    }


def gate(summary: dict, baseline: dict, max_mean: float = MAX_MEAN, max_cat_delta: float = MAX_CAT_DELTA) -> list:
    failures = []
    if summary["cer_core"] > max_mean:
        failures.append(f"mean core CER {summary['cer_core']:.1%} is above {max_mean:.1%}")
    for cat, base in sorted(baseline["by_cat"].items()):
        got = summary["by_cat"].get(cat)
        if got is None:
            failures.append(f"category {cat} has no results")
        elif got - base > max_cat_delta:
            failures.append(f"category {cat}: {got:.1%} vs spike {base:.1%} (more than {max_cat_delta:.0%} worse)")
    return failures


def rows_from_report(report: dict, truth: dict, stems: list) -> tuple:
    """CER per expected stem (a file without text scores against an empty answer) and the stems with no result."""
    texts = {f["stem"]: f.get("text") or "" for f in report["files"]}
    rows = {s: cer(texts[s], truth[s]) for s in stems if s in texts}
    return rows, [s for s in stems if s not in texts]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("results")
    ap.add_argument("--truth", default=ROOT / "spike/testset2/truth.json")
    ap.add_argument("--baseline", default=ROOT / "bench/baseline.json")
    args = ap.parse_args()
    report = json.loads(Path(args.results).read_text(encoding="utf-8"))
    truth = json.loads(Path(args.truth).read_text(encoding="utf-8"))
    baseline = json.loads(Path(args.baseline).read_text(encoding="utf-8"))

    rows, missing = rows_from_report(report, truth, baseline["stems"])
    summary = summarize(rows)
    errors = [f for f in report["files"] if f.get("error")]
    seconds = [f["seconds"] for f in report["files"] if not f.get("error")]

    print(f"images {len(rows)}/{len(baseline['stems'])}, errors {len(errors)}, "
          f"load {report.get('load_seconds', 0):.2f} s, {statistics.mean(seconds) if seconds else 0:.2f} s/image")
    print(f"mean core CER {summary['cer_core']:.2%} (spike {baseline['cer_core']:.2%}, gate {MAX_MEAN:.1%})")
    print(f"{'category':18} {'now':>7} {'spike':>7}")
    for cat in sorted(set(baseline["by_cat"]) | set(summary["by_cat"])):
        now, base = summary["by_cat"].get(cat), baseline["by_cat"].get(cat)
        fmt = lambda v: f"{v:7.2%}" if v is not None else f"{'-':>7}"  # noqa: E731
        print(f"{cat:18} {fmt(now)} {fmt(base)}")

    failures = gate(summary, baseline) + [f"no result for {s}" for s in missing]
    if failures:
        print("GATE FAIL")
        for f in failures:
            print(f"  - {f}")
        return 1
    print("GATE PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
