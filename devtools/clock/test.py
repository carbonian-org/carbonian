#!/usr/bin/env python3
"""Tests carbonian-clock's binary (the factory's gate runs it, under qemu for a foreign port): the frames of --once at a
fixed time, in the large, small and plain sizes, 12 h, the user's clock.conf; then the loop against a fake compositor
socket: it ticks while the panel is shown, writes nothing while it is hidden, draws at once when the panel opens, keeps
its timer without a socket or with a shell that has no `watch`, and ends on SIGTERM.
Usage: test.py [PATH-TO-carbonian-clock]"""
import calendar, os, shutil, signal, socket, subprocess, sys, tempfile, threading, time
HERE = os.path.dirname(os.path.abspath(__file__))
BUILT = os.path.join(HERE, 'target', 'release', 'carbonian-clock')
CLOCK = sys.argv[1] if len(sys.argv) > 1 else BUILT if os.path.exists(BUILT) else '/usr/bin/carbonian-clock'
work = tempfile.mkdtemp(prefix='clock.')
cfg = os.path.join(work, 'cfg')
BASE = dict(os.environ, TZ='UTC', LC_ALL='C', XDG_CONFIG_HOME=cfg, HOME=work)
NOW = calendar.timegm((2026, 10, 31, 21, 7, 5))   # a Saturday
# every key on the command line, so that the factory's own /etc/carbonian/clock.conf (if any) cannot change a frame
KEYS = ['--format', '24h', '--seconds', 'no', '--date', 'yes', '--date-format', '%a %-d %b', '--size', 'auto', '--color', 'accent']
ok = True


def check(name, cond, detail=''):
    global ok
    print('%-58s %s' % (name, 'ok' if cond else 'FAIL'))
    if not cond and detail:
        print(detail)
    ok = ok and cond


def once(cols, rows, *args, keys=True):
    env = dict(BASE, COLUMNS=str(cols), LINES=str(rows), CARBONIAN_CLOCK_NOW=str(NOW))
    r = subprocess.run([CLOCK, '--once', *(KEYS if keys else []), *args], env=env, capture_output=True, text=True, timeout=60)
    return r.stdout


LARGE = '''\
 ▄████▄  ▄███        ▄████▄  ██████
     ██    ██    ██  ██  ██      ██
 ▄████▀    ██        ██  ██      ██
 ██        ██    ██  ██  ██      ██
 ██████  ██████      ▀████▀      ██

             Sat 31 Oct
'''
SMALL = '''\
 ▀▀█ ▄█  ▄ █▀█ ▀▀█
 █▀▀  █  ▄ █ █   █
 ▀▀▀ ▀▀▀   ▀▀▀   ▀
'''
for name, got, want in [
    ('--once, 36 x 8: the large digits and the date', once(36, 8), LARGE),
    ('--once, 20 x 3: the small digits, no room for the date', once(20, 3), SMALL),
    ('--once, 10 x 2: the plain text and the date', once(10, 2), '  21:07\nSat 31 Oct\n'),
    ('--once, 12 h, seconds, no date, text', once(20, 2, '--format', '12h', '--seconds', 'yes', '--date', 'no', '--size', 'text'),
     '     9:07:05 pm\n'),
]:
    check(name, got == want, 'got:\n%s\nwanted:\n%s' % (got, want))
f = once(36, 8, '--date-format', '%A %d/%m/%Y')
check('--once, a date-format', f.rstrip('\n').endswith('Saturday 31/10/2026'), f)
os.makedirs(os.path.join(cfg, 'carbonian'))
with open(os.path.join(cfg, 'carbonian', 'clock.conf'), 'w') as fh:
    fh.write("# the user's file\nseconds yes\nsize text\ndate no\nsize bogus\n")
got = once(20, 2, keys=False)
check("the user's clock.conf (a bad value ignored)", got == '      21:07:05\n', got)
got = once(20, 2, '--seconds', 'no', keys=False)
check('the command line wins over clock.conf', got == '       21:07\n', got)
os.remove(os.path.join(cfg, 'carbonian', 'clock.conf'))

# the loop, against a fake compositor
sock = os.path.join(work, 'shell.sock')
state = {'text': b'ok session drawer=0 widgets=1 quick=0 launcher=0 overview=0 hotspot=0 monitor=0\n', 'legacy': False}
srv = socket.socket(socket.AF_UNIX)
srv.bind(sock)
srv.listen(4)
watchers = []


def set_widgets(shown):
    state['text'] = state['text'].replace(b'widgets=%d' % (not shown), b'widgets=%d' % shown)
    for c in list(watchers):
        try:
            c.sendall(state['text'])
        except OSError:
            watchers.remove(c)


def serve():
    while True:
        try:
            c, _ = srv.accept()
        except OSError:
            return
        if c.recv(64).startswith(b'watch') and not state['legacy']:
            c.sendall(state['text'])
            watchers.append(c)
        else:
            c.sendall(b'error: unknown verb\n' if state['legacy'] else state['text'])
            c.close()


threading.Thread(target=serve, daemon=True).start()


class Run:
    """The clock with its output in a pipe; frames counts its synchronized updates."""
    def __init__(self, *args, **env):
        e = dict(BASE, COLUMNS='40', LINES='8', CARBONIAN_SHELL_SOCK=sock)
        e.update(env)
        self.p = subprocess.Popen([CLOCK, *KEYS, '--seconds', 'yes', *args], env=e, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE)
        self.frames = 0
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        while True:
            b = self.p.stdout.read1(65536)
            if not b:
                return
            self.frames += b.count(b'\x1b[?2026h')

    def count(self, seconds):
        a = self.frames
        time.sleep(seconds)
        return self.frames - a

    def end(self):
        self.p.send_signal(signal.SIGTERM)
        try:
            return self.p.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.p.kill()
            return None


r = Run('--panel', 'widgets')
time.sleep(1.5)
n = r.count(3.2)
check('shown: a frame a second with seconds on', n >= 3, 'frames: %d' % n)
set_widgets(0)
time.sleep(0.8)
n = r.count(3.5)
check('hidden: nothing drawn', n == 0, 'frames: %d' % n)
set_widgets(1)
n = r.count(0.6)
check('shown again: drawn at once', n >= 1, 'frames: %d' % n)
check('ends on SIGTERM', r.end() == 0)

state['legacy'] = True
r = Run('--panel', 'widgets')
time.sleep(1.5)
check('a shell without watch: the timer alone', r.count(3.2) >= 3)
r.end()
state['legacy'] = False
r = Run('--panel', 'widgets', CARBONIAN_SHELL_SOCK=os.path.join(work, 'none.sock'))
time.sleep(1.5)
check('no socket: the timer alone', r.count(3.2) >= 3)
r.end()
set_widgets(0)
r = Run()
time.sleep(1.5)
check('no --panel: the panels do not matter', r.count(3.2) >= 3)
r.end()

srv.close()
shutil.rmtree(work, ignore_errors=True)
sys.exit(0 if ok else 1)
