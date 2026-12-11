#!/usr/bin/env python3
"""Render the app icon and the three tray template icons from the Tibetan letter A.

Usage: python3 scripts/make-icons.py [--font PATH]
Needs Pillow and an OFL Tibetan font (default: Jomolhari in ~/Library/Fonts). Writes
src-tauri/icons/app-icon.png (1024 px; run `npx tauri icon src-tauri/icons/app-icon.png` afterwards)
and tray-stopped.png, tray-busy.png, tray-ready.png (44 px, black on transparent: macOS template images).
"""
import argparse
import os
import sys

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

GLYPH = "ཨ"  # Tibetan letter A
OUT = os.path.join(os.path.dirname(__file__), "..", "src-tauri", "icons")
DEFAULT_FONT = os.path.expanduser("~/Library/Fonts/Jomolhari-Regular.ttf")


def fit_font(path, box, text=GLYPH):
    """Largest font size whose glyph fits in `box` x `box`."""
    size = box
    while size > 8:
        font = ImageFont.truetype(path, size)
        l, t, r, b = font.getbbox(text)
        if r - l <= box and b - t <= box:
            return font
        size -= 2
    return ImageFont.truetype(path, 8)


def draw_glyph(img, font, fill, center, stroke=0, stroke_fill=None):
    d = ImageDraw.Draw(img)
    l, t, r, b = font.getbbox(GLYPH)
    x = center[0] - (l + r) / 2
    y = center[1] - (t + b) / 2
    d.text((x, y), GLYPH, font=font, fill=fill, stroke_width=stroke, stroke_fill=stroke_fill)


def app_icon(path):
    size = 1024
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((60, 60, size - 60, size - 60), radius=210, fill=(122, 28, 28, 255))
    font = fit_font(path, 620)
    draw_glyph(img, font, (250, 240, 220, 255), (size / 2, size / 2))
    return img


def glyph_mask(font, size, stroke=0):
    mask = Image.new("L", (size, size), 0)
    draw_glyph(mask, font, 255, (size / 2, size / 2), stroke=stroke, stroke_fill=255)
    return mask


def tray_icons(path):
    size, scale = 44, 8
    big = size * scale
    font = fit_font(path, 36 * scale)
    solid = glyph_mask(font, big, stroke=scale // 2)
    # stopped: only the outline of the (slightly fattened) glyph, drawn with a 1 px line at 44 px
    eroded = solid.filter(ImageFilter.MinFilter(scale + 1))
    outline = ImageChops.subtract(solid, eroded)
    # busy: the glyph with a dot at the lower right
    busy = solid.copy()
    ImageDraw.Draw(busy).ellipse((32 * scale, 32 * scale, 42 * scale, 42 * scale), fill=255)
    out = {"tray-stopped": outline, "tray-ready": solid, "tray-busy": busy}
    return {k: mask_to_rgba(v.resize((size, size), Image.LANCZOS)) for k, v in out.items()}


def mask_to_rgba(mask):
    img = Image.new("RGBA", mask.size, (0, 0, 0, 0))
    img.putalpha(mask)
    return img


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--font", default=DEFAULT_FONT)
    args = ap.parse_args()
    if not os.path.exists(args.font):
        sys.exit(f"font not found: {args.font}")
    os.makedirs(OUT, exist_ok=True)
    app_icon(args.font).save(os.path.join(OUT, "app-icon.png"))
    for name, img in tray_icons(args.font).items():
        img.save(os.path.join(OUT, name + ".png"))


if __name__ == "__main__":
    main()
