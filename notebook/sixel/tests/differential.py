#!/usr/bin/env python3
"""Differential test: carbonian-sixel against carbonian_sixel.py (the reference), byte for byte.

    python3 tests/differential.py [BINARY] [NOTEBOOK.ipynb...]

BINARY defaults to the workspace's target/release/carbonian-sixel. The pictures: the figures saved in the notebooks
(run with `carbonian-nb --save` first), each at its size and fitted as nbreport.py does (LANCZOS),
noise with thousands of colours, a few flat colours, gradients, odd sizes (one pixel wide, heights
that are not a multiple of six), each with 256 and with 16 colours.
"""
import base64
import io
import json
import os
import subprocess
import sys

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
REF = os.path.normpath(os.path.join(HERE, '../../../branding/carbonian-notebook/usr/lib/carbonian/notebook'))
sys.path.insert(0, REF)
from carbonian_sixel import encode_sixel, quantize  # noqa: E402

binary = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].endswith('.ipynb') else os.path.join(HERE, '../../../target/release/carbonian-sixel')
notebooks = [a for a in sys.argv[1:] if a.endswith('.ipynb')]


def pictures():
    rng = np.random.default_rng(7)
    for nb in notebooks:
        for c in json.load(open(nb))['cells']:
            for o in c.get('outputs', []):
                png = o.get('data', {}).get('image/png')
                if png:
                    im = Image.open(io.BytesIO(base64.b64decode(png))).convert('RGB')
                    yield f'{os.path.basename(nb)} {im.width}x{im.height}', np.asarray(im)
                    s = min(900 / im.width, 600 / im.height, 1.0)
                    if s < 1.0:
                        f = im.resize((int(im.width * s), int(im.height * s)), Image.LANCZOS)
                        yield f'{os.path.basename(nb)} fit {f.width}x{f.height}', np.asarray(f)
    for w, h in ((1, 1), (1, 13), (7, 1), (5, 6), (31, 7), (640, 359), (1000, 500)):
        yield f'noise {w}x{h}', rng.integers(0, 256, (h, w, 3), dtype=np.uint8)
        flat = rng.integers(0, 256, (12, 3), dtype=np.uint8)
        yield f'flat12 {w}x{h}', flat[rng.integers(0, 12, (h, w))]
    for w, h in ((300, 200), (257, 61)):
        x = np.linspace(0, 255, w, dtype=np.float64)[None, :, None]
        y = np.linspace(0, 255, h, dtype=np.float64)[:, None, None]
        yield f'gradient {w}x{h}', np.concatenate([np.broadcast_to(x, (h, w, 1)), np.broadcast_to(y, (h, w, 1)),
                                                   np.broadcast_to((x + y) / 2, (h, w, 1))], 2).astype(np.uint8)
    # a plot-like picture: a flat background, a few flat colours, antialiased edges (many near colours)
    im = np.full((480, 720, 3), (20, 13, 5), np.uint8)
    yy, xx = np.mgrid[0:480, 0:720]
    for k, col in enumerate(((255, 170, 0), (120, 200, 90), (90, 160, 230))):
        d = np.abs(yy - (240 + 150 * np.sin(xx / (60 + 20 * k) + k)))
        a = np.clip(2.5 - d, 0, 1)[..., None]
        im = (im * (1 - a) + np.array(col) * a).astype(np.uint8)
    yield 'plot-like 720x480', im


def main():
    n = bad = 0
    for name, rgb in pictures():
        rgb = np.ascontiguousarray(rgb)
        h, w, _ = rgb.shape
        for colors in (256, 16):
            buf, pal, qw, qh = quantize(rgb, colors)
            want = encode_sixel(buf, qw, qh, pal)
            got = subprocess.run([binary, '--rgb', f'{w}x{h}', '--colors', str(colors)], input=rgb.tobytes(),
                                 capture_output=True, check=True).stdout
            n += 1
            if got != want:
                bad += 1
                i = next((i for i, (a, b) in enumerate(zip(got, want)) if a != b), min(len(got), len(want)))
                print(f'DIFFERS {name} colors={colors}: lengths {len(got)} vs {len(want)}, first difference at byte {i}')
    print(f'{n - bad} of {n} pictures identical')
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
