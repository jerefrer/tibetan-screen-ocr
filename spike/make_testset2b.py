"""Control set: random sequences of common real syllables (no memorizable text), 3 lines, 8 fonts,
rendered at 1x (24px) and 2x (48px). Appends to testset2/truth.json, images go to testset2b/."""

import gzip
import json
import random
from pathlib import Path

from make_testset2 import FONTS, Shaper, render
import make_testset2

HERE = Path(__file__).parent
FREQ = Path("/Users/jeremy/Documents/Programming/ocr-web-app/ocr_app/proofread/data/syllable_freq.tsv.gz")
FONT_PICK = ["jomolhari", "tmu", "ddc-uchen", "monlam-ouchan2", "chogyal", "youtso", "kailasa", "monlam-dutsa1"]


def main() -> None:
    make_testset2.OUT = HERE / "testset2b"
    rows = [line.split("\t") for line in gzip.open(FREQ, "rt").read().splitlines()]
    common = [s for s, f in sorted(rows, key=lambda r: -int(r[1]))[:1500] if all("ཀ" <= c <= "ྼ" for c in s)]
    rng = random.Random(11)
    truth = json.loads((HERE / "testset2/truth.json").read_text())

    def line(sh: Shaper) -> str:
        while True:
            sylls = rng.sample(common, 9)
            text = "་".join(sylls[:5]) + "། " + "་".join(sylls[5:]) + "་"
            if sh.ok(text):
                return text

    for name in FONT_PICK:
        spec = FONTS[name]
        sh = Shaper(spec[0], spec[1])
        lines = [line(sh) for _ in range(3)]
        render(lines, spec, 24, f"{name}__random3", truth)
        render(lines, spec, 24, f"{name}__random3-retina2x", truth, scale=2)
    (HERE / "testset2/truth.json").write_text(json.dumps(truth, ensure_ascii=False, indent=1))
    print("random control:", 2 * len(FONT_PICK), "images")


if __name__ == "__main__":
    main()
