#!/usr/bin/env python3
"""carbonian-view: images and Markdown in the terminal, drawn with sixel (foot, tmux 3.8).

    carbonian-view FILE [FILE...]

An image (png, jpg, gif, webp, bmp, tiff) is one page, fitted to the window keeping its proportion. A Markdown file is
a run of pages: the text drawn by glow in the palette's colours, and each local image of the file (`![alt](path)`) on a
page of its own, where it would be. The pages are shown on the alternate screen, like `less`, so nothing enters tmux's
scrollback; the page is drawn again when the pane is resized.

Keys: Right, n: next page; Left, p: previous; Down, j / Up, k: a line of text; Space, PgDn / b, PgUp: a screen of
text (Space goes on to the next page at the end); g, G: first, last; q, Esc: leave.
Needs python3-pil and python3-numpy; glow for Markdown (without it the text is shown as it is).
"""
import os
import re
import select
import signal
import struct
import subprocess
import sys
import termios
import time
import tty

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from carbonian_sixel import encode_sixel, pane_pixels, quantize, tmux_wrap, tty_fd, write_all  # noqa: E402

IMAGE_EXT = ('.png', '.jpg', '.jpeg', '.gif', '.webp', '.bmp', '.tif', '.tiff')
IMG_MD = re.compile(r'!\[([^\]]*)\]\(\s*([^)\s]+)(?:\s+"[^"]*")?\s*\)')
KEYS = 'left/right: page   j/k, space/b: text   g/G: first/last   q: leave'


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
        if '://' in ref or not os.path.isfile(local):
            continue                              # a link or a missing file stays in the text
        chunk = text[pos:m.start()]
        if chunk.strip():
            pages.append(Page('text', '%s (text %d)' % (os.path.basename(path), len(pages) + 1), md=chunk))
        pages.append(Page('image', m.group(1) or os.path.basename(ref), path=local))
        pos = m.end()
        n += 1
    if text[pos:].strip() or not pages:
        pages.append(Page('text', os.path.basename(path), md=text[pos:]))
    return pages


def pages_of(files):
    pages = []
    for f in files:
        low = f.lower()
        if low.endswith(('.md', '.markdown')):
            pages += md_pages(f)
        elif low.endswith(IMAGE_EXT):
            pages.append(Page('image', os.path.basename(f), path=f))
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
    im = Image.open(path)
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
    buf, pal, w, h = quantize(np.ascontiguousarray(np.asarray(im)), int(os.environ.get('CARBONIAN_MPLSIXEL_COLORS', '256')))
    data = encode_sixel(buf, w, h, pal)
    kb = os.path.getsize(path) / 1024.0
    return data, (w, h), '%s  %dx%d px  %.0f KB  shown at %dx%d' % (fmt, size0[0], size0[1], kb, w, h)


class Viewer:
    def __init__(self, pages):
        self.pages = pages
        self.i = 0
        self.scroll = 0
        self.dirty = True
        self.lines = {}                    # the glow lines of a text page, at the width they were made for
        self.msg = ''
        self.out, self.opened = tty_fd()
        if self.out is None:
            self.out = 1

    def size(self):
        try:
            import fcntl
            rows, cols, xp, yp = struct.unpack('HHHH', fcntl.ioctl(self.out, termios.TIOCGWINSZ, b'\0' * 8))
        except (OSError, struct.error):
            rows, cols, xp, yp = 24, 80, 0, 0
        return rows, cols, xp, yp

    def status(self, rows, cols, info):
        return (b'\x1b[%d;1H\x1b[2K\x1b[7m %s \x1b[0m\x1b[%d;1H\x1b[2K %s' %
                (rows - 1, info[:max(cols - 3, 10)].encode(), rows, KEYS.encode()))

    def draw(self):
        rows, cols, xp, yp = self.size()
        p = self.pages[self.i]
        head = '%d/%d  %s' % (self.i + 1, len(self.pages), p.title)
        out = [b'\x1b[2J\x1b[H']
        if p.kind == 'image':
            cw, ch = (xp // cols, yp // rows) if xp and yp and rows and cols else (10, 20)
            box = (xp or cols * cw, (yp or rows * ch) - 2 * ch)
            try:
                data, size, info = image_sixel(p.path, box)
            except Exception as e:       # an unreadable file: say so on the page
                out.append(b'\x1b[3;3H%s' % ('cannot read %s: %s' % (p.path, e)).encode())
                info = 'error'
            else:
                if os.environ.get('CARBONIAN_MPLSIXEL_PASSTHROUGH') == 'yes':
                    data = tmux_wrap(data)
                r0 = max(0, (box[1] - size[1]) // 2 // ch) + 1
                c0 = max(0, (box[0] - size[0]) // 2 // cw) + 1
                out.append(b'\x1b[%d;%dH' % (r0, c0) + data)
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

    def run(self):
        fd = 0
        old_attr = termios.tcgetattr(fd)
        old_winch = signal.signal(signal.SIGWINCH, lambda *a: setattr(self, 'dirty', True))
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
                if not select.select([fd], [], [], 0.2)[0]:
                    continue
                k = os.read(fd, 8)
                if k == b'\x1b' and select.select([fd], [], [], 0.05)[0]:
                    k += os.read(fd, 8)
                if k in (b'q', b'\x03', b'\x04', b'\x1b'):
                    break
                p = self.pages[self.i]
                rows = self.size()[0]
                room = max(1, rows - 2)
                if k in (b'\x1b[C', b'n'):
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
        finally:
            write_all(self.out, b'\x1b[?25h\x1b[?1049l')
            termios.tcsetattr(fd, termios.TCSADRAIN, old_attr)
            signal.signal(signal.SIGWINCH, old_winch)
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
