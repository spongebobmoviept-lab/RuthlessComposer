"""The symbols of the program as shapes for the papers: writes ../src/glyphs.rs.

    python3 glyphs.py          needs fonttools, and egui-phosphor among the sources of cargo

The program draws its icons with the Phosphor font (MIT). The papers have no font but the plain ones every reader brings,
so each symbol goes into the PDF as a shape. Which symbol a kind of device has comes from kit/src/icon.rs."""
import glob, os, re, sys
from fontTools.pens.basePen import BasePen
from fontTools.ttLib import TTFont

HERE = os.path.dirname(os.path.abspath(__file__))
KIT = os.path.join(HERE, "../../../../app/crates/kit/src/icon.rs")
NEED = "light dimmer switch outlet keypad grid touchscreen remote tv projector receiver amplifier speaker music media-player disc tuner satellite film blinds thermostat fan fireplace pool water sprinkler security lock unlock motion sensor camera doorstation garage contact network wifi controller hub zigbee power device scene room floor search site clock".split()


class Pdf(BasePen):
    """The path in the words of a PDF, in a box of 1000 with y upwards. Quadratic curves come out as cubic ones."""
    def __init__(self, glyphs, k, dy): super().__init__(glyphs); self.o, self.k, self.dy = [], k, dy
    def n(self, *pts): return " ".join(f"{round(p[0] * self.k)} {round((p[1] + self.dy) * self.k)}" for p in pts)
    def _moveTo(self, p): self.o.append(self.n(p) + " m")
    def _lineTo(self, p): self.o.append(self.n(p) + " l")
    def _curveToOne(self, a, b, c): self.o.append(self.n(a, b, c) + " c")
    def _closePath(self): self.o.append("h")
    def _endPath(self): pass


def main():
    root = sorted(glob.glob(os.path.expanduser("~/.cargo/registry/src/*/egui-phosphor-*")))[-1]
    names = dict(re.findall(r'"([a-z-]+)" ([A-Z_0-9]+) [a-z]+;', open(KIT).read()))
    codes = {}
    for f in glob.glob(root + "/src/variants/codepoints.rs"): codes.update(re.findall(r'pub const ([A-Z_0-9]+): &str = "\\u\{([0-9A-Fa-f]+)\}"', open(f).read()))
    font = TTFont(root + "/res/Phosphor-Fill.ttf")
    cmap, glyphs, em = font.getBestCmap(), font.getGlyphSet(), font["head"].unitsPerEm
    down = -font["hhea"].descent if font["hhea"].ascent != em else 0
    rows = []
    for key in NEED:
        if key not in names or names[key] not in codes: sys.exit(f"no symbol for {key}")
        pen = Pdf(glyphs, 1000 / em, down)
        glyphs[cmap[int(codes[names[key]], 16)]].draw(pen)
        rows.append(f'    ("{key}", "{" ".join(pen.o)}"),')
    with open(os.path.join(HERE, "../src/glyphs.rs"), "w") as f:
        f.write("//! Made by tools/glyphs.py from the Phosphor icons (MIT, https://phosphoricons.com): the symbols of the program as shapes\n//! for a PDF, in a box of 1000 by 1000.\n\n#[rustfmt::skip]\npub const GLYPHS: &[(&str, &str)] = &[\n" + "\n".join(rows) + "\n];\n")
    print(len(rows), "symbols,", os.path.getsize(os.path.join(HERE, "../src/glyphs.rs")) // 1024, "KB; em", em, "ascent", font["hhea"].ascent, "descent", font["hhea"].descent)


main()
