"""carbonian_sixel: the sixel core shared by the matplotlib backend (carbonian_mplsixel) and the viewer (carbonian_view).

Quantiser (flat colours kept exact), the sixel encoder of carbonian-map, and the terminal helpers (the tty,
the pane's size in pixels, writes that wait for a busy tty). Stdlib + numpy; no matplotlib.

to_sixel() uses carbonian-sixel, the same quantiser and encoder in Rust (byte for byte the same output,
about seven times faster), when it is installed, and the Python here otherwise; CARBONIAN_SIXEL=python keeps
the Python one.
"""
import base64
import itertools
import os
import re
import select
import shutil
import struct
import subprocess
import sys
import time

import numpy as np

# ---- quantisation ------------------------------------------------------------------------------

def quantize(rgb, ncolors=256, pin_share=0.002):
    """rgb: (h, w, 3) uint8. Returns (indexes (h*w) uint8 bytes, palette [(r, g, b)]).
    Colours that cover more than pin_share of the pixels are kept exactly (at most ncolors // 2);
    all others are median-cut into the remaining entries and mapped to the nearest."""
    h, w, _ = rgb.shape
    flat = rgb.reshape(-1, 3).astype(np.uint32)
    key = (flat[:, 0] << 16) | (flat[:, 1] << 8) | flat[:, 2]
    uniq, inv, cnt = np.unique(key, return_inverse=True, return_counts=True)
    cols = np.stack([(uniq >> 16) & 255, (uniq >> 8) & 255, uniq & 255], 1).astype(np.float64)
    if len(uniq) <= ncolors:
        pal = cols
    else:
        order = np.argsort(-cnt, kind='stable')   # ties by colour: the same palette on every machine (and in carbonian-sixel)
        pinned = [i for i in order[:ncolors // 2] if cnt[i] >= pin_share * len(key)]
        pal_list = [cols[i] for i in pinned]
        rest = np.ones(len(uniq), bool)
        rest[pinned] = False
        def score(b):
            """(weighted spread, channel) of a box: how much splitting it would help"""
            if len(b) < 2:
                return -1.0, 0
            span = cols[b].max(0) - cols[b].min(0)
            ch = int(span.argmax())
            return float(span[ch]) * float(cnt[b].sum()) ** 0.5, ch

        b0 = np.nonzero(rest)[0]
        boxes = [(score(b0), b0)]
        while len(boxes) < ncolors - len(pinned):
            bi = max(range(len(boxes)), key=lambda n: boxes[n][0][0])
            (sc, ch), b = boxes.pop(bi)
            if sc < 0:
                boxes.append(((sc, ch), b))
                break
            b = b[np.argsort(cols[b, ch], kind='stable')]
            cum = np.cumsum(cnt[b])
            cut = min(max(int(np.searchsorted(cum, cum[-1] / 2)) + 1, 1), len(b) - 1)
            for part in (b[:cut], b[cut:]):
                boxes.append((score(part), part))
        boxes = [b for _, b in boxes]
        for b in boxes:
            if len(b):
                pal_list.append((cols[b] * cnt[b, None]).sum(0) / cnt[b].sum())
        pal = np.array(pal_list)
    # nearest palette entry for every distinct colour (chunked), then one gather for the whole picture
    near = np.empty(len(uniq), np.uint8)
    for s in range(0, len(uniq), 2048):
        d = ((cols[s:s + 2048, None, :] - pal[None, :, :]) ** 2).sum(2)
        near[s:s + 2048] = d.argmin(1)
    idx = near[inv.reshape(-1)]
    return idx.tobytes(), [tuple(int(round(v)) for v in c) for c in pal], w, h

# ---- sixel: the encoder of carbonian-map (map/carbonian-map), unchanged but for the scaling ------

def sixel_rle(ch, n):
    return '!%d%s' % (n, ch) if n > 3 else ch * n


def encode_sixel(buf, w, h, rgb):
    buf = bytes(buf)
    used = sorted(set(buf))
    reg = {idx: n for n, idx in enumerate(used)}
    out = ['\x1bP0;1;0q"1;1;%d;%d' % (w, h)]
    for idx in used:
        r, g, b = rgb[idx]
        out.append('#%d;2;%d;%d;%d' % (reg[idx], round(r * 100 / 255), round(g * 100 / 255), round(b * 100 / 255)))
    cache = {}
    for top in range(0, h, 6):
        nk = min(6, h - top)
        slices = [buf[(top + k) * w:(top + k + 1) * w] for k in range(nk)]
        per = {}
        x = 0
        for sig, grp in itertools.groupby(zip(*slices)):
            n = sum(1 for _ in grp)
            masks = cache.get(sig)
            if masks is None:
                m = {}
                for k, p in enumerate(sig):
                    m[p] = m.get(p, 0) | (1 << k)
                masks = cache[sig] = [(reg[i], chr(63 + v)) for i, v in m.items()]
            for rg, ch in masks:
                lst = per.setdefault(rg, [])
                if lst and lst[-1][2] == ch and lst[-1][0] + lst[-1][1] == x:
                    lst[-1][1] += n
                else:
                    lst.append([x, n, ch])
            x += n
        first = True
        for rg in sorted(per):
            out.append('' if first else '$')
            first = False
            out.append('#%d' % rg)
            pos = 0
            for x0, n, ch in per[rg]:
                if x0 > pos:
                    out.append(sixel_rle('?', x0 - pos))
                out.append(sixel_rle(ch, n))
                pos = x0 + n
        out.append('-')
    out.append('\x1b\\')
    return ''.join(out).encode('ascii')


def tmux_wrap(data):
    return b'\x1bPtmux;' + data.replace(b'\x1b', b'\x1b\x1b') + b'\x1b\\'

# ---- the picture to sixel: the Rust encoder when there is one --------------------------------------

_encoder = []


def sixel_encoder():
    """The carbonian-sixel binary, or None (not installed, or CARBONIAN_SIXEL=python)."""
    if not _encoder:
        found = None
        if os.environ.get('CARBONIAN_SIXEL') != 'python':
            found = shutil.which('carbonian-sixel') or next(
                (p for p in ('/usr/lib/carbonian/carbonian-sixel',) if os.access(p, os.X_OK)), None)
        _encoder.append(found)
    return _encoder[0]


def to_sixel(rgb, ncolors=256):
    """rgb: (h, w, 3) uint8. The sixel picture: quantize + encode_sixel, by carbonian-sixel when it is there."""
    rgb = np.ascontiguousarray(rgb, dtype=np.uint8)
    h, w = rgb.shape[:2]
    exe = sixel_encoder()
    if exe:
        try:
            r = subprocess.run([exe, '--rgb', '%dx%d' % (w, h), '--colors', str(ncolors)], input=rgb.tobytes(),
                               capture_output=True, timeout=60)
            if r.returncode == 0:
                return r.stdout
        except (OSError, subprocess.SubprocessError):
            pass
    buf, pal, w, h = quantize(rgb, ncolors)
    return encode_sixel(buf, w, h, pal)

# ---- the kitty graphics protocol: the PNG itself, when the terminal draws it ------------------------

def graphics():
    """'kitty' when the picture can go as a PNG (the kitty graphics protocol: carbonian-org/foot with
    [tweak] kitty-graphics=yes, kitty, Ghostty), else 'sixel'. CARBONIAN_GRAPHICS=kitty|sixel says which;
    inside tmux it is sixel (tmux keeps kitty pictures only as unicode placeholders, not drawn here yet)."""
    if os.environ.get('TMUX'):
        return 'sixel'
    return 'kitty' if os.environ.get('CARBONIAN_GRAPHICS') == 'kitty' else 'sixel'


def kitty_picture(png, cols=0, rows=0):
    """A PNG as kitty graphics escapes (a=T, f=100, in 4096-byte chunks), drawn at the cursor; cols and rows
    fit it into that many cells (the terminal scales it, keeping its aspect ratio)."""
    data = base64.b64encode(png)
    keys = 'a=T,f=100,q=2' + (',c=%d' % cols if cols else '') + (',r=%d' % rows if rows else '')
    out = []
    for i in range(0, max(len(data), 1), 4096):
        more = 1 if i + 4096 < len(data) else 0
        out.append(b'\x1b_G' + ((keys + ',') if i == 0 else '').encode() + b'm=%d;' % more + data[i:i + 4096] + b'\x1b\\')
    return b''.join(out)

# ---- the terminal ------------------------------------------------------------------------------

def tty_fd():
    for fd in (1, 2, 0):
        if os.isatty(fd):
            return fd, False
    try:
        return os.open('/dev/tty', os.O_RDWR), True
    except OSError:
        return None, False


def pane_pixels(fd):
    """(width, height, cell_w, cell_h) of the pane in pixels, or None. TIOCGWINSZ first (foot and tmux
    both fill it in); tmux reports the pane's pixels from the client's cell size."""
    try:
        import fcntl
        import termios
        rows, cols, xp, yp = struct.unpack('HHHH', fcntl.ioctl(fd, termios.TIOCGWINSZ, b'\0' * 8))
    except (ImportError, OSError, struct.error):
        return None
    if xp and yp and rows and cols:
        return xp, yp, xp // cols, yp // rows
    return None


def pane_size(fd, reserve=2):
    if os.environ.get('CARBONIAN_MPLSIXEL_PANE'):
        w, h = os.environ['CARBONIAN_MPLSIXEL_PANE'].lower().split('x')
        return int(w), int(h)
    p = pane_pixels(fd) if fd is not None else None
    return (p[0], p[1] - reserve * p[3]) if p else None       # keep rows for the prompt


def write_all(fd, data):
    view = memoryview(data)
    while len(view):
        try:
            n = os.write(fd, view)
        except BlockingIOError:
            select.select([], [fd], [], 1.0)
            continue
        view = view[n:]

