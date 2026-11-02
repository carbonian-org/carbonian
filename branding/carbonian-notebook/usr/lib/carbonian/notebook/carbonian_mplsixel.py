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

from carbonian_sixel import (encode_sixel, pane_pixels, pane_size, quantize, sixel_encoder, sixel_rle,  # noqa: F401
                             tmux_wrap, to_sixel, tty_fd, write_all)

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
    data = to_sixel(rgb, int(os.environ.get('CARBONIAN_MPLSIXEL_COLORS', '256')))
    t2 = time.perf_counter()
    return data, (w, h), dict(draw=t1 - t0, sixel=t2 - t1, bytes=len(data), encoder='rust' if sixel_encoder() else 'python')


HISTORY = 20
_history = []   # the figures shown, newest last: tmux drops its pictures when the pane is resized, so they are kept to be drawn again


def vr_figure(fig):
    """The figure in the VR home too, when it runs (carbonian_vrfig; CARBONIAN_VR_FIGURES=no: never)."""
    if os.environ.get('CARBONIAN_VR_FIGURES') == 'no':
        return
    try:
        here = os.path.dirname(os.path.abspath(__file__))
        if here not in sys.path:
            sys.path.insert(0, here)
        import carbonian_vrfig
        if carbonian_vrfig.home_on():
            carbonian_vrfig.show(fig)
    except Exception as e:   # the terminal's picture is what counts; the home is extra
        sys.stderr.write('carbonian_mplsixel: no figure to the VR home: %s\n' % e)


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
    if record:
        vr_figure(fig)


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


def save_figs(figs, directory=None, dpi=None):
    """Save figures as PNG files (the palette's colours, the figure's own size at 200 dpi unless told) in `directory`
    (default $CARBONIAN_MPLSIXEL_SAVEDIR or ~/Pictures/figures; made if missing). Returns the paths."""
    directory = os.path.expanduser(directory or os.environ.get('CARBONIAN_MPLSIXEL_SAVEDIR') or '~/Pictures/figures')
    os.makedirs(directory, exist_ok=True)
    stamp = time.strftime('%Y%m%d-%H%M%S')
    paths = []
    for n, fig in enumerate(figs, 1):
        path = os.path.join(directory, 'fig-%s-%d.png' % (stamp, n))
        fig.savefig(path, dpi=dpi or 200, facecolor=fig.get_facecolor())
        paths.append(path)
    return paths


def viewer(figs=None):
    """Show the figures one at a time on a screen of their own (the alternate screen, like `less`): the
    pictures never enter tmux's scrollback, which does not keep them, and the figure is drawn again
    at the pane's size whenever the pane is resized. Keys: Right, n, j, space: next; Left, p, k:
    previous; g: first; G: last; s: save this figure as PNG, S: all; q, Esc: leave. In IPython: %figs
    (and %savefigs [DIR] saves them without the viewer)."""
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
    state = {'i': len(figs) - 1, 'dirty': True, 'msg': ''}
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
        keys = state['msg'] or 'left/right: other figure   g/G: first/last   s: save this   S: save all   q: leave'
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
            elif k in (b's', b'S'):
                try:
                    paths = save_figs([figs[j]] if k == b's' else figs)
                    state['msg'] = 'saved %s' % (paths[0] if len(paths) == 1 else '%d figures in %s' % (len(paths), os.path.dirname(paths[0])))
                except Exception as e:
                    state['msg'] = 'could not save: %s' % e
                state['dirty'] = True
            if j != state['i']:
                state['i'] = j
                state['msg'] = ''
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

    def savefigs(line=''):
        """Save the last figures as PNG files: %savefigs [DIR] (default ~/Pictures/figures)."""
        for p in save_figs(list(_history), line.strip() or None):
            print(p)
    ip.register_magic_function(savefigs, 'line', 'savefigs')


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
    return to_sixel(rgb, int(os.environ.get('CARBONIAN_MPLSIXEL_COLORS', '256')))


if __name__ == '__main__':
    for f in sys.argv[1:]:
        write_all(1, png_to_sixel(f) + b'\n')

_register_magic()
