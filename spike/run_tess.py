"""Tesseract baselines. Usage: run_tess.py <testset dir> <out prefix>"""

import json
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).parent
MODELS = {
    "tess-bod-std": ("/opt/homebrew/share/tessdata", "bod"),
    "tess-bod-best": (str(HERE / "tessdata_best"), "bod"),
    "tess-bdrc-uchen": (str(HERE / "tessdata_bdrc"), "bod_uchen"),
}


def main() -> None:
    src, prefix = HERE / sys.argv[1], sys.argv[2]
    images = sorted(src.glob("*.png"))
    for name, (tessdata, lang) in MODELS.items():
        pages = {}
        for path in images:
            t = time.perf_counter()
            out = subprocess.run(["tesseract", str(path), "stdout", "--tessdata-dir", tessdata, "-l", lang, "--psm", "6"],
                                 capture_output=True, text=True, check=True).stdout
            pages[path.stem] = {"s": round(time.perf_counter() - t, 2), "new_tokens": None, "text": out.strip()}
        (HERE / f"{prefix}_{name}.json").write_text(json.dumps({"engine": name, "load_s": 0, "pages": pages}, ensure_ascii=False, indent=1))
        print(name, f"{sum(p['s'] for p in pages.values()) / len(pages):.2f}s/img")


if __name__ == "__main__":
    main()
