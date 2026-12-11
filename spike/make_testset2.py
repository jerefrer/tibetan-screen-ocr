"""Test set 2: digital text. Every font family x (prose 1 line, prose 3 lines, mantras),
plus screen variants (dark mode, retina 2x, small text, tinted page) on representative fonts.
A line is used with a font only if HarfBuzz shapes it without .notdef or dotted circles."""

import json
import random
import re
from pathlib import Path

import uharfbuzz as hb
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).parent
OUT = HERE / "testset2"
OUT.mkdir(exist_ok=True)
BENCH = Path("/Users/jeremy/Documents/Programming/ocr-web-app/bench/corpus")
LIB = Path.home() / "Library/Fonts"
SUP = Path("/System/Library/Fonts/Supplemental")

# name -> (path, ttc index, style)
FONTS = {
    "jomolhari": (LIB / "Jomolhari-Regular.ttf", 0, "uchen"),
    "tmu": (LIB / "TibetanMachineUnicode1.0.ttf", 0, "uchen"),
    "tmu-alpha": (LIB / "TibetanMachineUniAlpha.ttf", 0, "uchen"),
    "ddc-uchen": (LIB / "DDC_Uchen-webfont.ttf", 0, "uchen"),
    "monlam-ouchan1": (LIB / "Monlam_Uni_OuChan1.ttf", 0, "uchen"),
    "monlam-ouchan2": (LIB / "Monlam_Uni_OuChan2.ttf", 0, "uchen"),
    "monlam-ouchan3": (LIB / "Monlam_Uni_OuChan3.ttf", 0, "uchen"),
    "monlam-ouchan4": (LIB / "Monlam_Uni_OuChan4.ttf", 0, "uchen"),
    "monlam-ouchan5": (LIB / "Monlam_Uni_OuChan5.ttf", 0, "uchen"),
    "monlam-sans": (LIB / "Monlam_Uni_Sans_Serif.ttf", 0, "uchen"),
    "chogyal": (LIB / "TibetanChogyalUnicode-260726.ttf", 0, "uchen"),
    "youtso": (LIB / "TibetanUnicode.ttf", 0, "uchen"),
    "tib-us": (LIB / "tibusrfa2.ttf", 0, "uchen"),
    "uchen05": (LIB / "UChen.ttf", 0, "uchen"),
    "sambhota-yigchung": (LIB / "TibetanSambhotaYigchung.ttf", 0, "uchen"),
    "yagpo": (LIB / "YagpoTibetanUni-x3jnj.ttf", 0, "uchen"),
    "yagpo-sambhota": (LIB / "YagpoTibetanSambhotaUni-3zmZX.ttf", 0, "uchen"),
    "kailasa": (SUP / "Kailasa.ttc", 0, "uchen"),
    "kokonor": (SUP / "Kokonor.ttf", 0, "uchen"),
    "arial-unicode": (SUP / "Arial Unicode.ttf", 0, "uchen"),
    "monlam-dutsa1": (LIB / "Monlam_Uni_Dutsa1.ttf", 0, "umed"),
    "monlam-dutsa2": (LIB / "Monlam_Uni_Dutsa2.ttf", 0, "umed"),
    "monlam-paytsik": (LIB / "Monlam_Uni_PayTsik.ttf", 0, "umed"),
    "monlam-tikrang": (LIB / "Monlam_Uni_Tikrang.ttf", 0, "umed"),
    "monlam-tiktong": (LIB / "Monlam_Uni_TikTong.ttf", 0, "umed"),
    "monlam-chouk": (LIB / "Monlam_Uni_Chouk.ttf", 0, "umed"),
    "monlam-choukmatik": (LIB / "Monlam_Uni_ChoukMatik.ttf", 0, "umed"),
}

