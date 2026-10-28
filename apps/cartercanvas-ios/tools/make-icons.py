#!/usr/bin/env python3
"""CarterCanvas icons in the carterware style: full-bleed #E4002B with a white mark.

The mark is a bold open "C" stroke ending in a paint dot. Writes:
  - xcode/CarterCanvas/Resources/Assets.xcassets/AppIcon.appiconset/icon-1024.png (opaque;
    iOS applies the squircle mask itself)
  - assets/brand/mark-128.png (the title bar mark: the same tile with rounded corners)
"""

from __future__ import annotations

import math
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
APP_ICON = ROOT / "xcode/CarterCanvas/Resources/Assets.xcassets/AppIcon.appiconset/icon-1024.png"
MARK = ROOT / "assets/brand/mark-128.png"

CRIMSON = (228, 0, 43, 255)
WHITE = (255, 255, 255, 255)
SUPERSAMPLE = 4


def draw_mark(size: int) -> Image.Image:
    """The white mark on transparent, drawn at `size`."""
    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    cx, cy = size * 0.47, size * 0.5
    radius = size * 0.27
    width = size * 0.135
    gap = 52  # degrees either side of 0 (the opening faces right)
    start, end = gap, 360 - gap
    box = [cx - radius, cy - radius, cx + radius, cy + radius]
    d.arc(box, start=start, end=end, fill=WHITE, width=int(width))
    # Round caps: the arc's ends sit on the stroke's centre line.
    centre = radius - width / 2
    for angle in (start, end):
        a = math.radians(angle)
        x, y = cx + centre * math.cos(a), cy + centre * math.sin(a)
        d.ellipse([x - width / 2, y - width / 2, x + width / 2, y + width / 2], fill=WHITE)
    # The paint dot in the opening.
    dot = width * 0.62
    dx = cx + radius * 1.02
    d.ellipse([dx - dot, cy - dot, dx + dot, cy + dot], fill=WHITE)
    return layer


def tile(size: int, corner: float = 0.0) -> Image.Image:
    big = size * SUPERSAMPLE
    out = Image.new("RGBA", (big, big), CRIMSON)
    out.alpha_composite(draw_mark(big))
    if corner > 0:
        mask = Image.new("L", (big, big), 0)
        ImageDraw.Draw(mask).rounded_rectangle([0, 0, big - 1, big - 1], radius=int(big * corner), fill=255)
        out.putalpha(mask)
    return out.resize((size, size), Image.Resampling.LANCZOS)


def main() -> None:
    APP_ICON.parent.mkdir(parents=True, exist_ok=True)
    MARK.parent.mkdir(parents=True, exist_ok=True)
    tile(1024).convert("RGB").save(APP_ICON, optimize=True)
    tile(128, corner=0.225).save(MARK, optimize=True)
    print(f"wrote {APP_ICON.relative_to(ROOT)} and {MARK.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
