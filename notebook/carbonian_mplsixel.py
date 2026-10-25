"""carbonian_mplsixel: a matplotlib backend that draws figures in the terminal as sixel images.

    MPLBACKEND=module://carbonian_mplsixel python3 plot.py          (also ipython, jupyter-console)
    import matplotlib; matplotlib.use('module://carbonian_mplsixel')

Agg renders the figure; the picture is reduced to at most 256 colours (the colours that cover many
pixels are kept exactly, so flat fills and grid lines keep the palette's values; the rest is median-cut)
and sent as sixel with the encoder of carbonian-map (copied here, same code). The figure is rendered
at a dpi that fits the pane (the cell size comes from TIOCGWINSZ or CSI 16 t), so the text stays sharp
instead of being resampled. plt.show() prints every open figure and closes it, like an inline backend.
tmux keeps sixel pictures only on the visible screen: after a resize they are dropped and they are not in the
scrollback. `viewer()` (in IPython `%figs`) shows the last 20 figures one at a time on a screen of their own,
drawn again at every resize (arrows, q); `redraw()` (`%replot`) clears the screen and draws them again once.
Environment: CARBONIAN_MPLSIXEL_COLORS (256), CARBONIAN_MPLSIXEL_FIT (yes|no), CARBONIAN_MPLSIXEL_PASSTHROUGH
(yes: wrap for tmux's allow-passthrough; tmux 3.8 with sixel needs no wrapping, so the default is no),
CARBONIAN_MPLSIXEL_STYLE (a palette name or file: apply carbonian_mplstyle on import; 'auto' = the system's).
Stdlib + numpy + matplotlib.

Also a converter, better than img2sixel for gradients (it keeps flat colours exact):
    python3 carbonian_mplsixel.py FILE.png [FILE.png ...]      prints each as sixel (needs PIL, python3-pil)
"""
import itertools
import os
import re
import select
import struct
import sys
import time

import numpy as np
from matplotlib.backend_bases import FigureManagerBase, _Backend
from matplotlib.backends.backend_agg import FigureCanvasAgg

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
        order = np.argsort(-cnt)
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

# ---- the backend -------------------------------------------------------------------------------

def render(fig, reserve=2, grow=False):
    """Render fig with Agg at a dpi that fits the pane. Returns (sixel bytes, (w, h), timings)."""
    t0 = time.perf_counter()
    fd, opened = tty_fd()
    size = pane_size(fd, reserve) if os.environ.get('CARBONIAN_MPLSIXEL_FIT', 'yes') != 'no' else None
    if opened:
        os.close(fd)
    dpi0 = fig.dpi
    w0, h0 = fig.get_size_inches()
    k = 1.0
    if size:
        k = min(size[0] / (w0 * dpi0), size[1] / (h0 * dpi0))
        if not grow:
            k = min(k, 1.0)           # inline output never enlarges; the viewer fits the window both ways
        k = min(k, 4.0)
    canvas = FigureCanvasAgg(fig)
    fig.set_dpi(dpi0 * k)
    try:
        canvas.draw()
        rgba = np.asarray(canvas.buffer_rgba())
    finally:
        fig.set_dpi(dpi0)
    rgb = np.ascontiguousarray(rgba[:, :, :3])
    h, w = rgb.shape[:2]
    t1 = time.perf_counter()
    buf, pal, w, h = quantize(rgb, int(os.environ.get('CARBONIAN_MPLSIXEL_COLORS', '256')))
    t2 = time.perf_counter()
    data = encode_sixel(buf, w, h, pal)
    t3 = time.perf_counter()
    return data, (w, h), dict(draw=t1 - t0, quantize=t2 - t1, encode=t3 - t2, bytes=len(data), colors=len(pal))


HISTORY = 20
_history = []   # the figures shown, newest last: tmux drops its pictures when the pane is resized, so they are kept to be drawn again


def emit(fig, record=True):
    if record:
        _history.append(fig)
        del _history[:-HISTORY]
    data, size, tm = render(fig)
    if os.environ.get('CARBONIAN_MPLSIXEL_PASSTHROUGH') == 'yes' or (
            os.environ.get('TMUX') and os.environ.get('CARBONIAN_MPLSIXEL_PASSTHROUGH') == 'tmux'):
        data = tmux_wrap(data)
    fd, opened = tty_fd()
    if fd is None:
        fd = 1
    write_all(fd, b'\n' + data + b'\n')
    if opened:
        os.close(fd)
    if os.environ.get('CARBONIAN_MPLSIXEL_TIMING'):
        sys.stderr.write('mplsixel %dx%d %s\n' % (size[0], size[1], ' '.join('%s=%s' % kv for kv in tm.items())))


def redraw():
    """Clear the screen and draw the last figures again at the pane's size now (after a resize tmux has dropped
    the pictures it showed). In IPython: %replot (or %redraw)."""
    fd, opened = tty_fd()
    if fd is None:
        fd = 1
    write_all(fd, b'\x1b[2J\x1b[H')
    if opened:
        os.close(fd)
    for fig in list(_history):
        emit(fig, record=False)