MANTRAS = [
    "ཨོཾ་བཛྲ་སཏྭ་ས་མ་ཡ། མ་ནུ་པཱ་ལ་ཡ། བཛྲ་སཏྭ་ཏྭེ་ནོ་པ་ཏིཥྛ། དྲྀ་ཌྷོ་མེ་བྷ་ཝ།",
    "སུ་ཏོ་ཥྱོ་མེ་བྷ་ཝ། སུ་པོ་ཥྱོ་མེ་བྷ་ཝ། ཨ་ནུ་རཀྟོ་མེ་བྷ་ཝ། སརྦ་སིདྡྷིཾ་མེ་པྲ་ཡཙྪ།",
    "སརྦ་ཀརྨ་སུ་ཙ་མེ། ཙིཏྟཾ་ཤྲེ་ཡཿཀུ་རུ་ཧཱུྃ། ཧ་ཧ་ཧ་ཧ་ཧོཿ བྷ་ག་ཝཱན། སརྦ་ཏ་ཐཱ་ག་ཏ།",
    "བཛྲ་མཱ་མེ་མུཉྩ། བཛྲཱི་བྷ་ཝ། མ་ཧཱ་ས་མ་ཡ་སཏྭ་ཨཱཿ ཨོཾ་ཨཱཿཧཱུྃ་བཛྲ་གུ་རུ་པདྨ་སིདྡྷི་ཧཱུྃ།",
    "ཡེ་དྷརྨཱ་ཧེ་ཏུ་པྲ་བྷ་ཝཱ་ཧེ་ཏུན྄་ཏེ་ཥཱན྄་ཏ་ཐཱ་ག་ཏོ་ཧྱ་ཝ་དཏ྄།",
    "ཏེ་ཥཱཉྩ་ཡོ་ནི་རོ་དྷ་ཨེ་ཝཾ་ཝཱ་དཱི་མ་ཧཱ་ཤྲ་མ་ཎཿསྭཱ་ཧཱ།",
    "ཏདྱ་ཐཱ། ཨོཾ་བྷཻ་ཥ་ཛྱེ་བྷཻ་ཥ་ཛྱེ་མ་ཧཱ་བྷཻ་ཥ་ཛྱེ་རཱ་ཛ་ས་མུད྄་ག་ཏེ་སྭཱ་ཧཱ།",
    "ཨོཾ་ན་མོ་བྷ་ག་ཝ་ཏེ་སརྦ་ཏྲཻ་ལོ་ཀྱ་པྲ་ཏི་བི་ཤིཥྚཱ་ཡ། བུདྡྷཱ་ཡ་ཏེ་ན་མཿ",
    "ཨོཾ་བྷྲཱུྃ་བྷྲཱུྃ་བྷྲཱུྃ། ཤོ་དྷ་ཡ་ཤོ་དྷ་ཡ། བི་ཤོ་དྷ་ཡ། ཨ་ས་མ་ས་མནྟ་ཨ་བ་བྷཱ་ས་སྥ་ར་ཎ་ག་ཏི།",
    "ག་ག་ན་སྭཱ་བྷཱ་ཝ་བི་ཤུདྡྷེ། ཨུཥྞཱི་ཥ་བི་ཛ་ཡ་བི་ཤུདྡྷེ། སཧསྲ་རཤྨི་སཉྩོ་དི་ཏེ།",
    "ཏདྱཐཱ། ཨོཾ་ག་ཏེ་ག་ཏེ་པཱ་ར་ག་ཏེ་པཱ་ར་སཾ་ག་ཏེ་བོ་དྷི་སྭཱ་ཧཱ། ཨོཾ་ཏཱ་རེ་ཏུཏྟཱ་རེ་ཏུ་རེ་སྭཱ་ཧཱ།",
    "ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ། ཨོཾ་ཨ་ར་པ་ཙ་ན་དྷཱིཿ ཧྐྵྨླྰྻཱྃ། ཨོཾ་ཀྵྀཾ་ཧཱུྃ། ཛྙཱ་ན་ཌཱ་ཀི་ནཱི་ཀྐྐ་ཤྭ་ཀྵུྃ།",
    "ན་མཿསམནྟ་བུདྡྷཱ་ནཱཾ། ཨོཾ་ཝཱ་གཱི་ཤྭ་རི་མུཾ། ཨོཾ་ཧྲཱིཿཥྚི་ཝི་ཀྲྀ་ཏཱ་ན་ན་ཧཱུྃ་ཕཊ྄།",
]


