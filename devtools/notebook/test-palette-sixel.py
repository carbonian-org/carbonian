#!/usr/bin/env python3
"""A palette change must not turn the sixel pictures on screen into text.

`carbonian-palette set` recolours the terminals by writing OSC sequences into each tmux client's tty and tells tmux to source the new colours, which makes tmux send its
screen again, sixel pictures included. An OSC that lands inside a picture's DCS ends it there (the ESC), and the rest of the data is printed as text. This test runs a tmux
client in a pty with a big sixel on its screen, waits until tmux is idle, and does the two things in each order while reading what the client writes: ESC inside a DCS means a
broken picture. Usage: test-palette-sixel.py   (needs tmux, python3-pil, numpy; it uses carbonian_view's sixel encoder). Exit 0 when the order carbonian-palette uses
(OSC, then source-file) never breaks a picture; the old order is shown for comparison and is expected to break it."""
import os, pty, sys, time, select, fcntl, termios, struct, subprocess, signal, tempfile, threading
sys.path.insert(0, '/usr/lib/carbonian/notebook')
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'branding', 'carbonian-notebook', 'usr', 'lib', 'carbonian', 'notebook'))
import numpy as np
from PIL import Image
import carbonian_view as cv

work = tempfile.mkdtemp(prefix='palette-sixel.')
sock = os.path.join(work, 'tmux.sock')
rng = np.random.default_rng(1)
y, x = np.mgrid[0:900, 0:1500]
img = np.stack([(x * 255 // 1500), (y * 255 // 900), ((x + y) * 255 // 2400)], -1).astype(np.uint8)
img = np.clip(img + rng.integers(0, 40, img.shape, dtype=np.uint8) // 2, 0, 255).astype(np.uint8)
Image.fromarray(img).save(os.path.join(work, 'pic.png'))
data, _, _ = cv.image_sixel(os.path.join(work, 'pic.png'), (1500, 900))
open(os.path.join(work, 'pic.sixel'), 'wb').write(data)
OSC = b''.join(b'\x1b]4;%d;#%06x\x07' % (i, (i * 997) & 0xffffff) for i in range(16)) + b'\x1b]10;#c3d0c6\x07\x1b]11;#0c1310\x07'
for n, c in (('a', 'red'), ('b', 'blue')):
    open(os.path.join(work, n + '.conf'), 'w').write('set -g status-style bg=%s\nset -ga terminal-features ",*:sixel"\n' % c)


def tm(*a):
    try:
        return subprocess.run(['tmux', '-S', sock] + list(a), capture_output=True, text=True, timeout=8)
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(a, 1, '', '')


def run(order):
    pid, fd = pty.fork()
    if pid == 0:
        os.environ['TERM'] = 'xterm-256color'; os.environ.pop('TMUX', None)
        os.chdir(work)
        os.execvp('tmux', ['tmux', '-S', sock, '-f', os.path.join(work, 'a.conf'), 'new-session', '-s', 'r', 'sh -c "cat pic.sixel; sleep 60"'])
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 45, 160, 1600, 990))
    buf = b''

    def pump(t):
        nonlocal buf
        end = time.time() + t
        while time.time() < end:
            if select.select([fd], [], [], 0.02)[0]:
                try: buf += os.read(fd, 1 << 20)
                except OSError: return
    pump(4)
    last, quiet = len(buf), 0.0
    while quiet < 2.0:                          # tmux idle: the state a palette change finds
        pump(0.25)
        quiet = quiet + 0.25 if len(buf) == last else 0.0
        last = len(buf)
    mark = len(buf)
    tty = tm('list-clients', '-F', '#{client_tty}').stdout.split()[0]

    def act():
        if order == 'source-file, then OSC':
            tm('source-file', os.path.join(work, 'b.conf'))
        with open(tty, 'wb', buffering=0) as t:
            t.write(OSC)
        if order != 'source-file, then OSC':
            tm('source-file', os.path.join(work, 'b.conf'))
    th = threading.Thread(target=act); th.start()
    pump(5)
    th.join(timeout=5)
    stream = buf[mark:]
    inside, broken, i = False, 0, 0
    while i < len(stream):
        if not inside and stream[i:i + 2] == b'\x1bP':
            inside = True; i += 2; continue
        if inside and stream[i] == 0x1b:
            if stream[i + 1:i + 2] == b'\\': inside = False; i += 2; continue
            broken += 1; inside = False
        i += 1
    os.kill(pid, signal.SIGTERM); tm('kill-server'); time.sleep(0.3)
    return broken


ok = True
for order, must_be_clean in (('source-file, then OSC', False), ('OSC, then source-file', True)):
    broken = sum(run(order) for _ in range(2))
    print('%-24s: %d broken pictures in 2 runs%s' % (order, broken, '' if not must_be_clean else ('  (must be 0)' if broken else '  ok')))
    if must_be_clean and broken:
        ok = False
import shutil
shutil.rmtree(work, ignore_errors=True)
sys.exit(0 if ok else 1)
