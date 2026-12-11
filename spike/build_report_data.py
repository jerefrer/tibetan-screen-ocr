"""Collect every figure the report shows into report_data.json (and inline example images)."""

import base64
import difflib
import html
import json
import statistics
import unicodedata
from pathlib import Path

HERE = Path(__file__).parent
raw = json.loads((HERE / "score_out2.json").read_text())
prep = json.loads((HERE / "score_out3.json").read_text())
truth = json.loads((HERE / "testset2/truth.json").read_text())

ENGINES = [
    ("llama_Q4_K_M_seq_ngl99_mmf16", "Yigdzin · llama.cpp Q4", "yig"),
    ("llama_Q8_0_seq_ngl99_mmf16", "Yigdzin · llama.cpp Q8", "yig"),
    ("hf_mps", "Yigdzin · transformers (reference)", "yig"),
    ("llama_Q8_0_grid_ngl99_mmf16", "Yigdzin · llama.cpp Q8, unpatched", "yig2"),
    ("tess-bod-best", "Tesseract · bod (best)", "tess"),
    ("tess-bod-std", "Tesseract · bod (standard)", "tess"),
    ("tess-bdrc-uchen", "Tesseract · BDRC bod_uchen", "tess"),
    ("bdrc_Modern", "BDRC OCR app · Modern", "old"),
    ("bdrc_Woodblock-Stacks", "BDRC OCR app · Woodblock-Stacks", "old"),
    ("bdrc_Woodblock", "BDRC OCR app · Woodblock", "old"),
    ("bdrc_Ume_Druma", "BDRC OCR app · Ume_Druma", "old"),
    ("bdrc_Ume_Petsuk", "BDRC OCR app · Ume_Petsuk", "old"),
]
CATS = ["prose", "mantra", "uchen", "umed", "small15px", "dark", "retina2x", "random3"]


def r3(x):
    return None if x is None else round(x, 4)


engines = []
for key, label, group in ENGINES:
    p = prep[key]
    r = raw.get(key.replace("Q4_K_M", "Q8_0") if False else key)
    engines.append({
        "key": key, "label": label, "group": group,
        "prep": r3(p["cer_core"]), "raw": r3(r["cer_core"]) if r else None,
        "median": r3(p["median_core"]), "perfect": r3(p["perfect_core"]), "under2": r3(p["under2_core"]),
        "cats": {c: r3(p["by_cat"].get(c)) for c in CATS},
        "s": round(p["s_mean"], 2),
    })

fonts = sorted({k.split("__")[0] for k in truth if not k.split("__")[1].startswith("random")})
UMED = {"monlam-dutsa1", "monlam-dutsa2", "monlam-paytsik", "monlam-tikrang", "monlam-tiktong", "monlam-chouk",
        "monlam-choukmatik", "sambhota-yigchung"}
font_rows = []
for f in fonts:
    row = {"font": f, "script": "dbu med" if f in UMED else "dbu can"}
    for key in ["llama_Q4_K_M_seq_ngl99_mmf16", "tess-bod-best", "bdrc_Modern"]:
        vals = [c for k, c in prep[key]["per_image"].items() if k.startswith(f + "__") and "random" not in k and "dark-inverted" not in k]
        row[key] = r3(statistics.mean(vals)) if vals else None
    font_rows.append(row)
font_rows = [r for r in font_rows if r["llama_Q4_K_M_seq_ngl99_mmf16"] is not None]
font_rows.sort(key=lambda r: r["llama_Q4_K_M_seq_ngl99_mmf16"])


def norm(s):
    return unicodedata.normalize("NFD", s).replace("༌", "་")


def marked(hyp: str, ref: str) -> str:
    """HTML of hyp with characters that differ from ref wrapped in <mark>; deletions as a caret."""
    a, b = norm(ref), norm(hyp)
    out = []
    for op, i1, i2, j1, j2 in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes():
        seg = html.escape(b[j1:j2]).replace("\n", "<br>")
        if op == "equal":
            out.append(seg)
        elif op in ("replace", "insert"):
            out.append(f"<mark>{seg}</mark>")
        else:
            out.append('<mark class="del">‸</mark>')
    return unicodedata.normalize("NFC", "".join(out))


EXAMPLES = [
    ("monlam-ouchan2__mantra3", "Mantras with Sanskrit stacks, Monlam OuChan2, 26 px"),
    ("monlam-dutsa1__prose3", "dbu med prose, Monlam Dutsa1, 24 px"),
    ("tmu__small15px", "Small screen text, Tibetan Machine Uni, 15 px"),
    ("chogyal__dark", "Dark mode, Chogyal, 22 px"),
]
pages = {key: {} for key in ["llama_Q4_K_M_seq_ngl99_mmf16", "tess-bod-best", "bdrc_Modern"]}
for key in pages:
    for f in HERE.glob(f"out3*_{key}.json"):
        pages[key].update(json.loads(f.read_text())["pages"])
examples = []
for stem, caption in EXAMPLES:
    img = HERE / "testset2" / f"{stem}.png"
    ex = {"caption": caption, "img": "data:image/png;base64," + base64.b64encode(img.read_bytes()).decode(),
          "truth": html.escape(truth[stem]).replace("\n", "<br>"), "outs": []}
    for key, label in [("llama_Q4_K_M_seq_ngl99_mmf16", "Yigdzin Q4"), ("tess-bod-best", "Tesseract best"), ("bdrc_Modern", "BDRC Modern")]:
        hyp = pages[key][stem]["text"]
        ex["outs"].append({"label": label, "cer": r3(prep[key]["per_image"][stem]), "html": marked(hyp, truth[stem]) or "<i>(nothing)</i>"})
    examples.append(ex)

data = {"engines": engines, "cats": CATS, "fonts": font_rows, "examples": examples,
        "n_images": len(prep["hf_mps"]["per_image"]), "n_fonts": len(font_rows)}
(HERE / "report_data.json").write_text(json.dumps(data, ensure_ascii=False))
print(len(engines), "engines,", len(font_rows), "fonts,", len(examples), "examples;", (HERE / "report_data.json").stat().st_size // 1024, "KB")
for e in engines:
    print(f"{e['label']:40} raw={e['raw']} prep={e['prep']} s={e['s']}")
