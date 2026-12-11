"""Compare runs: CER vs truth (rendered crops) and vs the HF reference (all crops), plus timing."""

import json
import sys
from pathlib import Path

HERE = Path(__file__).parent


def lev(a: str, b: str) -> int:
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb)))
        prev = cur
    return prev[-1]


def norm(s: str) -> str:
    return "".join(s.split())  # ignore whitespace/line breaks for CER


def cer(hyp: str, ref: str) -> float:
    r = norm(ref)
    return lev(norm(hyp), r) / max(1, len(r))


def main() -> None:
    truth = json.loads((HERE / "testset/truth.json").read_text())
    ref = json.loads((HERE / "out_hf_mps.json").read_text())["pages"]
    print(f"{'run':38} {'CER/truth':>9} {'CER/HF':>7} {'same':>5} {'load':>5} {'s/img':>6} {'tok/s':>6} {'RSS':>5}")
    for f in [HERE / "out_hf_mps.json", *sorted(HERE.glob("out_llama_*.json")), *[Path(a) for a in sys.argv[1:]]]:
        if not f.exists():
            continue
        d = json.loads(f.read_text())
        pages = d["pages"]
        ct = [cer(pages[k]["text"], truth[k]) for k in truth if k in pages]
        ch = [cer(pages[k]["text"], ref[k]["text"]) for k in pages if k in ref]
        same = sum(norm(pages[k]["text"]) == norm(ref[k]["text"]) for k in pages if k in ref)
        tot_s = sum(p["s"] for p in pages.values())
        tok = sum((p["new_tokens"] or 0) for p in pages.values())
        print(f"{f.stem:38} {sum(ct) / len(ct):9.3f} {sum(ch) / len(ch):7.3f} {same:2}/{len(pages):<2} {d['load_s']:5.1f} {tot_s / len(pages):6.2f} {tok / tot_s:6.1f} {d.get('peak_rss_gb', 0):5.2f}")


if __name__ == "__main__":
    main()
