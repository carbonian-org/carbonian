#!/usr/bin/env python3
"""Build CarbonianLogo.ttf: the crystal of docs/carbonian-crystal.svg as one monochrome glyph
(U+10C000, a private-use code point), for the status bar. The ten facets stay apart by a thin
gap, so the shape reads as cut stone in a single colour. It also has the media-control shapes
U+23F4 to U+23FA (arrows, pause, stop, record), one cell wide: no other font of the system has
them, and programs draw them (Claude Code's "auto mode" mark is two U+23F5), so they showed as
empty boxes. Run: mk-logo-font.py OUT.ttf"""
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

# the media-control shapes: a cell of JetBrains Mono is 600 units wide, so are these; drawn inside x 90..510, y 90..640 (its cap height is 730)
CELL = 600
circle = [(round(300 + 235 * math.cos(2 * math.pi * k / 28)), round(365 + 235 * math.sin(2 * math.pi * k / 28))) for k in range(28)]
MEDIA = {
    0x23F4: [[(470, 90), (470, 640), (100, 365)]],                                  # left-pointing triangle
    0x23F5: [[(130, 90), (130, 640), (500, 365)]],                                  # right-pointing (Claude Code's auto mode mark)
    0x23F6: [[(95, 140), (505, 140), (300, 600)]],                                  # up-pointing
    0x23F7: [[(95, 590), (505, 590), (300, 130)]],                                  # down-pointing
    0x23F8: [[(120, 90), (120, 640), (265, 640), (265, 90)], [(335, 90), (335, 640), (480, 640), (480, 90)]],   # pause
    0x23F9: [[(110, 110), (110, 620), (490, 620), (490, 110)]],                     # stop
    0x23FA: [circle],                                                               # record
}

def shape(contours):
    """(glyph, left side bearing) of filled polygons, clockwise as TrueType wants."""
    gp = TTGlyphPen(None)
    for pts in contours:
        area = sum(pts[i][0] * pts[(i + 1) % len(pts)][1] - pts[(i + 1) % len(pts)][0] * pts[i][1] for i in range(len(pts)))
        pts = list(reversed(pts)) if area > 0 else list(pts)
        gp.moveTo(pts[0])
        for p in pts[1:]:
            gp.lineTo(p)
        gp.closePath()
    return gp.glyph(), min(p[0] for c in contours for p in c)

names = {cp: "uni%04X" % cp for cp in MEDIA}
built = {cp: shape(c) for cp, c in MEDIA.items()}

fb = FontBuilder(1000, isTTF=True)
fb.setupGlyphOrder([".notdef", "crystal"] + list(names.values()))
fb.setupCharacterMap({0x10C000: "crystal", **names})
empty = TTGlyphPen(None).glyph()
fb.setupGlyf({".notdef": empty, "crystal": glyph, **{names[cp]: g for cp, (g, _) in built.items()}})
fb.setupHorizontalMetrics({".notdef": (1000, 0), "crystal": (1000, 84), **{names[cp]: (CELL, x0) for cp, (_, x0) in built.items()}})
fb.setupHorizontalHeader(ascent=800, descent=-200)
fb.setupNameTable({"familyName": "Carbonian Logo", "styleName": "Regular"})
fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
fb.setupPost(isFixedPitch=1)
fb.save(sys.argv[1])
