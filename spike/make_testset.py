"""Build the spike test set: rendered screen-like crops (with exact truth) + real scan crops."""

import json
import re
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

OUT = Path(__file__).parent / "testset"
OUT.mkdir(exist_ok=True)
BENCH = Path("/Users/jeremy/Documents/Programming/ocr-web-app/bench/corpus")
FONTS = {
    "jomolhari": "/Users/jeremy/Library/Fonts/Jomolhari-Regular.ttf",
    "monlam": "/Users/jeremy/Library/Fonts/Monlam_Uni_OuChan2.ttf",
    "tmu": "/Users/jeremy/Library/Fonts/TibetanMachineUnicode1.0.ttf",
    "ddc": "/Users/jeremy/Library/Fonts/DDC_Uchen-webfont.ttf",
    "kailasa": "/System/Library/Fonts/Supplemental/Kailasa.ttc",
}


def source_lines() -> list[str]:
    """Real Tibetan text from the bench OCR outputs, split into ~40-60 char phrases."""
    text = " ".join((BENCH / d / "ocr.txt").read_text().replace("\n", "") for d in ["ume-12", "w3kg-p095", "pecha-738"])
    words = re.split(r"(?<=[་།])", text)
    lines, cur = [], ""
    for w in words:
        cur += w
        if len(cur) >= 45 and w.endswith(("་", "། ", "།")):
            lines.append(cur.strip())
            cur = ""
    return [line for line in lines if line]


def render(lines: list[str], font_path: str, size: int, name: str, truth: dict) -> None:
    font = ImageFont.truetype(font_path, size, layout_engine=ImageFont.Layout.RAQM)
    pad = size // 2
    widths = [font.getbbox(line)[2] for line in lines]
    line_h = int(size * 1.9)
    img = Image.new("RGB", (max(widths) + 2 * pad, line_h * len(lines) + 2 * pad), "white")
    draw = ImageDraw.Draw(img)
    for i, line in enumerate(lines):
        draw.text((pad, pad + i * line_h), line, font=font, fill="black")
    img.save(OUT / f"{name}.png")
    truth[name] = "\n".join(lines)


def main() -> None:
    src = source_lines()
    truth: dict[str, str] = {}
    cases = [
        ("jomolhari", 28, 1), ("jomolhari", 24, 3), ("jomolhari", 22, 6),
        ("monlam", 30, 1), ("monlam", 26, 3),
        ("tmu", 26, 2), ("tmu", 20, 4),
        ("ddc", 28, 3),
        ("kailasa", 24, 2), ("kailasa", 18, 5),
    ]
    k = 0
    for font, size, n in cases:
        render(src[k : k + n], FONTS[font], size, f"r_{font}_{size}px_{n}l", truth)
        k += n
    (OUT / "truth.json").write_text(json.dumps(truth, ensure_ascii=False, indent=1))
    # Real scans: a left portion (all lines) and a middle strip of each bench pecha page.
    for d, f in [("pecha-738", "page.png"), ("ume-12", "page.png"), ("w3kg-p095", "page.png"), ("zungchen-f1", "page.jpg")]:
        im = Image.open(BENCH / d / f).convert("RGB")
        w, h = im.size
        im.crop((int(w * 0.10), 0, int(w * 0.45), h)).save(OUT / f"s_{d}_left.png")
        im.crop((int(w * 0.30), int(h * 0.30), int(w * 0.80), int(h * 0.62))).save(OUT / f"s_{d}_strip.png")
    print(len(truth), "rendered,", len(list(OUT.glob("s_*.png"))), "scan crops")


if __name__ == "__main__":
    main()
