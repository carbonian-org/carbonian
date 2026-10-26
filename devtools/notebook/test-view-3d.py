"""Drives carbonian-view in a pseudo-terminal through the 3D mode: Enter, arrows, mouse drag, wheel, zoom, reset, spin, Esc, and the pages again.
Usage: test-view-3d.py RUNDIR [carbonian_view.py], RUNDIR being the folder a run of pnb left (c03_01.png + c03_01.fig3d, c04_01.png, c05_01.png).
"""
import os, pty, sys, time, select, fcntl, termios, struct, re, hashlib, signal
D = sys.argv[1]
VIEW = sys.argv[2] if len(sys.argv) > 2 else '/usr/lib/carbonian/notebook/carbonian_view.py'
files = [D + '/c03_01.png', D + '/c04_01.png', D + '/c05_01.png']
pid, fd = pty.fork()
if pid == 0:
    os.environ['TERM'] = 'xterm-256color'; os.environ.pop('TMUX', None)
    os.execvp('python3', ['python3', VIEW] + files)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 45, 160, 1600, 900))
os.kill(pid, signal.SIGWINCH)
buf = b''
def pump(t=0.6):
    global buf
    end = time.time() + t; got = b''
    while time.time() < end:
        if select.select([fd], [], [], 0.05)[0]:
            try: d = os.read(fd, 1 << 20)
            except OSError: break
            got += d
    buf += got; return got
def frames(b): return [hashlib.md5(m).hexdigest()[:6] for m in re.findall(rb'\x1bP0;1;0q.*?\x1b\\', b, re.S)]
def status(b):
    s = re.findall(rb'\x1b\[\d+;1H\x1b\[2K \x1b\[1m([^\x1b]*)\x1b\[0m\x1b\[90m  ([^\x1b]*)', b)
    return (s[-1][0].decode(), s[-1][1].decode()[:70]) if s else None
def keyline(b):
    m = re.findall(rb'\x1b\[90m ([^\x1b]*)\x1b\[0m', b); return m[-1].decode()[:60] if m else None
pump(3.0); g = pump(0.3)
print('1) opened on page 1; status', status(buf), '| keys:', keyline(buf))
os.write(fd, b'\n'); g = pump(2.0); f = frames(g)
print('2) Enter  -> frames', len(f), '| status', status(g), '| keys:', keyline(g))
os.write(fd, b'\x1b[C\x1b[C\x1b[C'); g = pump(1.5); f = frames(g)
print('3) 3x Right in one write -> frames %d (coalesced, then the full-size one), distinct %d | status %s' % (len(f), len(set(f)), status(g)))
os.write(fd, b'\x1b[A'); g = pump(1.2); print('4) Up    -> frames %d | %s' % (len(frames(g)), status(g)[1][:40] if status(g) else None))
os.write(fd, b'+'); g = pump(1.0); print('5) +     -> frames %d | %s' % (len(frames(g)), status(g)[1][:40] if status(g) else None))
os.write(fd, b'\x1b[<0;80;20M'); pump(0.2)
for x in (82, 86, 90, 95): os.write(fd, b'\x1b[<32;%d;20M' % x)
os.write(fd, b'\x1b[<0;95;20m'); g = pump(1.5); print('6) mouse drag 15 cells -> frames %d | %s' % (len(frames(g)), status(g)[1][:40] if status(g) else None))
os.write(fd, b'\x1b[<64;80;20M\x1b[<64;80;20M'); g = pump(1.2); print('7) wheel x2 -> frames %d | %s' % (len(frames(g)), status(g)[1][:40] if status(g) else None))
os.write(fd, b'r'); g = pump(1.2); print('8) r reset -> %s' % (status(g)[1][:40] if status(g) else None))
os.write(fd, b'a'); g = pump(1.5); n1 = len(frames(g)); os.write(fd, b'a'); g2 = pump(1.0)
print('9) a spin for 1.5 s -> frames %d | spin off, then the full frame: %d' % (n1, len(frames(g2))))
os.write(fd, b'\x1b'); g = pump(1.0); print('10) Esc (let go) -> keys:', keyline(g), '| frames', len(frames(g)))
os.write(fd, b'\x1b[C'); g = pump(1.5); print('11) Right after Esc -> page:', status(g)[0] if status(g) else None, '(the arrows change pages again)')
os.write(fd, b'\x1b[D'); g = pump(1.0); os.write(fd, b'\n'); g = pump(1.5); print('12) back on page 1 and Enter again -> frames', len(frames(g)))
os.write(fd, b'q'); pump(0.8)
try: os.waitpid(pid, os.WNOHANG)
except Exception: pass
print('mouse tracking turned off at the end:', b'\x1b[?1002l' in buf)
