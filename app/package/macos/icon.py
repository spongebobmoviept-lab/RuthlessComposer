#!/usr/bin/env python3
"""composer.icns from the shapes of ../linux/composer.svg (this Linux computer has nothing that draws an SVG). Needs Pillow.
A Mac leaves a margin around an icon: the square is 824 of 1024."""
import sys
from PIL import Image, ImageDraw
N, S = 4096, 4096 / 1024 * 824 / 119          # 119: the square with its line, in the units of the drawing
at = lambda v: (v - 64) * S + N / 2
im = Image.new("RGBA", (N, N), (0, 0, 0, 0)); d = ImageDraw.Draw(im)
def box(x, y, w, h, r, fill, grow=0): d.rounded_rectangle([at(x) - grow, at(y) - grow, at(x + w) + grow, at(y + h) + grow], r * S + grow, fill=fill)
box(6, 6, 116, 116, 24, "#3c3c3c", 1.5 * S); box(6, 6, 116, 116, 24, "#1b1b1b", -1.5 * S)
def dot(x, y, r, c): d.ellipse([at(x) - r * S, at(y) - r * S, at(x) + r * S, at(y) + r * S], fill=c)
for x0, y0, x1, y1 in [(40, 38, 40, 90), (40, 90, 62, 90), (40, 64, 62, 64)]:
    d.line([at(x0), at(y0), at(x1), at(y1)], fill="#8c8c8c", width=round(6 * S)); dot(x0, y0, 3, "#8c8c8c"); dot(x1, y1, 3, "#8c8c8c")
dot(40, 36, 9, "#c0deff"); box(62, 54, 34, 20, 6, "#6fbf8b"); box(62, 80, 34, 20, 6, "#c0deff")
im.resize((1024, 1024), Image.LANCZOS).save(sys.argv[1] if len(sys.argv) > 1 else "composer.icns")
