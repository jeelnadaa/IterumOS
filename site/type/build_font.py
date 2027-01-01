# SPDX-License-Identifier: GPL-3.0-or-later
"""Builds the website's variable font from glyphs.js.

Run:  node build_font.mjs | python build_font.py ../public/fonts/DaCapo.woff2
Needs fonttools and brotli.

Axes: `wght` 100 to 900 is how thick the thick bar is. `SQAR` 0 to 1 turns circles into squares.
Capital keys give the round letters, small keys the square ones. Within a word, a letter that comes
back takes its square form by itself (the OpenType feature calt).
"""
import json
import sys
from io import StringIO

from fontTools.cu2qu import curves_to_quadratic
from fontTools.designspaceLib import AxisDescriptor, DesignSpaceDocument, SourceDescriptor
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib.tables import _g_l_y_f as glyf
from fontTools.varLib import build as build_variable

data = json.loads(sys.stdin.buffer.read().decode("utf-8"))
names = list(data["masters"])
WHERE = {"thin_round": (100, 0), "thick_round": (900, 0), "thin_square": (100, 1), "thick_square": (900, 1)}
chars = list(data["masters"][names[0]])
def gname(c):
    return "space" if c == " " else f"uni{ord(c):04X}"


letters = [c for c in chars if c.isalpha()]
order = [".notdef", *map(gname, chars), *(gname(c) + ".sq" for c in chars if c != " ")]


class Pen(TTGlyphPen):
    """Keeps a last point that lies on the first. In a full circle it does, in a square not, and both need the same number."""

    def closePath(self):
        first = self.endPts[-1] + 1 if self.endPts else 0
        if self.points[first] == self.points[-1]:
            self.endPts.append(len(self.points) - 1)
        else:
            super().closePath()


def draw(square):
    """Every letter in every master, with curves cut in the same places."""
    pens = {n: {} for n in names}
    for c in chars:
        glyphs = {n: Pen(None) for n in names}
        for i in range(len(data["masters"][names[0]][c]["parts"])):
            # The square forms are the square masters everywhere, so the axis leaves them alone.
            part = {n: data["masters"][n.replace("round", "square") if square else n][c]["parts"][i] for n in names}
            pts = {n: [tuple(q) for q in part[n]["pts"]] for n in names}
            for n in names:
                glyphs[n].moveTo(pts[n][0])
            if part[names[0]]["curved"]:
                for k in range(0, 16, 4):
                    if k:
                        for n in names:
                            glyphs[n].lineTo(pts[n][k])
                    quads = curves_to_quadratic([pts[n][k:k + 4] for n in names], [1.0] * len(names))
                    for n, q in zip(names, quads):
                        glyphs[n].qCurveTo(*q[1:])
            else:
                for q in range(1, len(pts[names[0]])):
                    for n in names:
                        glyphs[n].lineTo(pts[n][q])
            for n in names:
                glyphs[n].closePath()
        for n in names:
            g = glyphs[n].glyph(dropImpliedOnCurves=False)
            pens[n][c] = g
    return pens


round_, square_ = draw(False), draw(True)
kern = "".join(f"  pos {gname(a)} {gname(b)} {v};\n  pos {gname(a)}.sq {gname(b)} {v};\n  pos {gname(a)} {gname(b)}.sq {v};\n" for a, b, v in data["kerning"])
upper = [gname(c) for c in letters]
between = "@any = [" + " ".join(upper + [u + ".sq" for u in upper]) + "];\n"
again = "".join(f"  sub {u} {'@any ' * n}{u}' by {u}.sq;\n" for u in upper for n in range(0, 7))
FEATURES = f"languagesystem DFLT dflt;\nlanguagesystem latn dflt;\n{between}feature kern {{\n{kern}}} kern;\nfeature calt {{\n{again}}} calt;\n"

space = DesignSpaceDocument()
for tag, name, low, default, high in (("wght", "Weight", 100, 900, 900), ("SQAR", "Square", 0, 0, 1)):
    axis = AxisDescriptor()
    axis.tag, axis.name, axis.minimum, axis.default, axis.maximum = tag, name, low, default, high
    space.addAxis(axis)
for n in names:
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(order)
    cmap = {ord(c): gname(c) for c in chars}
    cmap.update({ord(c.lower()): gname(c) + ".sq" for c in letters})
    cmap.update({0xA0: "space"})
    fb.setupCharacterMap(cmap)
    empty = TTGlyphPen(None).glyph()
    fb.setupGlyf({".notdef": empty, **{gname(c): round_[n][c] for c in chars}, **{gname(c) + ".sq": square_[n][c] for c in chars if c != " "}})
    side = data["spacing"] // 2
    widths = {gname(c): round(data["masters"][n][c]["width"]) for c in chars}
    metrics = {".notdef": (300, 0)}
    for c in chars:
        for g in (gname(c), gname(c) + ".sq"):
            if g in order:
                glyph = fb.font["glyf"][g]
                if glyph.numberOfContours > 0:
                    glyph.coordinates.translate((side, 0))
                    glyph.coordinates.toInt()
                    glyph.recalcBounds(fb.font["glyf"])
                    glyph.flags[0] |= glyf.flagOverlapSimple
                metrics[g] = (widths[gname(c)] + side * 2, getattr(glyph, "xMin", 0))
    fb.setupHorizontalMetrics(metrics)
    fb.setupHorizontalHeader(ascent=820, descent=-180)
    fb.setupNameTable({"familyName": "Da Capo", "styleName": "Regular", "copyright": "IterumOS contributors", "licenseDescription": "GPL-3.0-or-later"})
    fb.setupOS2(sTypoAscender=820, sTypoDescender=-180, usWinAscent=820, usWinDescent=180, sCapHeight=700, sxHeight=700)
    fb.setupPost()
    addOpenTypeFeaturesFromString(fb.font, FEATURES)
    s = SourceDescriptor()
    s.font, s.name = fb.font, n
    s.location = {"Weight": WHERE[n][0], "Square": WHERE[n][1]}
    space.addSource(s)

font = build_variable(space)[0]
font.flavor = "woff2"
font.save(sys.argv[1])
print(f"{sys.argv[1]}: {len(order)} letters", file=sys.stderr)
