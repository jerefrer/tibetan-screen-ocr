#!/usr/bin/env python3
"""Render the app icon and the tray template icons: the Tibetan letter A inside four capture corners.

Usage: python3 scripts/make-icons.py [--font PATH]
Needs Pillow and an OFL Tibetan font (default: Jomolhari in ~/Library/Fonts). Writes
src-tauri/icons/app-icon.png (1024 px, white on a saffron squircle; run
`npx tauri icon src-tauri/icons/app-icon.png` afterwards) and the 44 px tray templates (black on
transparent, macOS recolours them): tray-stopped.png (all at 45%), tray-ready.png (solid), and
tray-busy-a.png / tray-busy-b.png, the two frames the tray alternates while the engine loads or reads
(solid letter, corners solid then faded).
"""
import argparse
import os
import sys

from PIL import Image, ImageDraw, ImageFont

GLYPH = "ཨ"  # Tibetan letter A
OUT = os.path.join(os.path.dirname(__file__), "..", "src-tauri", "icons")
DEFAULT_FONT = os.path.expanduser("~/Library/Fonts/Jomolhari-Regular.ttf")
SAFFRON_TOP, SAFFRON_BOTTOM = (240, 176, 66), (214, 112, 30)
FOREGROUND = (255, 250, 240)


def glyph_mask(font_path, canvas, box, center, stroke=0):
    """The glyph scaled so its ink fits `box` px, centred on its ink bounds (not the font's box)."""
    font = ImageFont.truetype(font_path, box * 2)
    tmp = Image.new("L", (box * 4, box * 4), 0)
    ImageDraw.Draw(tmp).text((box, box), GLYPH, font=font, fill=255, stroke_width=stroke, stroke_fill=255)
    ink = tmp.crop(tmp.getbbox())
    k = box / max(ink.size)
    ink = ink.resize((max(1, round(ink.width * k)), max(1, round(ink.height * k))), Image.LANCZOS)
    mask = Image.new("L", (canvas, canvas), 0)
    mask.paste(ink, (round(center[0] - ink.width / 2), round(center[1] - ink.height / 2)))
    return mask


def corners_mask(canvas, inset, length, width):
    """Four L-shaped corners whose arms are solid bars meeting at a square outer corner."""
    mask = Image.new("L", (canvas, canvas), 0)
    d = ImageDraw.Draw(mask)
    lo, hi = inset, canvas - inset  # outer edges of the frame
    for x_outer, x_dir in ((lo, 1), (hi, -1)):
        for y_outer, y_dir in ((lo, 1), (hi, -1)):
            xs = sorted((x_outer, x_outer + x_dir * length))
            ys = sorted((y_outer, y_outer + y_dir * width))
            d.rectangle((xs[0], ys[0], xs[1] - 1, ys[1] - 1), fill=255)  # horizontal arm
            xs = sorted((x_outer, x_outer + x_dir * width))
            ys = sorted((y_outer, y_outer + y_dir * length))
            d.rectangle((xs[0], ys[0], xs[1] - 1, ys[1] - 1), fill=255)  # vertical arm
    return mask


def scaled(mask, factor):
    return mask.point(lambda v: round(v * factor))


def app_icon(font_path):
    size = 1024
    background = Image.new("RGBA", (size, size))
    d = ImageDraw.Draw(background)
    for y in range(size):
        k = y / (size - 1)
        color = tuple(round(SAFFRON_TOP[i] * (1 - k) + SAFFRON_BOTTOM[i] * k) for i in range(3))
        d.line((0, y, size, y), fill=color + (255,))
    squircle = Image.new("L", (size, size), 0)
    ImageDraw.Draw(squircle).rounded_rectangle((100, 100, size - 100, size - 100), radius=185, fill=255)
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    img.paste(background, (0, 0), squircle)
    fg = corners_mask(size, 212, 140, 38)
    fg.paste(255, (0, 0), glyph_mask(font_path, size, 400, (size / 2, size / 2), stroke=6))
    img.paste(Image.new("RGBA", (size, size), FOREGROUND + (255,)), (0, 0), fg)
    return img


def tray_icons(font_path):
    size, scale = 44, 8
    big = size * scale
    frame = corners_mask(big, scale, 11 * scale, 3 * scale)
    letter = glyph_mask(font_path, big, 28 * scale, (big / 2, big / 2))

    def compose(letter_alpha, frame_alpha):
        mask = Image.new("L", (big, big), 0)
        mask.paste(round(255 * letter_alpha), (0, 0), letter)
        mask.paste(round(255 * frame_alpha), (0, 0), frame)
        return mask

    out = {
        "tray-stopped": compose(0.45, 0.45),
        "tray-busy-a": compose(1.0, 1.0),
        "tray-busy-b": compose(1.0, 0.3),
        "tray-ready": compose(1.0, 1.0),
    }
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
