"""Score every engine on the digital set (testset2 + testset2b). Writes score2.json and prints tables."""

import json
import statistics
import sys
import unicodedata
from pathlib import Path

HERE = Path(__file__).parent
UMED = {"monlam-dutsa1", "monlam-dutsa2", "monlam-paytsik", "monlam-tikrang", "monlam-tiktong", "monlam-chouk",
        "monlam-choukmatik", "sambhota-yigchung"}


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
    return {"prose1": "prose", "prose3": "prose", "mantra3": "mantra", "tinted-mantra": "mantra"}.get(v, v)


def load_engine(stem_glob: str) -> dict:
    pages = {}
    meta = {}
    for f in sorted(HERE.glob(stem_glob)):
        d = json.loads(f.read_text())
        pages.update(d["pages"])
        meta.setdefault("load_s", d.get("load_s"))
        meta.setdefault("peak_rss_gb", d.get("peak_rss_gb"))
    return {"pages": pages, **meta}


def main() -> None:
    truth = json.loads((HERE / "testset2/truth.json").read_text())
    engines = {}
    prefix = sys.argv[1] if len(sys.argv) > 1 else "out2"
    for f in sorted(HERE.glob(f"{prefix}_*.json")):
        name = f.stem[len(prefix) + 1:]
        if name.startswith("bdrc_"):
            name_glob = name
        else:
            name_glob = name
        engines[name] = load_engine(f"{prefix}*_{name_glob}.json")
    summary = {}
    for name, e in engines.items():
        rows = {k: cer(p["text"], truth[k]) for k, p in e["pages"].items() if k in truth}
        if not rows:
            continue
        by_cat: dict[str, list[float]] = {}
        by_font: dict[str, list[float]] = {}
        for k, c in rows.items():
            by_cat.setdefault(category(k), []).append(c)
            font = k.split("__")[0]
            by_font.setdefault(font, []).append(c)
            by_cat.setdefault("umed" if font in UMED else "uchen", []).append(c) if category(k) in ("prose", "mantra") else None
        core = [c for k, c in rows.items() if category(k) not in ("dark-inverted", "random3", "random3-retina2x")]
        times = [p["s"] for k, p in e["pages"].items() if k in truth]
        summary[name] = {
            "n": len(rows),
            "cer_core": statistics.mean(core),
            "median_core": statistics.median(core),
            "perfect_core": sum(c == 0 for c in core) / len(core),
            "under2_core": sum(c < 0.02 for c in core) / len(core),
            "by_cat": {k: statistics.mean(v) for k, v in by_cat.items()},
            "by_font": {k: statistics.mean(v) for k, v in by_font.items()},
            "s_mean": statistics.mean(times),
            "s_median": statistics.median(times),
            "load_s": e.get("load_s"),
            "peak_rss_gb": e.get("peak_rss_gb"),
            "per_image": rows,
        }
    (HERE / f"score_{prefix}.json").write_text(json.dumps(summary, ensure_ascii=False, indent=1))
    cats = ["prose", "mantra", "uchen", "umed", "retina2x", "small15px", "dark", "random3", "random3-retina2x"]
    print(f"{'engine':28} {'n':>3} {'CER':>6} {'med':>6} {'perf':>5} {'<2%':>5} " + " ".join(f"{c[:9]:>9}" for c in cats) + f" {'s/img':>6}")
    for name, s in sorted(summary.items(), key=lambda kv: kv[1]["cer_core"]):
        print(f"{name:28} {s['n']:3} {s['cer_core']:6.3f} {s['median_core']:6.3f} {s['perfect_core']:5.0%} {s['under2_core']:5.0%} "
              + " ".join(f"{s['by_cat'].get(c, float('nan')):9.3f}" for c in cats) + f" {s['s_mean']:6.2f}")


if __name__ == "__main__":
    main()
