#!/usr/bin/env python3
"""Build CarbonianLogo.ttf: the crystal of docs/carbonian-crystal.svg as one monochrome glyph
(U+10C000, a private-use code point), for the status bar. The ten facets stay apart by a thin
gap, so the shape reads as cut stone in a single colour. Run: mk-logo-font.py OUT.ttf"""
import math, sys
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

FACETS = [
    ((32, 2), (14, 18), (30, 33)), ((32, 2), (30, 33), (52, 22)), ((14, 18), (6, 40), (30, 33)),
    ((52, 22), (30, 33), (58, 44)), ((30, 33), (34, 50), (58, 44)), ((30, 33), (6, 40), (34, 50)),
    ((6, 40), (16, 66), (34, 50)), ((58, 44), (34, 50), (46, 70)), ((16, 66), (32, 78), (34, 50)),
    ((34, 50), (32, 78), (46, 70)),
]
GAP = 1.0   # svg units kept clear between facets (each edge moves in by half)
S = 13      # font units per svg unit (the crystal is 832 wide, 1040 tall: nearly the full em)

def inset(t, d):
    a, b, c = t
    la, lb, lc = math.dist(b, c), math.dist(a, c), math.dist(a, b)
    p = la + lb + lc
    ix = (la * a[0] + lb * b[0] + lc * c[0]) / p
    iy = (la * a[1] + lb * b[1] + lc * c[1]) / p
    area = abs((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2
    r = 2 * area / p
    k = max(0.0, 1 - d / r)
    return [(ix + (x - ix) * k, iy + (y - iy) * k) for x, y in t]

def pt(x, y):
    return (round(84 + x * S), round((80 - y) * S - 140))

pen = TTGlyphPen(None)
for t in FACETS:
    pts = [pt(x, y) for x, y in inset(t, GAP / 2)]
    area = sum(pts[i][0] * pts[(i + 1) % 3][1] - pts[(i + 1) % 3][0] * pts[i][1] for i in range(3))
    if area > 0:   # TrueType fills clockwise contours
        pts.reverse()
    pen.moveTo(pts[0]); pen.lineTo(pts[1]); pen.lineTo(pts[2]); pen.closePath()
glyph = pen.glyph()

fb = FontBuilder(1000, isTTF=True)
fb.setupGlyphOrder([".notdef", "crystal"])
fb.setupCharacterMap({0x10C000: "crystal"})
empty = TTGlyphPen(None).glyph()
fb.setupGlyf({".notdef": empty, "crystal": glyph})
fb.setupHorizontalMetrics({".notdef": (1000, 0), "crystal": (1000, 84)})
fb.setupHorizontalHeader(ascent=800, descent=-200)
fb.setupNameTable({"familyName": "Carbonian Logo", "styleName": "Regular"})
fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
fb.setupPost(isFixedPitch=1)
fb.save(sys.argv[1])
