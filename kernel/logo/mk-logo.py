#!/usr/bin/env python3
"""Draw the Carbonian boot logo: a faceted obsidian shard, 64x80, <=224 colours, P3 PPM.

The kernel draws one copy per CPU on the framebuffer console (black background).
Usage: mk-logo.py OUT.ppm [PREVIEW.png]
"""
import sys

W, H, SS = 64, 80, 4  # supersampling factor for anti-aliased edges

# Outline (clockwise) and the inner ridge point the facets meet at.
OUT = [(32, 2), (52, 22), (58, 44), (46, 70), (32, 78), (16, 66), (6, 40), (14, 18)]
C = (29, 36)
# One shade per facet (OUT[i], OUT[i+1], C): light comes from the upper left.
SHADES = [
    (170, 120, 240),  # top-right
    (96, 52, 168),    # right
    (58, 28, 116),    # lower-right
    (34, 14, 70),     # bottom-right
    (46, 20, 92),     # bottom-left
    (80, 42, 150),    # left
    (150, 104, 232),  # upper-left
    (236, 220, 255),  # top-left (glint)
]
EDGE = (250, 244, 255)


def inside(p, a, b, c):
    def s(p1, p2, p3):
        return (p1[0] - p3[0]) * (p2[1] - p3[1]) - (p2[0] - p3[0]) * (p1[1] - p3[1])
    d1, d2, d3 = s(p, a, b), s(p, b, c), s(p, c, a)
    neg = d1 < 0 or d2 < 0 or d3 < 0
    pos = d1 > 0 or d2 > 0 or d3 > 0
    return not (neg and pos)


def seg_dist(p, a, b):
    ax, ay = a; bx, by = b; px, py = p
    dx, dy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)))
    return ((px - ax - t * dx) ** 2 + (py - ay - t * dy) ** 2) ** 0.5


def sample(x, y):
    p = (x, y)
    n = len(OUT)
    for i in range(n):
        a, b = OUT[i], OUT[(i + 1) % n]
        if inside(p, a, b, C):
            # thin bright facet lines on the upper half (the "rice" look)
            if y < C[1] + 1 and min(seg_dist(p, a, C), seg_dist(p, b, C)) < 0.45:
                return EDGE
            return SHADES[i]
    return (0, 0, 0)


img = []
for y in range(H):
    row = []
    for x in range(W):
        acc = [0, 0, 0]
        for sy in range(SS):
            for sx in range(SS):
                c = sample(x + (sx + 0.5) / SS, y + (sy + 0.5) / SS)
                for k in range(3):
                    acc[k] += c[k]
        # quantise to a 16-level grid to stay well under 224 colours
        row.append(tuple(min(255, round(v / (SS * SS) / 17) * 17) for v in acc))
    img.append(row)

colours = {c for r in img for c in r}
assert len(colours) <= 224, len(colours)

with open(sys.argv[1], "w") as f:
    f.write(f"P3\n{W} {H}\n255\n")
    for r in img:
        f.write(" ".join(f"{c[0]} {c[1]} {c[2]}" for c in r) + "\n")

if len(sys.argv) > 2:
    import zlib, struct
    raw = b"".join(b"\0" + bytes(v for c in r for v in c) for r in img)
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 2, 0, 0, 0)) \
        + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
    open(sys.argv[2], "wb").write(png)

print(f"{W}x{H}, {len(colours)} colours")
