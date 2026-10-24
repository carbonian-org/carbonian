#!/usr/bin/env python3
"""Carbonian wallpapers: grey patterns, generated here, shipped as 8-bit greyscale PNGs.

The images carry only lightness. The palette gives them colour: a lookup table (`lut()`) maps
0..255 to a ramp built from the palette's own tones, so every palette gets its own wallpaper from
the same files, and nothing has to be generated on the user's machine. Fixed seeds: running this
again gives the same files.

    gen.py OUT_DIR [NAME ...]        write the patterns (all, or the named ones)
    gen.py --preview OUT.png         a sheet of every pattern in every palette (needs OUT_DIR files)
"""
import math
import os
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

W, H = 2560, 1440


def rng(seed):
    return np.random.default_rng(seed)


def norm(a, lo=0.0, hi=1.0):
    """stretch to 0..1 between the lo and hi percentiles, so every pattern uses its range"""
    p0, p1 = np.percentile(a, [lo * 100 if lo else 0.5, hi * 100 if hi != 1.0 else 99.5])
    return np.clip((a - p0) / max(p1 - p0, 1e-9), 0, 1)


def grid(w=W, h=H):
    y, x = np.mgrid[0:h, 0:w].astype(np.float64)
    return x, y


def value_noise(seed, cell, w=W, h=H):
    """smooth noise with features about `cell` px: a small random grid scaled up bicubic"""
    r = rng(seed)
    gw, gh = max(2, w // cell + 3), max(2, h // cell + 3)
    g = Image.fromarray((r.random((gh, gw)) * 255).astype(np.uint8))
    g = g.resize((gw * cell, gh * cell), Image.BICUBIC)
    return np.asarray(g, dtype=np.float64)[:h, :w] / 255.0


def fbm(seed, cell=360, octaves=6, w=W, h=H):
    a, amp, tot = np.zeros((h, w)), 1.0, 0.0
    for o in range(octaves):
        a += amp * value_noise(seed + o * 31, max(2, int(cell / 2 ** o)), w, h)
        tot += amp
        amp *= 0.5
    return a / tot


def warped(seed, cell=420, strength=220, octaves=5):
    """domain warping: noise looked up through noise, the way clouds and marble are made"""
    x, y = grid()
    dx = (fbm(seed + 100, cell, 4) - 0.5) * strength * 2
    dy = (fbm(seed + 200, cell, 4) - 0.5) * strength * 2
    base = fbm(seed, cell, octaves)
    sh = np.clip((x + dx).astype(int), 0, W - 1), np.clip((y + dy).astype(int), 0, H - 1)
    return base[sh[1], sh[0]]


# ---- the patterns: each returns a float array 0..1 of shape (H, W) ----

def mandelbrot():
    x, y = grid()
    # the seahorse valley, framed so the set's body stays out of the centre
    cx, cy, sc = -0.7436447, 0.1318252, 0.0075
    c = (cx + (x - W / 2) / W * sc * 3.2) + 1j * (cy + (y - H / 2) / W * sc * 3.2)
    z = np.zeros_like(c)
    n = np.zeros(c.shape)
    alive = np.ones(c.shape, bool)
    for i in range(420):
        z[alive] = z[alive] ** 2 + c[alive]
        gone = alive & (np.abs(z) > 256)
        n[gone] = i + 1 - np.log2(np.log(np.abs(z[gone]))) + 4
        alive &= ~gone
    n[alive] = 0
    return norm(np.log1p(n) ** 1.1)


def julia():
    x, y = grid()
    c0 = -0.8 + 0.156j
    z = (x - W / 2) / (H * 0.62) + 1j * (y - H / 2) / (H * 0.62)
    n = np.zeros(z.shape)
    alive = np.ones(z.shape, bool)
    for i in range(300):
        z[alive] = z[alive] ** 2 + c0
        gone = alive & (np.abs(z) > 64)
        n[gone] = i + 1 - np.log2(np.log(np.abs(z[gone])))
        alive &= ~gone
    n[alive] = 0
    return norm(np.sqrt(n))


def newton():
    """Newton's method on z^5 - 1: five basins, shaded by how fast they settle"""
    x, y = grid()
    z = ((x - W / 2) / (H * 0.5) + 1j * (y - H / 2) / (H * 0.5)) * 1.3
    roots = np.exp(2j * np.pi * np.arange(5) / 5)
    it = np.zeros(z.shape)
    for i in range(40):
        z = z - (z ** 5 - 1) / (5 * z ** 4 + 1e-12)
        near = np.min(np.abs(z[..., None] - roots), axis=-1) < 1e-3
        it += ~near
    which = np.argmin(np.abs(z[..., None] - roots), axis=-1)
    return norm(0.45 * which / 4 + 0.55 * (1 - it / it.max()) ** 0.6)


def ship():
    x, y = grid()
    c = (-1.755 + (x - W / 2) / W * 0.09) + 1j * (-0.035 + (y - H / 2) / W * 0.09)
    z = np.zeros_like(c)
    n = np.zeros(c.shape)
    alive = np.ones(c.shape, bool)
    for i in range(260):
        zz = z[alive]
        z[alive] = (np.abs(zz.real) + 1j * np.abs(zz.imag)) ** 2 + c[alive]
        gone = alive & (np.abs(z) > 64)
        n[gone] = i + 1 - np.log2(np.log(np.abs(z[gone])))
        alive &= ~gone
    n[alive] = 0
    return norm(np.log1p(n))


def clouds():
    return norm(warped(11))


def topo():
    """contour lines of a noise height field: a survey map of nowhere"""
    h = fbm(23, 520, 5)
    levels = 26
    f = (h * levels) % 1.0
    line = np.exp(-((np.minimum(f, 1 - f) * 38) ** 2))
    return np.clip(0.18 + 0.82 * line * 0.9 + 0.12 * norm(h), 0, 1)


def truchet():
    """quarter-circle tiles in two orientations: the same arcs join into long curves"""
    t = 80
    img = Image.new("L", (W, H), 0)
    d = ImageDraw.Draw(img)
    r = rng(5)
    for j in range(H // t + 1):
        for i in range(W // t + 1):
            x0, y0 = i * t, j * t
            if r.random() < 0.5:
                d.arc([x0 - t // 2, y0 - t // 2, x0 + t // 2, y0 + t // 2], 0, 90, 255, 5)
                d.arc([x0 + t // 2, y0 + t // 2, x0 + t * 3 // 2, y0 + t * 3 // 2], 180, 270, 255, 5)
            else:
                d.arc([x0 + t // 2, y0 - t // 2, x0 + t * 3 // 2, y0 + t // 2], 90, 180, 255, 5)
                d.arc([x0 - t // 2, y0 + t // 2, x0 + t // 2, y0 + t * 3 // 2], 270, 360, 255, 5)
    a = np.asarray(img.filter(ImageFilter.GaussianBlur(1.2)), dtype=np.float64) / 255
    vig = 1 - 0.55 * (((grid()[0] - W / 2) / W) ** 2 + ((grid()[1] - H / 2) / H) ** 2) * 4
    return np.clip(a * 0.85 * vig + 0.06, 0, 1)


def circuit():
    """traces at 0/45/90 degrees with pads and vias, like a board seen from a little way off"""
    r = rng(9)
    img = Image.new("L", (W * 2, H * 2), 0)
    d = ImageDraw.Draw(img)
    step = 64
    dirs = [(1, 0), (0, 1), (1, 1), (1, -1), (-1, 0), (0, -1), (-1, -1), (-1, 1)]
    for _ in range(260):
        x, y = int(r.integers(0, W * 2 // step)) * step, int(r.integers(0, H * 2 // step)) * step
        dx, dy = dirs[int(r.integers(0, 8))]
        shade = int(r.integers(70, 200))
        for _ in range(int(r.integers(3, 9))):
            ln = int(r.integers(2, 9)) * step
            nx, ny = x + dx * ln, y + dy * ln
            d.line([x, y, nx, ny], fill=shade, width=7, joint="curve")
            x, y = nx, ny
            if r.random() < 0.5:
                dx, dy = dirs[int(r.integers(0, 8))]
        d.ellipse([x - 16, y - 16, x + 16, y + 16], outline=min(255, shade + 40), width=6)
        d.ellipse([x - 5, y - 5, x + 5, y + 5], fill=min(255, shade + 40))
    img = img.resize((W, H), Image.LANCZOS).filter(ImageFilter.GaussianBlur(0.6))
    a = np.asarray(img, dtype=np.float64) / 255
    glow = np.asarray(img.filter(ImageFilter.GaussianBlur(14)), dtype=np.float64) / 255
    return np.clip(a + 0.9 * glow, 0, 1)


def hexes():
    """a hex grid whose cells brighten with a low-frequency field"""
    x, y = grid()
    s = 46.0
    q = (2 / 3 * x) / s
    rr = (-1 / 3 * x + math.sqrt(3) / 3 * y) / s
    cx_, cz_ = q, -q - rr
    cy_ = rr
    rx, ry, rz = np.round(cx_), np.round(cy_), np.round(cz_)
    ex, ey, ez = abs(rx - cx_), abs(ry - cy_), abs(rz - cz_)
    fix_x = (ex > ey) & (ex > ez)
    fix_y = (~fix_x) & (ey > ez)
    rx = np.where(fix_x, -ry - rz, rx)
    ry = np.where(fix_y, -rx - rz, ry)
    rz = np.where(~fix_x & ~fix_y, -rx - ry, rz)
    # distance to the cell edge: max of the three cube-coordinate offsets
    ox, oy = cx_ - rx, cy_ - ry
    oz = cz_ - (-rx - ry)
    edge = np.maximum.reduce([abs(ox), abs(oy), abs(oz)])
    border = np.clip((edge - 0.40) * 22, 0, 1)
    field = fbm(31, 700, 3)
    key = ((rx * 73856093) % 1000 + (ry * 19349663) % 1000) % 1000 / 1000.0
    return np.clip(0.10 + 0.55 * field * (0.35 + 0.65 * key) + 0.45 * border * (0.35 + field), 0, 1)


def voronoi():
    r = rng(14)
    n = 170
    pts = np.stack([r.random(n) * W, r.random(n) * H], 1)
    x, y = grid(W // 2, H // 2)
    x, y = x * 2, y * 2
    d = np.stack([np.hypot(x - px, y - py) for px, py in pts])
    d.sort(axis=0)
    edge = np.clip(1 - (d[1] - d[0]) / 7.0, 0, 1)
    img = Image.fromarray((np.clip(0.12 + 0.88 * edge, 0, 1) * 255).astype(np.uint8)).resize((W, H), Image.LANCZOS)
    a = np.asarray(img, dtype=np.float64) / 255
    depth = np.asarray(Image.fromarray((norm(d[0]) * 255).astype(np.uint8)).resize((W, H), Image.BICUBIC), dtype=np.float64) / 255
    return np.clip(a + 0.18 * depth ** 1.5, 0, 1)


def rings():
    """interference of ring waves from a few points: moire without a screen"""
    x, y = grid()
    r = rng(3)
    a = np.zeros((H, W))
    for _ in range(4):
        px, py = r.random() * W, r.random() * H
        a += np.cos(np.hypot(x - px, y - py) / (5.0 + r.random() * 3))
    a = a / 4
    return norm(np.abs(np.sin(a * 3.4)) ** 0.7)


def flow():
    """streamlines of a curl field, drawn thin and many"""
    f = fbm(41, 640, 4)
    gy, gx = np.gradient(f)
    r = rng(2)
    img = Image.new("L", (W, H), 0)
    d = ImageDraw.Draw(img)
    for _ in range(2600):
        x, y = r.random() * W, r.random() * H
        pts = []
        for _ in range(110):
            i, j = int(min(max(y, 0), H - 1)), int(min(max(x, 0), W - 1))
            vx, vy = -gy[i, j], gx[i, j]
            m = math.hypot(vx, vy) + 1e-9
            x, y = x + vx / m * 3.6, y + vy / m * 3.6
            if not (0 <= x < W and 0 <= y < H):
                break
            pts.append((x, y))
        if len(pts) > 8:
            d.line(pts, fill=int(60 + r.random() * 150), width=2)
    return np.asarray(img.filter(ImageFilter.GaussianBlur(0.7)), dtype=np.float64) / 255


def dither():
    """a soft gradient quantised by an ordered Bayer matrix: pixels you can count"""
    b = np.array([[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]) / 16.0
    x, y = grid()
    t = np.tile(b, (H // 4 + 1, W // 4 + 1))[:H, :W]
    base = norm(warped(8, 560, 260, 3))
    return ((base * 0.9 + 0.05 > t).astype(np.float64) * 0.78 + 0.07) * 0.9 + 0.05 * base


PATTERNS = dict(mandelbrot=mandelbrot, julia=julia, newton=newton, ship=ship, clouds=clouds, topo=topo,
                truchet=truchet, circuit=circuit, hexes=hexes, voronoi=voronoi, rings=rings, flow=flow,
                dither=dither)


def to_png(a, path):
    """NAME.pgm is what the shell reads (no image library in the compositor); NAME.png is for looking"""
    px = (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)
    with open(path[:-4] + ".pgm", "wb") as f:
        f.write(b"P5\n%d %d\n255\n" % (px.shape[1], px.shape[0]))
        f.write(px.tobytes())
    Image.fromarray(px, "L").save(path, optimize=True)


# ---- the palette side: lightness to colour ----

def read_palette(path):
    import tomllib
    with open(path, "rb") as f:
        t = tomllib.load(f)
    return t


def hex_rgb(h):
    h = h.lstrip("#")
    return np.array([int(h[i:i + 2], 16) for i in (0, 2, 4)], dtype=np.float64)


def lut(pal):
    """256 colours: the palette's darkest tone to its quiet accent, through its own surfaces.
    It never reaches the palette's brightest colours, so a wallpaper stays background."""
    tones = pal["tones"]
    ansi = pal["ansi"]
    stops = [(0.00, tones["idle_bg"]), (0.28, tones["surface"]), (0.52, tones["surface_2"]),
             (0.76, tones["line"]), (1.00, ansi.get("bright_black", tones["line"]))]
    xs = [s[0] for s in stops]
    cols = np.stack([hex_rgb(s[1]) for s in stops])
    t = np.linspace(0, 1, 256)
    return np.stack([np.interp(t, xs, cols[:, k]) for k in range(3)], 1).astype(np.uint8)


def colourise(gray_png, table):
    g = np.asarray(Image.open(gray_png).convert("L"))
    return Image.fromarray(table[g], "RGB")


def preview(out_dir, sheet, palettes_dir):
    names = [n for n in PATTERNS if os.path.exists(os.path.join(out_dir, n + ".png"))]
    pals = sorted(f[:-5] for f in os.listdir(palettes_dir) if f.endswith(".toml"))
    tw, th = 480, 270
    cols = len(pals)
    sh = Image.new("RGB", (cols * tw, len(names) * th), (0, 0, 0))
    for r, n in enumerate(names):
        g = Image.open(os.path.join(out_dir, n + ".png")).convert("L").resize((tw, th), Image.LANCZOS)
        ga = np.asarray(g)
        for c, p in enumerate(pals):
            tbl = lut(read_palette(os.path.join(palettes_dir, p + ".toml")))
            sh.paste(Image.fromarray(tbl[ga], "RGB"), (c * tw, r * th))
    sh.save(sheet)
    print(f"{sheet}: {len(names)} patterns x {len(pals)} palettes ({', '.join(pals)})")


def main(argv):
    if len(argv) >= 3 and argv[1] == "--preview":
        here = os.path.dirname(os.path.abspath(__file__))
        return preview(os.environ.get("WALL_DIR", here), argv[2], os.path.join(here, "..", "palette", "palettes"))
    if len(argv) < 2:
        print(__doc__)
        return 1
    out = argv[1]
    os.makedirs(out, exist_ok=True)
    for n in (argv[2:] or PATTERNS):
        a = PATTERNS[n]()
        to_png(a, os.path.join(out, n + ".png"))
        print(n, os.path.getsize(os.path.join(out, n + ".png")) // 1024, "KB", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
