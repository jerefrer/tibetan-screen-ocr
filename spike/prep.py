"""Capture preprocessing candidate for the app: invert dark captures, then upscale so text lines
reach a target height. Usage as a script: prep.py <src dir>... <dst dir>  (writes prep_info.json)."""

import json
import statistics
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageOps

TARGET_LINE_PX = 40  # median inked-band height aimed for (2x captures measure 36-49)
MIN_HEIGHT_PX = 180  # short strips (one line) duplicate their text below this height
MAX_SCALE = 4.0


def line_heights(gray: np.ndarray) -> list[int]:
    ink = gray < 128
    rows = ink.sum(axis=1) > max(2, 0.01 * gray.shape[1])
    runs, start, gap = [], None, 0
    for y, on in enumerate(rows):
        if on:
            if start is None:
                start = y
            gap = 0
        elif start is not None:
            gap += 1
            if gap > 2:
                runs.append(y - gap - start + 1)
                start, gap = None, 0
    if start is not None:
        runs.append(len(rows) - gap - start)
    runs = [h for h in runs if h >= 3]
    return [h for h in runs if h >= 0.4 * max(runs)] if runs else []


def prepare(img: Image.Image) -> tuple[Image.Image, dict]:
    img = img.convert("RGB")
    gray = np.asarray(img.convert("L"))
    inverted = gray.mean() < 128
    if inverted:
        img = ImageOps.invert(img)
        gray = 255 - gray
    hs = line_heights(gray)
    h = statistics.median(hs) if hs else TARGET_LINE_PX
    scale = min(MAX_SCALE, max(1.0, TARGET_LINE_PX / h, MIN_HEIGHT_PX / img.height))
    if scale > 1.05:
        img = img.resize((round(img.width * scale), round(img.height * scale)), Image.LANCZOS)
    return img, {"inverted": bool(inverted), "line_px": h, "lines": len(hs), "scale": round(scale, 2)}


def main() -> None:
    *srcs, dst = (Path(a) for a in sys.argv[1:])
    dst.mkdir(exist_ok=True)
    info = {}
    for src in srcs:
        for p in sorted(src.glob("*.png")):
            out, meta = prepare(Image.open(p))
            out.save(dst / p.name)
            info[p.stem] = meta
    (dst / "prep_info.json").write_text(json.dumps(info, indent=1))
    print(len(info), "images ->", dst)


if __name__ == "__main__":
    main()