def prose_lines() -> list[str]:
    files = ["ume-12", "w3kg-p095", "pecha-738"]
    text = " ".join((BENCH / d / "ocr.txt").read_text().replace("\n", " ") for d in files)
    words = re.split(r"(?<=[་།])", text)
    lines, cur = [], ""
    for w in words:
        cur += w
        if len(cur) >= 42 and w.endswith(("་", "།", "། ")):
            lines.append(re.sub(r"\s+", " ", cur).strip())
            cur = ""
    return [line for line in lines if line and "�" not in line]


class Shaper:
    def __init__(self, path: Path, index: int) -> None:
        blob = hb.Blob.from_file_path(str(path))
        self.font = hb.Font(hb.Face(blob, index))
        self.dotted = self.font.get_nominal_glyph(0x25CC)

    def ok(self, text: str) -> bool:
        buf = hb.Buffer()
        buf.add_str(text)
        buf.guess_segment_properties()
        hb.shape(self.font, buf)
        gids = [g.codepoint for g in buf.glyph_infos]
        return 0 not in gids and (self.dotted is None or self.dotted not in gids)


def render(lines, font_spec, size, name, truth, *, fg="black", bg="white", scale=1):
    path, index, _ = font_spec
    font = ImageFont.truetype(str(path), size * scale, index=index, layout_engine=ImageFont.Layout.RAQM)
    pad = int(size * scale * 0.5)
    line_h = int(size * scale * 1.9)
    width = max(int(font.getlength(line)) for line in lines) + 2 * pad
    img = Image.new("RGB", (width, line_h * len(lines) + 2 * pad), bg)
    draw = ImageDraw.Draw(img)
    for i, line in enumerate(lines):
        draw.text((pad, pad + i * line_h), line, font=font, fill=fg)
    img.save(OUT / f"{name}.png")
    truth[name] = "\n".join(lines)


def main() -> None:
    rng = random.Random(7)
    prose = prose_lines()
    rng.shuffle(prose)
    truth: dict[str, str] = {}
    skipped: dict[str, int] = {}
    p = 0  # prose cursor: every image gets fresh lines

    def take(shaper: Shaper, pool: list[str], n: int, start: int) -> tuple[list[str], int]:
        got, i = [], start
        while len(got) < n:
            line = pool[i % len(pool)]
            i += 1
            if shaper.ok(line):
                got.append(line)
            else:
                skipped[line[:12]] = skipped.get(line[:12], 0) + 1
        return got, i

    m = 0
    for name, spec in FONTS.items():
        sh = Shaper(spec[0], spec[1])
        lines, p = take(sh, prose, 1, p)
        render(lines, spec, 32, f"{name}__prose1", truth)
        lines, p = take(sh, prose, 3, p)
        render(lines, spec, 24, f"{name}__prose3", truth)
        lines, m = take(sh, MANTRAS, 3, m)
        render(lines, spec, 26, f"{name}__mantra3", truth)

    for name in ["jomolhari", "tmu", "monlam-ouchan2", "chogyal", "kailasa", "monlam-dutsa1"]:
        spec, sh = FONTS[name], Shaper(FONTS[name][0], FONTS[name][1])
        lines, p = take(sh, prose, 3, p)
        render(lines, spec, 22, f"{name}__dark", truth, fg="#e6e6e6", bg="#1e1e1e")
        lines, p = take(sh, prose, 3, p)
        render(lines, spec, 22, f"{name}__retina2x", truth, scale=2)
        lines, p = take(sh, prose, 4, p)
        render(lines, spec, 15, f"{name}__small15px", truth)
        lines, m = take(sh, MANTRAS, 2, m)
        render(lines, spec, 22, f"{name}__tinted-mantra", truth, fg="#3b2f2a", bg="#f4ecd8")

    (OUT / "truth.json").write_text(json.dumps(truth, ensure_ascii=False, indent=1))
    print(len(truth), "images; lines skipped for unshapeable stacks:", sum(skipped.values()))


if __name__ == "__main__":
    main()
