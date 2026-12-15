#!/usr/bin/env python3
"""carbonian-view: images and Markdown in the terminal, drawn with sixel (foot, tmux 3.8).

    carbonian-view FILE|FOLDER [FILE|FOLDER...]

An image (png, jpg, gif, webp, bmp, tiff, svg) is one page, fitted to the window keeping its proportion. A folder is its
images and Markdown files, each a page, in the order of their names (numbers counted as numbers; not the folders in it).
An SVG is drawn by rsvg-convert at the window's size, on white, as it would be on a page. A Markdown file is
a run of pages: the text drawn by glow in the palette's colours, and each local image of the file (`![alt](path)`) on a
page of its own, where it would be. The pages are shown on the alternate screen, like `less`, so nothing enters tmux's
scrollback; the page is drawn again when the pane is resized.

An image on the web (`![alt](https://...)` in a Markdown file, or a URL on the command line) is fetched only after you say so:
the page asks (y: this image, s: this site for this session, a: this site always, n: not now). "Always" adds `allow HOST`
to ~/.config/carbonian/view.conf; see view.conf(5). Nothing is sent but the request (no cookies, no referrer), redirects to
another site are refused, and a file is at most `size-limit` (10 MB by default).

A 3D plot made by carbonian-notebook (a matplotlib figure with a `.fig3d` file beside its picture) can be turned: Enter grabs it, and the arrows
(or h/j/k/l) turn it, the wheel and +/- zoom, dragging with the mouse turns it, r resets, a spins it, Esc or Enter lets go (the arrows then change pages again).
The picture is drawn again at each new view; each frame has the full size and replaces the last one only when it is done. Only a `.fig3d` of your own, not writable by others (nor by a group that is not yours), is opened (it is a pickle).

Keys: Right, n: next page; Left, p: previous; Down, j / Up, k: a line of text; Space, PgDn / b, PgUp: a screen of
text (Space goes on to the next page at the end); g, G: first, last; q, Esc: leave.
Needs python3-pil and python3-numpy; glow for Markdown (without it the text is shown as it is); rsvg-convert (librsvg2-bin) for SVG.
"""
import io
import os
import pickle
import re
import select
import signal
import struct
import subprocess
import sys
import termios
import time
import tty
import urllib.error
import urllib.parse
import urllib.request

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from carbonian_sixel import encode_sixel, pane_pixels, quantize, tmux_wrap, to_sixel, tty_fd, write_all  # noqa: E402

IMAGE_EXT = ('.png', '.jpg', '.jpeg', '.gif', '.webp', '.bmp', '.tif', '.tiff', '.svg', '.svgz')
MD_EXT = ('.md', '.markdown')
IMG_MD = re.compile(r'!\[([^\]]*)\]\(\s*([^)\s]+)(?:\s+"[^"]*")?\s*\)')
KEYS = 'left/right: page   j/k, space/b: text   g/G: first/last   q: leave'
GRAB_KEYS = '3D  arrows: turn   mouse drag: turn   wheel, +/-: zoom   r: reset   a: spin   Esc, Enter: let go   q: leave'
MOUSE = re.compile(rb'\x1b\[<(\d+);(\d+);(\d+)([Mm])')
MOUSE_OFF = b'\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?1015l'   # every mouse mode this viewer or a terminal could have on
CSI = re.compile(rb'\x1b\[[0-9;?]*[A-Za-z~]')


def tokens(buf):
    """What one read returned, split into keys (b'q', b'\\x1b[C') and mouse events (('mouse', button, col, row, pressed))."""
    out, i = [], 0
    while i < len(buf):
        m = MOUSE.match(buf, i)
        if m:
            out.append(('mouse', int(m.group(1)), int(m.group(2)), int(m.group(3)), m.group(4) == b'M'))
            i = m.end()
            continue
        m = CSI.match(buf, i)
        if m:
            out.append(m.group(0))
            i = m.end()
            continue
        out.append(buf[i:i + 1])
        i += 1
    return out


