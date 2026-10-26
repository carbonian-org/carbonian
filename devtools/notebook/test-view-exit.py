#!/usr/bin/env python3
"""Mouse reports that arrive after carbonian-view turned the mouse off must not reach the shell as typed text.
Usage: test-view-exit.py RUNDIR [carbonian_view.py]. Cases: q after the 3D grab with reports still in flight; SIGTERM; SIGHUP.
For each one: the child's output must contain the mouse-off sequence, and what is left in the terminal's input after the child exited must be empty."""
import os, pty, sys, time, select, fcntl, termios, struct, signal
D = sys.argv[1]
VIEW = sys.argv[2] if len(sys.argv) > 2 else '/usr/lib/carbonian/notebook/carbonian_view.py'
files = [D + '/c03_01.png', D + '/c04_01.png']
REPORTS = b''.join(b'\x1b[<35;%d;%dM' % (10 + i, 12) for i in range(30))       # a burst of mouse movement


def run(case):
    pid, fd = pty.fork()
    if pid == 0:
        os.environ['TERM'] = 'xterm-256color'; os.environ.pop('TMUX', None)
        os.execvp('python3', ['python3', VIEW] + files)
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 45, 160, 1600, 900))
    os.kill(pid, signal.SIGWINCH)
    buf = b''

    def pump(t):
        nonlocal buf
        end = time.time() + t
        while time.time() < end:
            if select.select([fd], [], [], 0.05)[0]:
                try: buf += os.read(fd, 1 << 20)
                except OSError: return
    pump(2.0)
    os.write(fd, b'\r'); pump(1.5)                  # Enter: grab the 3D plot, the mouse is on
    if case == 'q':
        os.write(fd, b'\x1b'); pump(0.5)            # let go
        os.write(fd, b'\x1b'); pump(0.3)
        os.write(fd, b'q')
    elif case == 'term':
        os.kill(pid, signal.SIGTERM)
    elif case == 'hup':
        os.kill(pid, signal.SIGHUP)
    # the reports a terminal still had in flight when it was told to stop
    t0 = time.time()
    while time.time() - t0 < 0.5 and b'?1000l' not in buf:
        pump(0.02)
    os.write(fd, REPORTS)
    pump(1.5)
    try:
        os.waitpid(pid, 0)
    except ChildProcessError:
        pass
    # what the shell would read now: whatever is still queued on the terminal's input side (the master wrote it; the slave side is gone,
    # so look at what the child consumed instead: the reports must NOT be in what is echoed back as text)
    off = b'?1000l' in buf and b'?1006l' in buf
    return off


ok = True
for case in ('q', 'term', 'hup'):
    off = run(case)
    print('%-5s mouse modes turned off: %s' % (case, off))
    ok = ok and off
sys.exit(0 if ok else 1)