def viewer(figs=None):
    """Show the figures one at a time on a screen of their own (the alternate screen, like `less`): the
    pictures never enter tmux's scrollback, which does not keep them, and the figure is drawn again
    at the pane's size whenever the pane is resized. Keys: Right, n, j, space: next; Left, p, k:
    previous; g: first; G: last; q, Esc: leave. In IPython: %figs."""
    import signal
    import termios
    import tty
    figs = list(_history) if figs is None else list(figs)
    if not figs:
        sys.stdout.write('no figure to show\n')
        return
    fd = 0 if os.isatty(0) else None
    if fd is None:
        return
    out, opened = tty_fd()
    if out is None:
        out = 1
    state = {'i': len(figs) - 1, 'dirty': True}
    old_winch = signal.signal(signal.SIGWINCH, lambda *a: state.__setitem__('dirty', True))
    old_attr = termios.tcgetattr(fd)
    pt = os.environ.get('CARBONIAN_MPLSIXEL_PASSTHROUGH') == 'yes' or (
        os.environ.get('TMUX') and os.environ.get('CARBONIAN_MPLSIXEL_PASSTHROUGH') == 'tmux')

    def info(fig, size, i):
        """One line about the figure: its title, the picture's size, the figure's size and dpi, the axes."""
        axes = fig.get_axes()
        title = ''
        if getattr(fig, '_suptitle', None) is not None:
            title = fig._suptitle.get_text()
        if not title and axes:
            title = axes[0].get_title()
        parts = ['%d/%d' % (i + 1, len(figs))]
        if title:
            parts.append(title)
        w, h = fig.get_size_inches()
        parts.append('%dx%d px' % size)
        parts.append('figure %.1fx%.1f in at %d dpi' % (w, h, fig.dpi))
        if axes:
            xl, yl = axes[0].get_xlabel(), axes[0].get_ylabel()
            parts.append('%d axes' % len(axes) + (' (x: %s, y: %s)' % (xl, yl) if xl or yl else ''))
        return '  |  '.join(parts)

    def draw():
        i = state['i']
        fig = figs[i]
        data, size, tm = render(fig, reserve=2, grow=True)
        if pt:
            data = tmux_wrap(data)
        try:
            rows, cols, xp, yp = struct.unpack('HHHH', __import__('fcntl').ioctl(out, termios.TIOCGWINSZ, b'\0' * 8))
        except (OSError, struct.error):
            rows, cols, xp, yp = 24, 80, 0, 0
        # centre the picture in what is left above the two lines of text
        r0 = c0 = 1
        if xp and yp and rows and cols:
            cw, ch = xp // cols, yp // rows
            c0 = max(0, (xp - size[0]) // 2 // cw) + 1
            r0 = max(0, (yp - 2 * ch - size[1]) // 2 // ch) + 1
        line = info(fig, size, i)[:max(cols - 1, 10)]
        keys = 'left/right: other figure   g/G: first/last   q: leave'
        write_all(out, b'\x1b[2J\x1b[%d;%dH' % (r0, c0) + data +
                  b'\x1b[%d;1H\x1b[2K\x1b[7m %s \x1b[0m\x1b[%d;1H\x1b[2K %s' % (rows - 1, line.encode(), rows, keys.encode()))

    try:
        tty.setcbreak(fd)
        write_all(out, b'\x1b[?1049h\x1b[?25l')
        while True:
            if state['dirty']:
                state['dirty'] = False
                time.sleep(0.15)          # a resize comes in bursts: draw once it settles
                if state['dirty']:
                    continue
                draw()
            if not select.select([fd], [], [], 0.2)[0]:
                continue
            k = os.read(fd, 8)
            if k in (b'q', b'\x03', b'\x04'):
                break
            if k == b'\x1b':
                if select.select([fd], [], [], 0.05)[0]:
                    k += os.read(fd, 8)
                else:
                    break
            j = state['i']
            if k in (b'\x1b[C', b'\x1b[B', b'n', b'j', b' '):
                j = min(j + 1, len(figs) - 1)
            elif k in (b'\x1b[D', b'\x1b[A', b'p', b'k'):
                j = max(j - 1, 0)
            elif k == b'g':
                j = 0
            elif k == b'G':
                j = len(figs) - 1
            if j != state['i']:
                state['i'] = j
                state['dirty'] = True
    finally:
        write_all(out, b'\x1b[?25h\x1b[?1049l')
        termios.tcsetattr(fd, termios.TCSADRAIN, old_attr)
        signal.signal(signal.SIGWINCH, old_winch)
        if opened:
            os.close(out)


def _register_magic():
    try:
        ip = get_ipython()      # noqa: F821 (defined by IPython)
    except NameError:
        return
    if ip is None:
        return

    def replot(line=''):
        """Draw the last figures again at the pane's size (after resizing it)."""
        redraw()
    ip.register_magic_function(replot, 'line', 'replot')
    ip.register_magic_function(replot, 'line', 'redraw')

    def figs(line=''):
        """Show the figures one at a time on a screen of their own (arrows to change, q to leave)."""
        viewer()
    ip.register_magic_function(figs, 'line', 'figs')


class FigureManagerSixel(FigureManagerBase):
    def show(self):
        emit(self.canvas.figure)


@_Backend.export
class _BackendSixel(_Backend):
    FigureCanvas = FigureCanvasAgg
    FigureManager = FigureManagerSixel
    mainloop = staticmethod(lambda: None)

    @classmethod
    def show(cls, *args, **kwargs):
        from matplotlib import _pylab_helpers
        import matplotlib.pyplot as plt
        for m in list(_pylab_helpers.Gcf.get_all_fig_managers()):
            emit(m.canvas.figure)
        plt.close('all')

    @classmethod
    def draw_if_interactive(cls):
        pass


_style = os.environ.get('CARBONIAN_MPLSIXEL_STYLE')
if _style:
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import carbonian_mplstyle
    carbonian_mplstyle.use(None if _style == 'auto' else _style)


def png_to_sixel(path):
    from PIL import Image
    rgb = np.asarray(Image.open(path).convert('RGB'))
    buf, pal, w, h = quantize(rgb, int(os.environ.get('CARBONIAN_MPLSIXEL_COLORS', '256')))
    return encode_sixel(buf, w, h, pal)


if __name__ == '__main__':
    for f in sys.argv[1:]:
        write_all(1, png_to_sixel(f) + b'\n')

_register_magic()
