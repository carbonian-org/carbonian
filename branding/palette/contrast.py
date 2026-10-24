#!/usr/bin/env python3
"""Contrast of every palette, bare and under each colour filter and each style (WCAG ratios).

    contrast.py            tables in Markdown on stdout

The pairs: text (ANSI white) on the background (ANSI black), comments (bright black) on it, the accent,
errors (red), and the dividers (line) on a surface. The colour filters and styles are the ones of
carbonian-shell (the built-in ones and ~/.config/carbonian/style.conf are not read: edit STYLES below).
A filter acts on the screen's own encoding (rgb' = M rgb + S); a style multiplies the encoded colour
(scanline row, tube mask column, corner), so the ratios are computed after that, from linear light.
Not measured: how a colour looks on a real panel, and the screen's own gamma.
"""
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
LUM = lambda g: [g * 0.2126, g * 0.7152, g * 0.0722]
FILTERS = {
    'none': ([1, 0, 0, 0, 1, 0, 0, 0, 1], [0, 0, 0]),
    'grayscale': (LUM(1) * 3, [0, 0, 0]),
    'eink': (LUM(0.80) + LUM(0.80) + LUM(0.77), [0.100, 0.095, 0.080]),
    'sepia': ([0.291, 0.569, 0.140, 0.258, 0.508, 0.124, 0.201, 0.395, 0.097], [0, 0, 0]),
    'invert': ([-1, 0, 0, 0, -1, 0, 0, 0, -1], [1, 1, 1]),
}
# name: (scan, period, mask, vignette)
STYLES = {'scanlines': (0.30, 3, 0, 0), 'soft': (0.15, 2, 0, 0.20), 'crt': (0.35, 3, 0.25, 0.45),
          'aperture': (0, 3, 0.55, 0.25), 'phosphor': (0.35, 4, 0.12, 0.40)}   # the boost (phosphor 118%) is not counted: it cannot lift a ratio of dark on dark much


def rgb(h):
    h = h.lstrip('#')
    return [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]


def lin(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def lum(c):
    r, g, b = (lin(min(1, max(0, x))) for x in c)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ratio(a, b):
    la, lb = lum(a), lum(b)
    return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)


def apply_filter(c, f):
    m, s = f
    return [m[0] * c[0] + m[1] * c[1] + m[2] * c[2] + s[0], m[3] * c[0] + m[4] * c[1] + m[5] * c[2] + s[1],
            m[6] * c[0] + m[7] * c[1] + m[8] * c[2] + s[2]]


def pairs(p):
    a, t = p['ansi'], p['tones']
    bg = a['black']
    return {'text': (a['white'], bg), 'comment': (a['bright_black'], bg), 'accent': (a['magenta'], bg),
            'error': (a['red'], bg), 'divider': (t['line'], t['surface'])}


def main():
    pals = {f.stem: tomllib.load(open(f, 'rb')) for f in sorted((HERE / 'palettes').glob('*.toml'))}
    names = list(pals)
    print('# Contrast of the palettes\n\nWCAG ratio (1 to 21). 4.5 reads comfortably as text, 3 is the least for large text and icons.\n')
    print('## Bare\n\n| palette | text | comment | accent | error | divider |\n|---|---|---|---|---|---|')
    for n in names:
        r = {k: ratio(rgb(a), rgb(b)) for k, (a, b) in pairs(pals[n]).items()}
        print(f"| {n} | {r['text']:.1f} | {r['comment']:.1f} | {r['accent']:.1f} | {r['error']:.1f} | {r['divider']:.2f} |")
    print('\n## Under a colour filter (text / comment / error)\n')
    print('| palette | ' + ' | '.join(f for f in FILTERS if f != 'none') + ' |\n|---|' + '---|' * (len(FILTERS) - 1))
    for n in names:
        cells = []
        for f in FILTERS:
            if f == 'none':
                continue
            pr = pairs(pals[n])
            v = [ratio(apply_filter(rgb(pr[k][0]), FILTERS[f]), apply_filter(rgb(pr[k][1]), FILTERS[f])) for k in ('text', 'comment', 'error')]
            cells.append(' / '.join(f'{x:.1f}' for x in v))
        print(f'| {n} | ' + ' | '.join(cells) + ' |')
    print('\n## Under a style: text on a dark row in the middle of the screen / text in a corner on a bright row\n')
    print('Then the average light that is left on the screen. The mask dims two of the three columns of a pixel,'
          ' the scanline darkens one row of the period, the vignette darkens only towards the corners.\n')
    print('| palette | ' + ' | '.join(STYLES) + ' |\n|---|' + '---|' * len(STYLES))
    for n in names:
        pr = pairs(pals[n])
        cells = []
        for s_, (scan, period, mask, vig) in STYLES.items():
            dark = (1 - scan) * (1 + mask * (0.55 - 1))      # a dark row, a dimmed mask column, the middle
            corner = (1 - vig) * (1 + mask * (0.55 - 1))     # a bright row, a dimmed mask column, a corner
            def tr(k):
                return ratio([x * k for x in rgb(pr['text'][0])], [x * k for x in rgb(pr['text'][1])])
            avg = (1 - scan / max(period, 1)) * (1 - vig / 3) * (1 - mask * 0.12)
            cells.append(f'{tr(dark):.1f} / {tr(corner):.1f}, {avg * 100:.0f}%')
        print(f'| {n} | ' + ' | '.join(cells) + ' |')

if __name__ == '__main__':
    sys.exit(main())