def fig3d_of(png):
    """The `.fig3d` beside a picture, if there is one we may open: a pickle runs code, so only the user's own, not writable by others or by a group that is not theirs."""
    f = os.path.splitext(png)[0] + '.fig3d'
    try:
        st = os.stat(f)
    except OSError:
        return None
    mine = st.st_uid == os.getuid() and not st.st_mode & 0o002 and not (st.st_mode & 0o020 and st.st_gid != os.getgid())
    return f if mine else None


# ---- images on the web: only after the user says so -------------------------------------------------------------

USER_CONF = os.path.join(os.environ.get('XDG_CONFIG_HOME') or os.path.expanduser('~/.config'), 'carbonian', 'view.conf')


class Policy:
    """view.conf (/etc/carbonian, then the user's, which wins): `remote ask|never|always`, `allow HOST`, `size-limit 10MB`."""

    def __init__(self):
        self.remote = 'ask'
        self.allow = set()
        self.limit = 10 * 1024 * 1024
        for path in ('/etc/carbonian/view.conf', USER_CONF):
            try:
                lines = open(path, encoding='utf-8').read().split('\n')
            except OSError:
                continue
            for line in lines:
                w = line.split()
                if len(w) != 2 or w[0].startswith('#'):
                    continue
                if w[0] == 'remote' and w[1] in ('ask', 'never', 'always'):
                    self.remote = w[1]
                elif w[0] == 'allow':
                    self.allow.add(w[1].lower())
                elif w[0] == 'size-limit':
                    m = re.fullmatch(r'(\d+)\s*(kb|mb|b)?', w[1].lower())
                    if m:
                        self.limit = int(m.group(1)) * {'kb': 1024, 'mb': 1024 * 1024, 'b': 1, None: 1}[m.group(2)]

    def remember(self, host):
        """The `a` answer: write `allow HOST` into the user's file (the other lines stay as they are)."""
        os.makedirs(os.path.dirname(USER_CONF), exist_ok=True)
        with open(USER_CONF, 'a', encoding='utf-8') as f:
            f.write('allow %s\n' % host)
        self.allow.add(host)


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    """A redirect to another host is refused: the user allowed one site, not wherever it points."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if urllib.parse.urlsplit(newurl).hostname != urllib.parse.urlsplit(req.full_url).hostname:
            raise urllib.error.URLError('redirected to another site (%s): refused' % urllib.parse.urlsplit(newurl).hostname)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def fetch_image(url, limit):
    """The bytes of an image on the web (no cookies, no referrer), or an exception that says why not."""
    req = urllib.request.Request(url, headers={'User-Agent': 'carbonian-view', 'Accept': 'image/*'})
    opener = urllib.request.build_opener(_NoRedirect)
    with opener.open(req, timeout=15) as r:
        ctype = (r.headers.get('Content-Type') or '').split(';')[0].strip().lower()
        if ctype and not ctype.startswith('image/'):
            raise ValueError('not an image (%s)' % ctype)
        data = r.read(limit + 1)
    if len(data) > limit:
        raise ValueError('larger than size-limit (%d KB)' % (limit // 1024))
    return data


def host_of(url):
    return (urllib.parse.urlsplit(url).hostname or '').lower()


def is_remote(ref):
    return ref.lower().startswith(('http://', 'https://'))


class Page:
    def __init__(self, kind, title, **kw):
        self.kind = kind
        self.title = title
        self.__dict__.update(kw)


def md_pages(path):
    """A Markdown file as pages: text, then each local image, then the text after it."""
    base = os.path.dirname(os.path.abspath(path))
    text = open(path, encoding='utf-8', errors='replace').read()
    pages, pos, n = [], 0, 0
    for m in IMG_MD.finditer(text):
        ref = m.group(2)
        local = os.path.join(base, ref)
        remote = is_remote(ref)
        if not remote and (('://' in ref) or not os.path.isfile(local)):
            continue                              # another kind of link or a missing file stays in the text
        chunk = text[pos:m.start()]
        if chunk.strip():
            pages.append(Page('text', '%s (text %d)' % (os.path.basename(path), len(pages) + 1), md=chunk))
        if remote:
            pages.append(Page('remote', m.group(1) or ref, url=ref))
        else:
            pages.append(Page('image', m.group(1) or os.path.basename(ref), path=local, fig3d=fig3d_of(local)))
        pos = m.end()
        n += 1
    if text[pos:].strip() or not pages:
        pages.append(Page('text', os.path.basename(path), md=text[pos:]))
    return pages


def name_key(name):
    """Names in the order a person counts them: img2 before img10, capitals or not."""
    return [(0, int(t), '') if t.isdigit() else (1, 0, t.lower()) for t in re.split(r'(\d+)', name)]


def folder_files(d):
    """The images and Markdown files of a folder (not of the folders in it, nor the hidden ones), by name."""
    try:
        names = os.listdir(d)
    except OSError as e:
        sys.stderr.write('carbonian-view: %s: %s\n' % (d, e.strerror))
        return []
    return [os.path.join(d, n) for n in sorted(names, key=name_key)
            if not n.startswith('.') and n.lower().endswith(IMAGE_EXT + MD_EXT) and os.path.isfile(os.path.join(d, n))]


def pages_of(files):
    pages = []
    for f in files:
        low = f.lower()
        if is_remote(f):
            pages.append(Page('remote', f, url=f))
        elif os.path.isdir(f):
            inner = folder_files(f)
            if not inner:
                sys.stderr.write('carbonian-view: no image or Markdown file in %s\n' % f)
            pages += pages_of(inner)
        elif low.endswith(MD_EXT):
            pages += md_pages(f)
        elif low.endswith(IMAGE_EXT):
            pages.append(Page('image', os.path.basename(f), path=f, fig3d=fig3d_of(f)))
        else:
            sys.stderr.write('carbonian-view: not an image or a Markdown file: %s\n' % f)
    return pages


def glow_lines(md, cols):
    """The Markdown drawn by glow at this width, as lines with their colours; the plain text when there is no glow."""
    try:
        r = subprocess.run(['glow', '-s', 'dark', '-w', str(max(cols - 4, 20)), '-'], input=md.encode(),
                           capture_output=True, timeout=20)
        if r.returncode == 0 and r.stdout:
            return r.stdout.decode(errors='replace').rstrip('\n').split('\n')
    except (OSError, subprocess.SubprocessError):
        pass
    return md.split('\n')


def image_sixel(path, box):
    """The image fitted to box (w, h) pixels keeping its proportion (it also enlarges, up to 4x). Returns (sixel, (w, h),
    info text)."""
    from PIL import Image
    if is_svg(path):
        im, size0 = svg_image(path, box), None
        fmt = 'SVG'
    else:
        im = Image.open(io.BytesIO(path) if isinstance(path, bytes) else path)
        fmt, size0 = im.format, im.size
    if im.mode in ('RGBA', 'LA', 'P'):
        im = im.convert('RGBA')
        bg = Image.new('RGBA', im.size, (0, 0, 0, 255))
        im = Image.alpha_composite(bg, im)
    im = im.convert('RGB')
    k = min(box[0] / im.width, box[1] / im.height, 4.0)
    w, h = max(1, int(im.width * k)), max(1, int(im.height * k))
    if (w, h) != im.size:
        im = im.resize((w, h), Image.LANCZOS)
    data = to_sixel(np.asarray(im), int(os.environ.get('CARBONIAN_MPLSIXEL_COLORS', '256')))
    kb = (len(path) if isinstance(path, bytes) else os.path.getsize(path)) / 1024.0
    if size0 is None:   # a drawing has no size in pixels: it is drawn at the size shown
        return data, (w, h), '%s  %.0f KB  drawn at %dx%d' % (fmt, kb, w, h)
    return data, (w, h), '%s  %dx%d px  %.0f KB  shown at %dx%d' % (fmt, size0[0], size0[1], kb, w, h)


def is_svg(path):
    """An SVG: by its name, or (a picture fetched from the web) by its first bytes."""
    if isinstance(path, bytes):
        head = path[:512].lstrip()
        return head.startswith(b'\x1f\x8b') or head.startswith(b'<') and b'<svg' in path[:4096]
    return path.lower().endswith(('.svg', '.svgz'))


def svg_image(path, box):
    """An SVG drawn by rsvg-convert to fit box (w, h) keeping its proportion, on white (a drawing is made for a page; on the
    terminal's black its black lines would not be seen). Returns a PIL image."""
    from PIL import Image
    cmd = ['rsvg-convert', '--keep-aspect-ratio', '-w', str(max(int(box[0]), 1)), '-h', str(max(int(box[1]), 1)),
           '-b', 'white', '-f', 'png']
    try:
        r = subprocess.run(cmd + ['-' if isinstance(path, bytes) else path], input=path if isinstance(path, bytes) else None,
                           capture_output=True, timeout=30)
    except FileNotFoundError:
        raise RuntimeError('rsvg-convert is needed for SVG (apt install librsvg2-bin)')
    except subprocess.TimeoutExpired:
        raise RuntimeError('rsvg-convert took more than 30 s')
    if r.returncode != 0 or not r.stdout:
        raise RuntimeError('rsvg-convert: ' + (r.stderr.decode(errors='replace').strip().splitlines() or ['failed'])[-1])
    return Image.open(io.BytesIO(r.stdout))


class Grab3D:
    """A matplotlib 3D figure (unpickled) kept alive to be turned: it is drawn again at each new view. While the view changes the frame is made
    smaller when it takes too long (the cost goes with the area) and its colours are mapped to the palette of the last full frame with a table,
    which is much cheaper than a new quantisation; at rest it is drawn at full size with the usual quantiser."""

    def __init__(self, path):
        import matplotlib
        matplotlib.use('Agg')
        from matplotlib.backends.backend_agg import FigureCanvasAgg
        with open(path, 'rb') as f:
            self.fig = pickle.load(f)
        FigureCanvasAgg(self.fig)
        self.axes = [a for a in self.fig.axes if getattr(a, 'name', '') == '3d']
        if not self.axes:
            raise ValueError('no 3D axes in the figure')
        self.elev0, self.azim0 = self.axes[0].elev, self.axes[0].azim
        self.aspects = [tuple(a.get_box_aspect()) for a in self.axes]
        self.elev, self.azim, self.zoom = self.elev0, self.azim0, 1.0
        self.win, self.hin = self.fig.get_size_inches()
        self.pal, self.lut = None, None  # the palette of the last full frame, and its table (5 bits a channel)

    def turn(self, daz=0.0, delev=0.0, dzoom=1.0):
        self.azim = (self.azim + daz + 180.0) % 360.0 - 180.0
        self.elev = max(-90.0, min(90.0, self.elev + delev))
        self.zoom = max(0.3, min(4.0, self.zoom * dzoom))

    def reset(self):
        self.elev, self.azim, self.zoom = self.elev0, self.azim0, 1.0

    def _lut(self):
        pal = np.array(self.pal, dtype=np.int32)
        lv = (np.arange(32) * 255 // 31).astype(np.int32)
        cen = np.stack(np.meshgrid(lv, lv, lv, indexing='ij'), -1).reshape(-1, 3)      # index = r << 10 | g << 5 | b
        lut = np.empty(len(cen), np.uint8)
        for s in range(0, len(cen), 4096):
            lut[s:s + 4096] = ((cen[s:s + 4096, None, :] - pal[None, :, :]) ** 2).sum(2).argmin(1)
        return lut

    def render(self, box, interactive):
        """(sixel, (w, h), info) for a box of pixels. interactive: a frame while the view changes (always full size, with the palette's table, so a frame replaces the last one only when it is done)."""
        t0 = time.perf_counter()
        k = min(box[0] / self.win, box[1] / self.hin)                  # pixels an inch has at the size that fits the box
        self.fig.set_dpi(max(15.0, k))
        for a, asp in zip(self.axes, self.aspects):
            a.view_init(elev=self.elev, azim=self.azim)
            a.set_box_aspect(asp, zoom=self.zoom)
        self.fig.canvas.draw()
        rgb = np.ascontiguousarray(np.asarray(self.fig.canvas.buffer_rgba())[:, :, :3])
        h, w, _ = rgb.shape
        if interactive and self.pal is not None:
            if self.lut is None:
                self.lut = self._lut()
            key = ((rgb[:, :, 0] >> 3).astype(np.uint16) << 10) | ((rgb[:, :, 1] >> 3).astype(np.uint16) << 5) | (rgb[:, :, 2] >> 3)
            buf, pal = self.lut[key].tobytes(), self.pal
        else:
            buf, pal, w, h = quantize(rgb, int(os.environ.get('CARBONIAN_MPLSIXEL_COLORS', '256')))
            self.pal, self.lut = pal, None
        data = encode_sixel(buf, w, h, pal)
        dt = time.perf_counter() - t0
        info = 'elev %.0f  azim %.0f  zoom %.1f  |  %.0f ms' % (self.elev, self.azim, self.zoom, dt * 1000)
        return data, (w, h), info


class Viewer:
    def __init__(self, pages):
        self.pages = pages
        self.i = 0
        self.scroll = 0
        self.dirty = True
        self.lines = {}                    # the glow lines of a text page, at the width they were made for
        self.msg = ''
        self.policy = Policy()
        self.session = set()               # hosts the user allowed for this run only
        self.once = set()                  # images the user allowed one by one
        self.fetched = {}                  # url -> the image's bytes, or ('error', why)
        self.out, self.opened = tty_fd()
        if self.out is None:
            self.out = 1
        self.grab = None                   # the 3D plot being turned (Grab3D), or None
        self.mouse_used = False            # the mouse was turned on at some point: reports may still be in flight at the exit
        self.drag = None                   # the mouse's last cell while a button is down
        self.spin = False                  # the plot turns by itself
        self.last_size = None              # the size of the last 3D frame: the screen is cleared when it changes

    def size(self):
        try:
            import fcntl
            rows, cols, xp, yp = struct.unpack('HHHH', fcntl.ioctl(self.out, termios.TIOCGWINSZ, b'\0' * 8))
        except (OSError, struct.error):
            rows, cols, xp, yp = 24, 80, 0, 0
        return rows, cols, xp, yp

    def status(self, rows, cols, info):
        # quiet: the page counter in the text colour, the rest and the keys in the palette's dim (ANSI bright black), no reverse bar
        info = info[:max(cols - 3, 10)]
        page, _, rest = info.partition('  ')
        return (b'\x1b[%d;1H\x1b[2K \x1b[1m%s\x1b[0m\x1b[90m  %s\x1b[0m\x1b[%d;1H\x1b[2K\x1b[90m %s\x1b[0m' %
                (rows - 1, page.encode(), rest.encode(), rows, self.keys_text().encode()))

    def keys_text(self):
        if self.grab is not None:
            return GRAB_KEYS
        return KEYS + ('   Enter: turn the 3D plot' if getattr(self.pages[self.i], 'fig3d', None) else '')

    def allowed(self, url):
        h = host_of(url)
        return (self.policy.remote == 'always' or h in self.policy.allow or h in self.session or url in self.once)

    def asking(self, p):
        """A page of an image on the web that is waiting for the user's answer."""
        return p.kind == 'remote' and p.url not in self.fetched and self.policy.remote != 'never' and not self.allowed(p.url)

    def note(self, rows, cols, lines, head):
        out = [b'\x1b[2J\x1b[H']
        for r, line in enumerate(lines):
            out.append(b'\x1b[%d;3H%s' % (3 + r, line.encode()))
        out.append(self.status(rows, cols, head))
        write_all(self.out, b''.join(out))

    def draw(self):
        rows, cols, xp, yp = self.size()
        p = self.pages[self.i]
        head = '%d/%d  %s' % (self.i + 1, len(self.pages), p.title)
        if self.msg:
            head += '  |  ' + self.msg
            self.msg = ''
        src = p.path if p.kind == 'image' else None
        if p.kind == 'remote':
            h = host_of(p.url)
            if self.policy.remote == 'never':
                return self.note(rows, cols, ['Images on the web are off (remote never in view.conf).', '', '  ' + p.url], head)
            if self.asking(p):
                return self.note(rows, cols, [
                    'This page wants an image from the web:', '', '  ' + p.url, '',
                    'Fetching it shows %s your address and that you opened this file.' % h,
                    'Nothing else is sent: no cookies, no referrer.', '',
                    '  y   fetch this image now',
                    '  s   allow %s for this session' % h,
                    '  a   allow %s always (adds `allow %s` to %s)' % (h, h, USER_CONF.replace(os.path.expanduser('~'), '~')),
                    '  n   not now (next page)'], head + '  |  asks first')
            if p.url not in self.fetched:
                self.note(rows, cols, ['fetching %s ...' % p.url], head)
                try:
                    self.fetched[p.url] = fetch_image(p.url, self.policy.limit)
                except Exception as e:        # the page says why
                    self.fetched[p.url] = ('error', str(getattr(e, 'reason', e)))
            got = self.fetched[p.url]
            if isinstance(got, tuple):
                return self.note(rows, cols, ['Could not fetch %s' % p.url, '', '  ' + got[1]], head + '  |  error')
            src = got
        out = [b'\x1b[2J\x1b[H']
        if src is not None:
            _, _, cw, ch, box = self.layout()      # the one place that works out the picture's box (and honours CARBONIAN_MPLSIXEL_PANE)
            try:
                if self.grab is not None and p.kind == 'image':
                    data, size, info = self.grab.render(box, False)
                else:
                    data, size, info = image_sixel(src, box)
            except Exception as e:       # an unreadable file: say so on the page
                out.append(b'\x1b[3;3H%s' % ('cannot read %s: %s' % (p.title, e)).encode())
                info = 'error'
            else:
                if os.environ.get('CARBONIAN_MPLSIXEL_PASSTHROUGH') == 'yes':
                    data = tmux_wrap(data)
                r0 = max(0, (box[1] - size[1]) // 2 // ch) + 1
                c0 = max(0, (box[0] - size[0]) // 2 // cw) + 1
                out.append(b'\x1b[%d;%dH' % (r0, c0) + data)
                self.last_size = size
            head += '  |  ' + info
        else:
            key = (self.i, cols)
            if key not in self.lines:
                self.lines = {key: glow_lines(p.md, cols)}
            lines = self.lines[key]
            room = rows - 2
            self.scroll = max(0, min(self.scroll, max(0, len(lines) - room)))
            for r, line in enumerate(lines[self.scroll:self.scroll + room]):
                out.append(b'\x1b[%d;1H%s\x1b[0m' % (r + 1, line.encode()))
            more = len(lines) - self.scroll - room
            head += '  |  lines %d-%d of %d%s' % (self.scroll + 1, min(self.scroll + room, len(lines)), len(lines),
                                                 '  (more below)' if more > 0 else '')
        out.append(self.status(rows, cols, head))
        write_all(self.out, b''.join(out))

    def move(self, d):
        j = max(0, min(self.i + d, len(self.pages) - 1))
        if j != self.i:
            self.i, self.scroll, self.dirty = j, 0, True

    # ---- the 3D mode ------------------------------------------------------------------------------------------

    def layout(self):
        rows, cols, xp, yp = self.size()
        cw, ch = (xp // cols, yp // rows) if xp and yp and rows and cols else (10, 20)
        box = (xp or cols * cw, (yp or rows * ch) - 2 * ch)
        try:                                    # CARBONIAN_MPLSIXEL_PANE=WxH (pixels) sets the picture's box, as it does for the backend
            w, h = os.environ['CARBONIAN_MPLSIXEL_PANE'].lower().split('x')
            box = (int(w), int(h))
        except (KeyError, ValueError):
            pass
        return rows, cols, cw, ch, box

    def frame3d(self, interactive):
        """A new frame of the 3D plot over the old one; the screen is cleared only when the frame's size changes."""
        rows, cols, cw, ch, box = self.layout()
        data, size, info = self.grab.render(box, interactive)
        out = []
        if size != self.last_size:
            out.append(b'\x1b[2J\x1b[H')
            self.last_size = size
        if os.environ.get('CARBONIAN_MPLSIXEL_PASSTHROUGH') == 'yes':
            data = tmux_wrap(data)
        r0 = max(0, (box[1] - size[1]) // 2 // ch) + 1
        c0 = max(0, (box[0] - size[0]) // 2 // cw) + 1
        out.append(b'\x1b[%d;%dH' % (r0, c0) + data)
        out.append(self.status(rows, cols, '%d/%d  %s  |  %s' % (self.i + 1, len(self.pages), self.pages[self.i].title, info)))
        write_all(self.out, b''.join(out))

    def grab_on(self):
        p = self.pages[self.i]
        path = getattr(p, 'fig3d', None) if p.kind == 'image' else None
        if not path:
            self.msg, self.dirty = 'not a 3D plot of carbonian-notebook (no .fig3d beside it)', True
            return
        try:
            self.grab = Grab3D(path)
        except Exception as e:
            self.msg, self.dirty = '3D: %s' % e, True
            return
        write_all(self.out, b'\x1b[?1002h\x1b[?1006h')      # the mouse: buttons and drags, in the SGR form
        self.mouse_used = True
        self.spin, self.drag, self.last_size = False, None, None
        self.frame3d(False)

    def grab_off(self):
        write_all(self.out, MOUSE_OFF)
        self.grab, self.spin, self.drag = None, False, None
        self.dirty = True

    def handle_grab(self, toks):
        """The keys and mouse events of one read while a 3D plot is grabbed: they are added up and one frame is drawn for all of them."""
        daz = delev = 0.0
        dzoom = 1.0
        changed = False
        for k in toks:
            if isinstance(k, tuple):
                _, b, x, y, pressed = k
                if b in (64, 65):                                  # the wheel
                    dzoom *= 1.1 if b == 64 else 1 / 1.1
                    changed = True
                elif b == 0 and pressed:
                    self.drag = (x, y)
                elif b == 32 and pressed and self.drag is not None:   # a drag with the left button down
                    daz -= (x - self.drag[0]) * 2.5
                    delev += (self.drag[1] - y) * 3.0
                    self.drag = (x, y)
                    changed = True
                elif not pressed:
                    self.drag = None
                continue
            if k in (b'q', b'\x03', b'\x04'):
                return 'quit'
            if k in (b'\x1b', b'\r', b'\n'):
                self.grab_off()
                return None
            if k in (b'\x1b[C', b'l'):
                daz, changed = daz - 5.0, True
            elif k in (b'\x1b[D', b'h'):
                daz, changed = daz + 5.0, True
            elif k in (b'\x1b[A', b'k'):
                delev, changed = delev + 5.0, True
            elif k in (b'\x1b[B', b'j'):
                delev, changed = delev - 5.0, True
            elif k in (b'+', b'='):
                dzoom, changed = dzoom * 1.1, True
            elif k in (b'-', b'_'):
                dzoom, changed = dzoom / 1.1, True
            elif k == b'r':
                self.grab.reset()
                changed = True
            elif k == b'a':
                self.spin = not self.spin
        if changed:
            self.grab.turn(daz, delev, dzoom)
            self.frame3d(True)
        return None

    # ---- the keys of a page ---------------------------------------------------------------------------------------

    def handle(self, k):
        """One key outside the 3D mode. True: leave."""
        if k in (b'q', b'\x03', b'\x04', b'\x1b'):
            return True
        p = self.pages[self.i]
        rows = self.size()[0]
        room = max(1, rows - 2)
        if self.asking(p) and k in (b'y', b's', b'a'):
            h = host_of(p.url)
            if k == b's':
                self.session.add(h)
            elif k == b'a':
                try:
                    self.policy.remember(h)
                except OSError:
                    self.session.add(h)          # could not write the file: this run only
            else:
                self.once.add(p.url)             # this image only
            self.dirty = True
        elif k in (b'\r', b'\n'):
            self.grab_on()
        elif k in (b'\x1b[C', b'n'):
            self.move(1)
        elif k in (b'\x1b[D', b'p'):
            self.move(-1)
        elif k == b'g':
            self.i, self.scroll, self.dirty = 0, 0, True
        elif k == b'G':
            self.i, self.scroll, self.dirty = len(self.pages) - 1, 0, True
        elif p.kind == 'text' and k in (b'j', b'\x1b[B'):
            self.scroll, self.dirty = self.scroll + 1, True
        elif p.kind == 'text' and k in (b'k', b'\x1b[A'):
            self.scroll, self.dirty = max(0, self.scroll - 1), True
        elif p.kind == 'text' and k in (b' ', b'\x1b[6~'):
            key = (self.i, self.size()[1])
            total = len(self.lines.get(key, []))
            if self.scroll + room >= total:
                self.move(1)
            else:
                self.scroll, self.dirty = self.scroll + room, True
        elif p.kind == 'text' and k in (b'b', b'\x1b[5~'):
            self.scroll, self.dirty = max(0, self.scroll - room), True
        elif k in (b' ', b'\x1b[6~', b'\x1b[B', b'j'):
            self.move(1)
        elif k in (b'b', b'\x1b[5~', b'\x1b[A', b'k'):
            self.move(-1)
        return False

    def run(self):
        fd = 0
        old_attr = termios.tcgetattr(fd)
        old_winch = signal.signal(signal.SIGWINCH, lambda *a: setattr(self, 'dirty', True))
        old_term = signal.signal(signal.SIGTERM, lambda *a: sys.exit(143))   # a kill still goes through the finally below
        old_hup = signal.signal(signal.SIGHUP, lambda *a: sys.exit(129))
        try:
            tty.setcbreak(fd)
            write_all(self.out, b'\x1b[?1049h\x1b[?25l')
            while True:
                if self.dirty:
                    self.dirty = False
                    time.sleep(0.12)           # a resize comes in bursts: draw once it settles
                    if self.dirty:
                        continue
                    self.draw()
                wait = 0.2
                if self.grab is not None:
                    wait = 0.005 if self.spin else 0.2
                if not select.select([fd], [], [], wait)[0]:
                    if self.grab is not None:
                        if self.spin:
                            self.grab.turn(daz=-2.5)
                            self.frame3d(True)
                    continue
                data = os.read(fd, 4096)
                if data == b'\x1b' and select.select([fd], [], [], 0.05)[0]:
                    data += os.read(fd, 4096)
                if self.grab is not None:
                    if self.handle_grab(tokens(data)) == 'quit':
                        break
                    continue
                if any(self.handle(k) for k in tokens(data) if not isinstance(k, tuple)):
                    break
        finally:
            write_all(self.out, MOUSE_OFF + b'\x1b[?25h\x1b[?1049l')
            if self.mouse_used:
                # reports the terminal sent before it saw the mode turned off are still on their way: read them here, or the shell
                # prompt gets them as typed text (",,,,", "/0 00.52/")
                for _ in range(40):
                    if not select.select([fd], [], [], 0.06)[0]:
                        break
                    os.read(fd, 4096)
                termios.tcflush(fd, termios.TCIFLUSH)
            termios.tcsetattr(fd, termios.TCSADRAIN, old_attr)
            signal.signal(signal.SIGWINCH, old_winch)
            signal.signal(signal.SIGTERM, old_term)
            signal.signal(signal.SIGHUP, old_hup)
            if self.opened:
                os.close(self.out)


def main(argv):
    if not argv or argv[0] in ('-h', '--help'):
        print(__doc__.strip())
        return 0 if argv else 2
    pages = pages_of(argv)
    if not pages:
        return 1
    if not (os.isatty(0) and os.isatty(1)) and tty_fd()[0] is None:
        for p in pages:
            print(p.title)
        return 0
    Viewer(pages).run()
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
