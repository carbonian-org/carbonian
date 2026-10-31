#!/usr/bin/env python3
"""palette-sweep: which programs follow the terminal's palette, and which draw colours of their own.

    sweep.py                      run every case, print a table
    sweep.py --list               list the cases (label, kind, group)
    sweep.py ls btop 'git log'    only these cases (labels, exact)
    sweep.py --group rice         only a group (shell, system, rice, carbonian, manual, tmux)
    sweep.py --show btop          also print what the case's screen showed (--raw: and the stream, escapes visible)
    sweep.py --json out.json      write the full result (colours, pairs, text sample) to a file
    sweep.py --markdown           print the table as Markdown (for docs/palette-behaviour.md)
    sweep.py --palette NAME       judge against NAME instead of the one in /etc/carbonian/palette
    sweep.py --static             also scan the Carbonian scripts and binaries for escape codes (no running)
    sweep.py --jobs N             cases run N at a time (default 4)

What it does. Every case is a command line. The line runs in a throw-away HOME, in a pty (a program that prints
and exits) or in a private tmux server on its own socket (a full-screen program), as an interactive zsh would run
it, so the aliases and the environment of carbonian-zsh (colors.sh: GREP_COLORS, EZA_COLORS, BAT_THEME, SKIM_DEFAULT_OPTIONS, FZF...)
are in force. For the tmux cases a client is attached in a pty and its output stream is what is read: that is
what foot would receive (the client answers the colour and device queries as foot does, with the palette's
colours), tmux's own bar and borders included (the private server reads /etc/tmux.conf without the
run-shell lines, so it starts nothing: no tray, no notify daemon).

The stream is parsed as a terminal would: SGR sequences update a (foreground, background) state, and every run of
text is counted under the state it was drawn in. A colour is one of
  ANSI    slots 0-15 (30-37, 90-97, 40-47, 100-107, 38;5;N and 48;5;N with N < 16): follows any palette;
  256     N >= 16: a fixed colour (the cube 16-231 or the grey ramp 232-255), the palette does not move it;
  24-bit  38;2;r;g;b: fixed, UNLESS the value is one of the palette's own (its [ansi] and [tones] hexes, or a
          mix of two of them, as btop's gradients are): then the program is fed by the palette and follows it.
Verdicts: FOLLOWS (ANSI only), FOLLOWS (generated: 24-bit equal to the current palette's hexes), STALE (24-bit
hexes of another palette than the current one), PARTIAL (ANSI plus fixed), FIXED, ATTRS (bold/reverse/underline
and no colour), NONE (no styling at all). A fixed colour drawn on the palette's background (or the palette's text
colour on a fixed background, or two fixed colours) whose WCAG contrast (branding/palette/contrast.py's formula)
is under 3 is listed as low contrast.

Changes nothing: it only reads (/etc/carbonian, /usr/share/carbonian, /var/lib/carbonian/palette) and writes under
/tmp/palette-sweep-UID/ (the throw-away HOME, sample files, a private git repo, the tmux conf). Never touches the
user's tmux server, the shell session, or the network. Needs: python3 (stdlib only), tmux, zsh.
Not seen by a capture: colours drawn only after input the case does not send, colours chosen from the terminal
type (TERM=foot, COLORTERM=truecolor are set as foot sets them), the user's own program configs in their home.
"""
import argparse, concurrent.futures as cf, fcntl, json, os, pty, re, select, shutil, struct, subprocess, sys
import termios, time, tomllib

UID = os.getuid()
WORK = f'/tmp/palette-sweep-{UID}'
HOME = f'{WORK}/home'
SAMPLE = f'{WORK}/sample'
PALDIR = '/usr/share/carbonian/palettes'
TERMC = 'foot'

# ----------------------------------------------------------------------------------------------------------
# palettes

def load_palettes():
    pals = {}
    for f in sorted(os.listdir(PALDIR)):
        if f.endswith('.toml'):
            with open(os.path.join(PALDIR, f), 'rb') as fh:
                pals[f[:-5]] = tomllib.load(fh)
    return pals

def current_name():
    try:
        return open('/etc/carbonian/palette').read().split()[0]
    except (OSError, IndexError):
        return 'lilac'

def hexrgb(h):
    h = h.lstrip('#')
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))

def rgbhex(c):
    return '#%02x%02x%02x' % tuple(c)

def lin(c):
    c /= 255
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

def lum(c):
    r, g, b = (lin(x) for x in c)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b

def ratio(a, b):
    la, lb = lum(a), lum(b)
    return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)

ANSI_ORDER = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white', 'bright_black', 'bright_red',
              'bright_green', 'bright_yellow', 'bright_blue', 'bright_magenta', 'bright_cyan', 'bright_white']

class Pal:
    def __init__(self, name, pals):
        self.name = name
        p = pals[name]
        self.slots = [hexrgb(p['ansi'][k]) for k in ANSI_ORDER]
        self.tones = {k: hexrgb(v) for k, v in p.get('tones', {}).items()}
        self.bg, self.fg = self.slots[0], self.slots[7]
        self.own = {rgbhex(c): f'ansi {i}' for i, c in enumerate(self.slots)}
        self.own.update({rgbhex(c): 'tone ' + k for k, c in self.tones.items()})
        self.others = {}
        for n, q in pals.items():
            if n == name:
                continue
            for i, k in enumerate(ANSI_ORDER):
                self.others.setdefault(q['ansi'][k].lower(), []).append(n)
            for k, v in q.get('tones', {}).items():
                self.others.setdefault(v.lower(), []).append(n)
        self.pts = [hexrgb(h) for h in self.own]

    def mixed(self, c):
        """True when c lies (within rounding) on the straight line between two of the palette's colours."""
        for i, a in enumerate(self.pts):
            for b in self.pts[i + 1:]:
                d = [b[k] - a[k] for k in range(3)]
                dd = sum(x * x for x in d)
                t = 0 if dd == 0 else max(0, min(1, sum((c[k] - a[k]) * d[k] for k in range(3)) / dd))
                if sum((a[k] + t * d[k] - c[k]) ** 2 for k in range(3)) <= 9:
                    return True
        return False

CUBE = [0, 95, 135, 175, 215, 255]

def x256(n):
    if n < 232:
        n -= 16
        return (CUBE[n // 36], CUBE[(n // 6) % 6], CUBE[n % 6])
    g = 8 + 10 * (n - 232)
    return (g, g, g)

def x256name(n):
    if n < 232:
        n -= 16
        return f'cube {n // 36},{(n // 6) % 6},{n % 6}'
    return f'grey {n - 232 + 1}/24'

# ----------------------------------------------------------------------------------------------------------
# the stream: a small terminal that only follows the colours

TOK = re.compile(r'\x1b\[([0-9;:?<=> ]*)([@-~])|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[P_^X].*?\x1b\\|\x1b[()%*+][ -~]|\x1b[ -~]|(.)', re.S)

class Scan:
    def __init__(self, pal):
        self.pal = pal
        self.n = {'ansi': 0, 'x256': 0, 'true': 0}
        self.attrs = set()
        self.x256 = {}       # index -> uses
        self.true = {}       # hex -> uses
        self.runs = {}       # (fg, bg) effective colours as ('a',n)|('x',n)|('t',r,g,b)|None -> visible chars
        self.chars = 0

    def feed(self, text):
        fg = bg = None
        rev = False
        for m in TOK.finditer(text):
            if m.group(2) == 'm':
                p = [x for x in re.split('[;:]', m.group(1)) if x != ''] or ['0']
                if m.group(1).startswith(('?', '<', '=', '>')):
                    continue
                i = 0
                while i < len(p):
                    try:
                        v = int(p[i])
                    except ValueError:
                        i += 1
                        continue
                    if v == 0:
                        fg = bg = None; rev = False
                    elif v in (1, 2, 3, 4, 5, 9, 53):
                        self.attrs.add({1: 'bold', 2: 'dim', 3: 'italic', 4: 'underline', 5: 'blink', 9: 'strike', 53: 'over'}[v])
                    elif v == 7:
                        rev = True; self.attrs.add('reverse')
                    elif v == 27:
                        rev = False
                    elif v == 39:
                        fg = None
                    elif v == 49:
                        bg = None
                    elif 30 <= v <= 37 or 90 <= v <= 97 or 40 <= v <= 47 or 100 <= v <= 107:
                        slot = v - 30 if v < 40 else v - 40 if v < 90 else v - 82 if v < 100 else v - 92
                        if 40 <= v <= 47 or 100 <= v <= 107:
                            bg = ('a', slot)
                        else:
                            fg = ('a', slot)
                        self.n['ansi'] += 1
                    elif v in (38, 48) and i + 1 < len(p):
                        col = None
                        if p[i + 1] == '5' and i + 2 < len(p):
                            c = int(p[i + 2]); col = ('a', c) if c < 16 else ('x', c); i += 2
                            if c < 16: self.n['ansi'] += 1
                            else:
                                self.n['x256'] += 1; self.x256[c] = self.x256.get(c, 0) + 1
                        elif p[i + 1] == '2' and i + 4 < len(p):
                            r, g, b = (int(x) for x in p[i + 2:i + 5])
                            col = ('t', r, g, b); i += 4
                            self.n['true'] += 1
                            h = rgbhex((r, g, b)); self.true[h] = self.true.get(h, 0) + 1
                        if col:
                            if v == 38: fg = col
                            else: bg = col
                    i += 1
                continue
            if m.group(3) is not None:
                ch = m.group(3)
                if ch in '\r\n\t\x07\x08\x0e\x0f\x00':
                    continue
                f, b = (bg, fg) if rev else (fg, bg)
                if ch == ' ' and b is None:
                    continue
                self.chars += 1
                self.runs[(f, b)] = self.runs.get((f, b), 0) + 1

    def rgb(self, c, default):
        if c is None:
            return default
        if c[0] == 'a':
            return self.pal.slots[c[1]]
        if c[0] == 'x':
            return x256(c[1])
        return (c[1], c[2], c[3])

    def fixed(self, c):
        """A colour the palette does not move: 256-colour N>=16, or 24-bit that is not the palette's own."""
        if c is None or c[0] == 'a':
            return False
        if c[0] == 'x':
            return True
        h = rgbhex(c[1:])
        return not (h in self.pal.own or self.pal.mixed(c[1:]))

    def low_contrast(self):
        out = {}
        for (f, b), n in self.runs.items():
            if n < 3 or not (self.fixed(f) or self.fixed(b)):
                continue
            fr, br = self.rgb(f, self.pal.fg), self.rgb(b, self.pal.bg)
            r = ratio(fr, br)
            if r < 3:
                out[(rgbhex(fr), rgbhex(br))] = (round(r, 2), n)
        return sorted(out.items(), key=lambda kv: -kv[1][1])[:6]

    def summary(self):
        pal = self.pal
        a, x, t = self.n['ansi'], len(self.x256), len(self.true)
        own, mixed, stale, fixed = [], [], {}, []
        for h in self.true:
            if h in pal.own:
                own.append(h)
            elif pal.mixed(hexrgb(h)):
                mixed.append(h)
            elif h in pal.others:
                stale[h] = pal.others[h]
            else:
                fixed.append(h)
        if a + self.n['x256'] + self.n['true'] == 0:
            verdict = 'ATTRS' if self.attrs - {'dim'} else 'NONE'
        elif x == 0 and not stale and not fixed:
            verdict = 'FOLLOWS (generated)' if t and not a else 'FOLLOWS (ANSI)' if not t else 'FOLLOWS (ANSI + generated)'
        elif stale and not x and not fixed:
            verdict = 'STALE (%s)' % '/'.join(sorted({n for v in stale.values() for n in v}))
        elif a == 0 and not own and not mixed:
            verdict = 'FIXED (256)' if x and not (stale or fixed) else 'FIXED (24-bit)' if not x else 'FIXED (256+24-bit)'
        else:
            verdict = 'PARTIAL'
        return {
            'verdict': verdict, 'ansi': a, 'x256_uses': self.n['x256'], 'true_uses': self.n['true'],
            'x256': {str(k): [x256name(k), rgbhex(x256(k)), v, round(ratio(x256(k), pal.bg), 2)] for k, v in sorted(self.x256.items())},
            'true_own': sorted(own), 'true_mixed': len(mixed), 'true_stale': stale, 'true_fixed': sorted(fixed),
            'attrs': sorted(self.attrs), 'chars': self.chars, 'low_contrast': [[f, b, r, n] for (f, b), (r, n) in self.low_contrast()],
        }

# ----------------------------------------------------------------------------------------------------------
# running things

def mkenv(extra=None):
    env = {k: v for k, v in os.environ.items() if k in ('PATH', 'LANG', 'LC_ALL', 'USER', 'LOGNAME')}
    env.update(HOME=HOME, TERM=TERMC, COLORTERM='truecolor', LANG='C.UTF-8', COLUMNS='100', LINES='30',
               XDG_RUNTIME_DIR=f'{WORK}/run', SHELL='/usr/bin/zsh', TASKDATA=f'{WORK}/task', TASKRC=f'{WORK}/taskrc',
               GIT_CONFIG_NOSYSTEM='', EDITOR='nvim', GIT_AUTHOR_NAME='t', GIT_AUTHOR_EMAIL='t@t', GIT_COMMITTER_NAME='t',
               GIT_COMMITTER_EMAIL='t@t', PAGER='less')
    env.pop('GIT_CONFIG_NOSYSTEM')
    env.update(extra or {})
    return env

def winsize(fd, rows=30, cols=100):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', rows, cols, 0, 0))

QUERY = re.compile(rb'\x1b\]4;(\d+);\?(?:\x07|\x1b\\)|\x1b\](10|11);\?(?:\x07|\x1b\\)|\x1b\[(>?)c|\x1b\[>q|\x1b\[\?996n|\x1b\[6n|\x1b\[5n')

def answer(fd, chunk, pal):
    """Answer the terminal queries foot would answer (colours of the palette, device attributes, version), so
    programs and tmux see a terminal that tells its colours, as the real one does."""
    def rgb(c):
        return 'rgb:%02x%02x/%02x%02x/%02x%02x' % (c[0], c[0], c[1], c[1], c[2], c[2])
    for m in QUERY.finditer(chunk):
        q = m.group(0)
        try:
            if m.group(1) is not None:
                os.write(fd, b'\x1b]4;%s;%s\x1b\\' % (m.group(1), rgb(pal.slots[int(m.group(1))] if int(m.group(1)) < 16 else x256(int(m.group(1)))).encode()))
            elif m.group(2) is not None:
                os.write(fd, b'\x1b]%s;%s\x1b\\' % (m.group(2), rgb(pal.fg if m.group(2) == b'10' else pal.bg).encode()))
            elif q == b'\x1b[c':
                os.write(fd, b'\x1b[?62;4;22c')
            elif q == b'\x1b[>c':
                os.write(fd, b'\x1b[>1;4000;0c')
            elif q == b'\x1b[>q':
                os.write(fd, b'\x1bP>|foot(1.21.0)\x1b\\')
            elif q == b'\x1b[?996n':
                os.write(fd, b'\x1b[?997;1n')
            elif q == b'\x1b[6n':
                os.write(fd, b'\x1b[10;10R')
            elif q == b'\x1b[5n':
                os.write(fd, b'\x1b[0n')
        except OSError:
            pass

def pty_run(argv, env, pal, timeout=6.0, steps=(), cwd=None):
    """Run argv on a pty; steps = [(seconds, bytes)] written to it. Returns the output as text."""
    pid, fd = pty.fork()
    if pid == 0:
        if cwd:
            os.chdir(cwd)
        os.execvpe(argv[0], argv, env)
    winsize(fd)
    out = b''
    t0 = time.time()
    steps = list(steps)
    done = False
    while time.time() - t0 < timeout:
        while steps and time.time() - t0 >= steps[0][0]:
            try:
                os.write(fd, steps.pop(0)[1])
            except OSError:
                pass
        r, _, _ = select.select([fd], [], [], 0.1)
        if r:
            try:
                d = os.read(fd, 65536)
            except OSError:
                break
            if not d:
                break
            out += d
            answer(fd, d, pal)
        elif done:
            break
    for sig in (15, 9):
        try:
            os.kill(pid, sig)
        except OSError:
            pass
    try:
        os.waitpid(pid, 0)
    except ChildProcessError:
        pass
    os.close(fd)
    return out.decode('utf-8', 'replace')

def zsh_argv(cmd):
    return ['zsh', '-i', '-c', cmd]

def tmux_conf(bare=False, extra=''):
    """/etc/tmux.conf without its run-shell lines (they start the tray and the notify daemon), plus remain-on-exit.
    bare: no status bar and no tint on the pane, so the stream holds only what the program draws.
    extra: more tmux commands at the end (a proposed fix to try)."""
    p = f'{WORK}/tmux-{"bare" if bare else "full"}{"-" + str(abs(hash(extra))) if extra else ""}.conf'
    src = open('/etc/tmux.conf').read().splitlines()
    keep = [l for l in src if not l.startswith('run-shell')]
    tail = ['set -g remain-on-exit on']
    if bare:
        tail += ['set -g status off', 'setw -g window-style default', 'setw -g window-active-style default']
    open(p, 'w').write('\n'.join(keep + tail) + '\n' + extra + '\n')
    return p

def tmux_run(sock, cmd, env, pal, wait=3.0, steps=(), conf=None):
    """Start the command in a private tmux server, attach a client on a pty, read what the client is sent.
    steps: [(seconds, ('keys', 'tmux send-keys args') | ('tmux', 'tmux command words'))]."""
    base = ['tmux', '-L', sock, '-f', conf or tmux_conf()]
    subprocess.run(['tmux', '-L', sock, 'kill-server'], env=env, capture_output=True)
    shell = f"zsh -i -c {shell_quote(cmd)}" if cmd else 'zsh -f'
    r = subprocess.run(base + ['new-session', '-d', '-x', '110', '-y', '42', '-s', 's', '-c', SAMPLE, shell],
                       env=env, capture_output=True, text=True)
    if r.returncode:
        return '', r.stderr
    pid, fd = pty.fork()
    if pid == 0:
        os.execvpe('tmux', ['tmux', '-L', sock, 'attach', '-t', 's'], env)
    winsize(fd, 42, 110)
    out = b''
    t0 = time.time()
    steps = sorted(steps, key=lambda s: s[0])
    while time.time() - t0 < wait:
        while steps and time.time() - t0 >= steps[0][0]:
            kind, arg = steps.pop(0)[1]
            if '@C' in arg:
                cl = subprocess.run(['tmux', '-L', sock, 'list-clients', '-F', '#{client_name}'], env=env, capture_output=True, text=True).stdout.split()
                arg = [x.replace('@C', cl[0] if cl else '') for x in arg]
            if kind == 'keys':
                subprocess.run(['tmux', '-L', sock, 'send-keys', '-t', 's'] + arg, env=env, capture_output=True)
            else:
                # command-prompt and display-panes wait for the user: do not wait for them
                subprocess.Popen(['tmux', '-L', sock] + arg, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
        r_, _, _ = select.select([fd], [], [], 0.1)
        if r_:
            try:
                d = os.read(fd, 65536)
            except OSError:
                break
            if not d:
                break
            out += d
            answer(fd, d, pal)
    screen = subprocess.run(['tmux', '-L', sock, 'capture-pane', '-p', '-t', 's'], env=env, capture_output=True, text=True).stdout
    for sig in (15, 9):
        try:
            os.kill(pid, sig)
        except OSError:
            pass
    try:
        os.waitpid(pid, 0)
    except ChildProcessError:
        pass
    os.close(fd)
    subprocess.run(['tmux', '-L', sock, 'kill-server'], env=env, capture_output=True)
    return out.decode('utf-8', 'replace'), screen

def shell_quote(s):
    return "'" + s.replace("'", "'\\''") + "'"

# ----------------------------------------------------------------------------------------------------------
# the throw-away world

def prepare():
    for d in (HOME, SAMPLE, f'{WORK}/run', f'{WORK}/task', f'{HOME}/.config', f'{HOME}/.config/carbonian'):
        os.makedirs(d, exist_ok=True)
    os.chmod(f'{WORK}/run', 0o700)
    w = lambda name, txt: open(os.path.join(SAMPLE, name), 'w').write(txt)
    w('hello.py', 'import os\n\n# a comment\nclass A:\n    def f(self, x: int = 3) -> str:\n        """doc"""\n        return "text %d" % x if x else None\n\nprint(A().f(), 42, 3.14, True)\n')
    w('hello.c', '#include <stdio.h>\n/* comment */\nstatic int main(int argc, char **argv) {\n  for (int i = 0; i < 3; i++)\n    printf("hi %d\\n", i);\n  return 0;\n}\n')
    w('hello.lua', '-- comment\nlocal t = {a = 1, b = "two"}\nfunction f(x) return x * 2 end\nprint(f(21), t.b)\n')
    w('notes.md', '# Title\n\nSome *emphasis*, **strong**, `code` and a [link](http://x).\n\n- item\n- item 2\n\n```sh\necho hi\n```\n')
    w('data.json', '{"name": "carbonian", "n": [1, 2.5, true, null], "o": {"k": "v"}}\n')
    w('bad.c', 'int main(void) {\n  int x = "s";\n  undefined_fn(x)\n  return 0;\n}\n')
    w('Makefile', 'all:\n\t@echo hi\n\t@false\n')
    w('meson.build', "project('t', 'c')\nexecutable('t', 'hello.c')\n")
    w('log.txt', 'INFO start\nWARNING careful\nERROR broken\n')
    repo = f'{SAMPLE}/repo'
    if not os.path.isdir(repo + '/.git'):
        os.makedirs(repo, exist_ok=True)
        env = mkenv()
        g = lambda *a: subprocess.run(['git', '-C', repo] + list(a), env=env, capture_output=True)
        g('init', '-q', '-b', 'main')
        open(repo + '/a.txt', 'w').write('one\ntwo\nthree\n')
        g('add', 'a.txt'); g('commit', '-q', '-m', 'first')
        g('tag', 'v1')
        open(repo + '/a.txt', 'w').write('one\n2\nthree\nfour\n')
        open(repo + '/b.txt', 'w').write('new\n')
        g('add', 'a.txt'); g('commit', '-q', '-m', 'second change')
        g('checkout', '-q', '-b', 'feature')
        open(repo + '/a.txt', 'a').write('five\n')
        open(repo + '/c.txt', 'w').write('untracked\n')
        g('add', 'b.txt')
    open(f'{WORK}/taskrc', 'w').write(f'data.location={WORK}/task\nconfirmation=off\nverbose=nothing\n')
    open(f'{WORK}/taskrc16', 'w').write(f'data.location={WORK}/task\nconfirmation=off\nverbose=nothing\ninclude /usr/share/taskwarrior/dark-16.theme\n')
    t = lambda *a: subprocess.run(['task', 'rc.confirmation=off'] + list(a), env=mkenv(), capture_output=True, stdin=subprocess.DEVNULL)
    if shutil.which('task') and not os.listdir(f'{WORK}/task'):
        t('add', 'pay the bill', 'due:tomorrow', 'priority:H'); t('add', 'water the plants', 'project:home'); t('add', 'overdue one', 'due:2020-01-01')
    # a seeded config like the monitor panel's (carbonian-sysmon copies these on first use)
    os.makedirs(f'{WORK}/monhome/.config/btop', exist_ok=True)
    if os.path.exists('/etc/carbonian/monitor/btop.conf'):
        shutil.copy('/etc/carbonian/monitor/btop.conf', f'{WORK}/monhome/.config/btop/btop.conf')
    os.makedirs(f'{WORK}/monhome/.config/htop', exist_ok=True)
    if os.path.exists('/etc/carbonian/monitor/htoprc'):
        shutil.copy('/etc/carbonian/monitor/htoprc', f'{WORK}/monhome/.config/htop/htoprc')
    os.makedirs(f'{WORK}/calhome/.config/calcurse', exist_ok=True)
    if os.path.exists('/usr/share/carbonian/calcurse/conf'):
        shutil.copy('/usr/share/carbonian/calcurse/conf', f'{WORK}/calhome/.config/calcurse/conf')
    for h in (HOME, f'{WORK}/monhome', f'{WORK}/calhome'):
        os.makedirs(h, exist_ok=True)
        open(f'{h}/.zshrc', 'a').close()   # no first-run zsh wizard
    tmux_conf(); tmux_conf(bare=True)

# ----------------------------------------------------------------------------------------------------------
# the cases. kind: pty (prints and exits), tmux (full screen). keys: for tmux, [(seconds, ('keys', [args]))]
# or ('tmux', [command words]); for pty, [(seconds, bytes)].

K = lambda *a: ('keys', list(a))
S = SAMPLE
CASES = []

def case(label, group, kind, cmd, **kw):
    CASES.append(dict(label=label, group=group, kind=kind, cmd=cmd, **kw))

# -- what carbonian-rice and the shell tools print
case('ls', 'shell', 'pty', f'ls -la {S}')
case('ls (coreutils, LS_COLORS)', 'shell', 'pty', f'command ls -la --color=always {S}')
case('ls (no LS_COLORS)', 'shell', 'pty', f'env -u LS_COLORS /bin/ls -la --color=always {S}', note='what bash or a bare sh sees')
case('ll (eza -l --git)', 'shell', 'pty', f'll {S}/repo')
case('tree (eza --tree)', 'shell', 'pty', f'tree {S}/repo')
case('grep', 'shell', 'pty', 'grep -rn main hello.c bad.c', cwd=S)
case('diff --color', 'shell', 'pty', f'diff -u --color=always {S}/hello.py {S}/hello.c')
case('bat', 'rice', 'pty', 'bat --paging=never hello.py hello.c notes.md data.json', cwd=S)
case('bat (BAT_THEME unset)', 'rice', 'pty', 'env -u BAT_THEME batcat --paging=never hello.py', cwd=S, note='batcat without colors.sh: its own default theme')
case('rg', 'rice', 'pty', 'rg main -n', cwd=S)
case('fd', 'rice', 'pty', 'fd . -t f', cwd=S)
case('jq', 'rice', 'pty', 'jq . data.json', cwd=S)
case('ncdu (-0 export)', 'rice', 'tmux', f'ncdu {S}', wait=3)
case('ncdu --color dark', 'rice', 'tmux', f'ncdu --color dark {S}', wait=3, note='the proposed alias')
case('sk', 'rice', 'tmux', 'ls /etc/carbonian | sk', wait=2.5, steps=[(1.2, K('c'))])
case('fastfetch', 'rice', 'pty', 'fastfetch')
case('qalc', 'rice', 'pty', 'qalc -t "sqrt(2)*3 + 1/3" ; qalc "1/0"')
case('qalc -c (colour on)', 'rice', 'pty', 'qalc -c -t "sqrt(2)*3 + 1/3" ; qalc -c 1 "pi*2 m + 3 km to ft"', note='the proposed alias')
case('curl --version', 'rice', 'pty', 'curl --version')
case('cbonsai', 'rice', 'tmux', 'cbonsai -l -i -w 2 -L 24', wait=3)
case('cmatrix (alias)', 'rice', 'tmux', 'cmatrix', wait=2.5)
case('cmatrix (bare, -b)', 'rice', 'tmux', 'command cmatrix -b', wait=2.5, note='without the alias: cmatrix default is green')
case('tty-clock (alias)', 'rice', 'tmux', 'tty-clock', wait=2.5)
case('tty-clock (bare)', 'rice', 'tmux', 'command tty-clock -c', wait=2.5)
case('pipes (alias pipes.sh)', 'rice', 'tmux', 'pipes.sh', wait=2.5, note='carbonian.zsh aliases pipes.sh, which Debian does not ship (the binary is pipes)')
case('pipes -c 5 -c 6', 'rice', 'tmux', 'pipes -c 5 -c 6', wait=2.5)
case('pipes (bare)', 'rice', 'tmux', 'pipes', wait=2.5)
case('calcurse (default conf)', 'rice', 'tmux', 'calcurse', wait=2.5)
case('calcurse (Carbonian conf)', 'rice', 'tmux', 'calcurse', wait=2.5, env={'HOME': f'{WORK}/calhome'})
case('htop (defaults)', 'rice', 'tmux', 'htop', wait=3.5, steps=[(2.0, K('F6'))])
case('htop (monitor htoprc, scheme 7)', 'rice', 'tmux', 'htop', wait=3.5, env={'HOME': f'{WORK}/monhome'})
case('btop (defaults)', 'rice', 'tmux', 'btop', wait=4.5)
case('btop (monitor btop.conf)', 'rice', 'tmux', 'btop', wait=4.5, env={'HOME': f'{WORK}/monhome'})
case('nvim .py', 'rice', 'tmux', 'nvim hello.py', wait=3, steps=[(1.5, K('/', 'def', 'Enter'))])
case('nvim .c', 'rice', 'tmux', 'nvim hello.c', wait=3)
case('nvim .lua', 'rice', 'tmux', 'nvim hello.lua', wait=3)
case('nvim .md', 'rice', 'tmux', 'nvim notes.md', wait=3)
case('nvim .py (CurSearch linked)', 'rice', 'tmux', 'nvim -c "hi! link CurSearch IncSearch" hello.py', wait=3, steps=[(1.5, K('/', 'def', 'Enter'))], note='the proposed fix')
case('nvim .json + menu', 'rice', 'tmux', 'nvim data.json', wait=3.5, steps=[(1.2, K('i', 'x', 'C-n')), (2.2, K('Escape', ':', 'e', 'Space', 'C-d'))])
case('nvim -u NONE (no config)', 'rice', 'tmux', 'nvim -u NONE hello.py', wait=3, note='what an unconfigured nvim does (not the case with carbonian-nvim)')
case('vim .c', 'rice', 'tmux', 'vim hello.c', wait=3)
case('nano .py', 'rice', 'tmux', 'nano hello.py', wait=2.5)
case('nano .c + help', 'rice', 'tmux', 'nano hello.c', wait=2.5, steps=[(1.0, K('C-g'))])
case('less (text)', 'system', 'tmux', 'less log.txt', wait=2, steps=[(1.0, K('/', 'ERROR', 'Enter'))])
case('man', 'system', 'tmux', 'man ls', wait=2.5, steps=[(1.5, K('/', 'color', 'Enter'))])
REPO_COLORS = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'branding', 'carbonian-theme',
                                            'usr', 'share', 'carbonian', 'theme', 'colors.sh'))
case('man (colors.sh of this repo)', 'system', 'tmux', f'. {REPO_COLORS}; man ls', wait=2.5, steps=[(1.5, K('/', 'color', 'Enter'))],
     note='the colors.sh in branding/ (man page colours: GROFF_NO_SGR, LESS_TERMCAP_*), which may be newer than the installed theme')
case('git status/log/diff', 'shell', 'pty', 'git status -sb; git status; git log --oneline --decorate --graph --all; git lg; git diff; git diff --staged; git branch -a -vv; git show --stat HEAD~1; git blame a.txt; git grep -n two', cwd=f'{S}/repo')
case('git diff --word-diff', 'shell', 'pty', 'git diff --word-diff=color --color-moved=zebra; git log -p -1 --color-words', cwd=f'{S}/repo')
case('git (no gitconfig colours)', 'shell', 'pty', 'git -c include.path=/nonexistent -c color.ui=always diff; git -c color.ui=always status -sb; git -c color.ui=always log --oneline --decorate -3', cwd=f'{S}/repo', env={'GIT_CONFIG_SYSTEM': '/dev/null'}, note='git with no Carbonian gitconfig: its own defaults')
case('gh auth status', 'manual', 'pty', 'gh auth status; gh config list; gh alias list', note='no hosts file in the throw-away HOME: offline')
case('gh --help', 'manual', 'pty', 'gh --help; gh help formatting')
case('apt -s install', 'system', 'pty', 'apt -s install cowsay; apt policy bash; apt list --upgradable; apt show bash')
case('apt search', 'system', 'pty', 'apt search ^pipes-sh')
case('dpkg -l / -s', 'system', 'pty', 'dpkg -l bash; dpkg -s bash; dpkg -L bash; dpkg-query -W bash')
case('systemctl status', 'system', 'pty', 'systemctl status systemd-logind --no-pager; systemctl list-units --type=service --no-pager; systemctl --failed --no-pager')
case('systemctl (SYSTEMD_COLORS=16)', 'system', 'pty', 'SYSTEMD_COLORS=16 systemctl status systemd-logind --no-pager; SYSTEMD_COLORS=16 systemctl list-units --type=service --no-pager', note='the proposed fix for the fixed grey')
case('journalctl', 'system', 'pty', 'journalctl -b -p warning -n 8 --no-pager 2>&1; journalctl --user -n 5 --no-pager 2>&1', note='priority lines only colour when there are warnings; the user may lack the journal group')
case('journalctl (SYSTEMD_COLORS=16)', 'system', 'pty', 'SYSTEMD_COLORS=16 journalctl -b -p warning -n 8 --no-pager 2>&1', note='the proposed fix')
case('dmesg', 'system', 'pty', 'dmesg --color=always -T 2>&1 | tail -5', note='kernel.dmesg_restrict may refuse a plain user')
case('systemd-analyze', 'system', 'pty', 'systemd-analyze blame --no-pager; systemd-analyze')
case('ip', 'system', 'pty', 'ip -c a; ip -c -br a; ip -c r; ip -c neigh')
case('ss', 'system', 'pty', 'ss -s; ss -tlH; ss -tl')
case('lsblk/findmnt/lscpu', 'system', 'pty', 'lsblk; findmnt /; lscpu; dmesg -L=always 2>&1 | head -2; fdisk -l 2>&1 | head -2', note='util-linux colours are off unless /etc/terminal-colors.d says otherwise')
case('df / free / ps / mount', 'system', 'pty', 'df -h /; free -h; ps -o pid,comm -p $$; mount -t tmpfs; uptime; id')
case('ping', 'system', 'pty', 'ping -c1 -W1 127.0.0.1')
case('nmcli', 'system', 'pty', 'nmcli -c yes general status 2>&1 | head -3; nmcli -c yes device status 2>&1 | head -4')
case('lspci/lsusb/sensors', 'system', 'pty', 'lspci; nvidia-smi')
case('tar / ssh / wget', 'system', 'pty', 'tar --version; ssh -V; wget --version')
case('sudo -V / -l', 'system', 'pty', 'sudo -V | head -2')
case('make', 'system', 'pty', 'make', cwd=S)
case('gcc errors', 'system', 'pty', 'gcc -c bad.c -o /dev/null -Wall; gcc -c -fdiagnostics-color=always bad.c -o /dev/null', cwd=S, note='GCC_COLORS unset: gcc default ANSI')
case('meson setup', 'system', 'pty', 'meson setup "$HOME/../mbuild" --wipe', cwd=S, timeout=25)
case('python3 traceback', 'system', 'pty', 'python3 -c "raise ValueError(1)"')
case('python3 REPL', 'system', 'tmux', 'python3', wait=3, steps=[(1.0, K('1/0', 'Enter')), (1.8, K('def f(x): return "s"', 'Enter', 'Enter'))])
case('python3 FORCE_COLOR', 'system', 'pty', 'FORCE_COLOR=1 python3 -c "raise KeyError(1)"')
case('top (batch + live)', 'system', 'tmux', 'top', wait=2.5)
case('ranger', 'manual', 'tmux', f'ranger {S}', wait=4)
case('task list', 'manual', 'pty', 'task rc.verbose=header,label,affected list; task rc.color=on overdue; task next; task projects')
case('task list (color.alternate off)', 'manual', 'pty', 'task rc.color.alternate= rc.verbose=header,label,affected list', note='the proposed fix')
case('task list (dark-16.theme)', 'manual', 'pty', 'task rc.verbose=header,label,affected list', env={'TASKRC': f'{WORK}/taskrc16'}, note='what widget-todo seeds into ~/.taskrc')
case('vit (dark-16.theme)', 'manual', 'tmux', 'vit', wait=4, env={'VIT_DIR': '/etc/carbonian/vit', 'TASKRC': f'{WORK}/taskrc16'})
case('vit', 'manual', 'tmux', 'vit', wait=4, env={'VIT_DIR': '/etc/carbonian/vit'}, note='VIT_DIR as widget-todo sets it')
case('aria2c', 'manual', 'pty', 'aria2c --version; aria2c http://127.0.0.1:1/x', note='tries one local connection')
case('ffmpeg errors', 'manual', 'pty', 'ffmpeg -hide_banner -loglevel verbose -i /nonexistent.mp4')
case('mpv errors', 'manual', 'pty', 'mpv --no-config --vo=null --ao=null --msg-color=yes /nonexistent')
case('calc', 'manual', 'pty', 'calc "2^100" "1/3" ; calc "x" 2>&1 | head -3')
case('whiptail', 'manual', 'tmux', 'whiptail --title T --msgbox "hello" 8 40', wait=2)
case('nmtui', 'system', 'tmux', 'nmtui', wait=3)
case('pulsemixer', 'system', 'tmux', 'pulsemixer', wait=3, env={'XDG_RUNTIME_DIR': '/run/user/%d' % UID}, note='reads the session audio server; nothing is pressed')
case('gimp --help', 'manual', 'pty', 'echo skipped >/dev/null', note='graphical: not run')

# -- Carbonian's own
case('carbonian-palette list', 'carbonian', 'pty', 'carbonian-palette list; carbonian-palette 2>&1 | head -5', note='read-only')
case('carbonian-tweaks', 'carbonian', 'tmux', 'carbonian-tweaks', wait=3)
case('quick-settings', 'carbonian', 'tmux', '/usr/lib/carbonian/quick-settings', wait=3, note='the panel only draws; nothing is pressed')
case('widget-clock', 'carbonian', 'tmux', '/usr/lib/carbonian/widget-clock', wait=3)
case('widget-calendar', 'carbonian', 'tmux', '/usr/lib/carbonian/widget-calendar', wait=3)
case('widget-glance', 'carbonian', 'tmux', '/usr/lib/carbonian/widget-glance', wait=3)
case('widget-about', 'carbonian', 'tmux', '/usr/lib/carbonian/widget-about', wait=3)
case('widget-todo', 'carbonian', 'tmux', '/usr/lib/carbonian/widget-todo', wait=3)
case('widget-nowplaying', 'carbonian', 'tmux', '/usr/lib/carbonian/widget-nowplaying', wait=3)
case('drawer-calendar', 'carbonian', 'tmux', '/usr/lib/carbonian/drawer-calendar', wait=3, env={'HOME': f'{WORK}/calhome'})
case('carbonian-sysmon', 'carbonian', 'tmux', 'carbonian-sysmon monitor', wait=4.5, env={'HOME': f'{WORK}/monhome'}, note='what the monitor panel runs')
case('carbonian-survey --help', 'carbonian', 'pty', 'carbonian-survey --help')

# -- tmux's own chrome (the status bar, borders, menus and prompts); the private server reads /etc/tmux.conf
case('tmux (status, borders)', 'tmux', 'tmux', 'echo one', wait=2.5, steps=[(0.6, ('tmux', ['split-window', '-h', 'sleep 5'])), (1.2, ('tmux', ['split-window', '-v', 'sleep 5'])), (1.6, ('tmux', ['new-window', 'sleep 5']))])
case('tmux (choose-tree, display-panes)', 'tmux', 'tmux', 'sleep 6', wait=3.5, steps=[(0.8, ('tmux', ['split-window', '-h', 'sleep 5'])), (1.4, ('tmux', ['display-panes', '-t', '@C', '-d', '0'])), (2.2, ('tmux', ['send-keys', '-t', 's', 'Escape'])), (2.4, ('tmux', ['choose-tree', '-t', 's:']))])
TMUX_FIX = 'set -g theme terminal'   # tmux 3.8: the built-in colours (themered...) become the terminal's ANSI ones
case('tmux (choose-tree, display-panes) + proposed fix', 'tmux', 'tmux', 'sleep 6', wait=3.5, tmux_extra=TMUX_FIX, steps=[(0.8, ('tmux', ['split-window', '-h', 'sleep 5'])), (1.4, ('tmux', ['display-panes', '-t', '@C', '-d', '0'])), (2.2, ('tmux', ['send-keys', '-t', 's', 'Escape'])), (2.4, ('tmux', ['choose-tree', '-t', 's:']))])
case('tmux (copy mode, search)', 'tmux', 'tmux', 'ls /etc/carbonian; sleep 6', wait=3.5, steps=[(1.0, ('tmux', ['copy-mode', '-t', 's'])), (1.4, ('tmux', ['send-keys', '-t', 's', '-X', 'search-forward', 'conf'])), (2.0, ('tmux', ['send-keys', '-t', 's', '-X', 'begin-selection'])), (2.2, ('tmux', ['send-keys', '-t', 's', '-X', 'cursor-down']))])
case('tmux (clock, prompt, menu)', 'tmux', 'tmux', 'sleep 6', wait=3.5, steps=[(0.8, ('tmux', ['clock-mode', '-t', 's'])), (1.6, ('tmux', ['command-prompt', '-t', '@C', '-I', 'hello'])), (2.4, ('tmux', ['display-menu', '-c', '@C', 'one', '1', '', 'two', '2', '']))])

# ----------------------------------------------------------------------------------------------------------

def run_case(c, pal, idx):
    env = mkenv(c.get('env'))
    # the tmux client must not think it is nested, and TERM=tmux-256color is for programs inside, not the client
    env.pop('TMUX', None)
    sample = ''
    screen = ''
    t0 = time.time()
    if c['label'] == 'gimp --help':
        return dict(c, verdict='NOT RUN', note=c.get('note', ''))
    exe = re.sub(r'^(?:cd [^;&]+[;&]+ *|command |env (?:-u \S+ )*|[A-Za-z_]+=\S+ |LESS_TERMCAP\S+ )+', '', c['cmd']).split()[0]
    exe = exe.lstrip('/').split('/')[-1] if exe.startswith('/usr/lib/carbonian') else exe
    exe = exe.rstrip(';')
    exe = {'bat': 'batcat', 'fd': 'fdfind', 'pipes.sh': 'pipes'}.get(exe, exe)
    first_aliasable = {'ls', 'll', 'tree'}
    if c['cmd'].startswith(('/usr/lib/carbonian', '. ')) or c['kind'] == 'pty' and exe in first_aliasable:
        pass
    elif shutil.which(exe, path=env['PATH'] + ':/usr/games') is None and not exe.startswith(('$', '[', '(')):
        return dict(c, verdict='NOT INSTALLED', note=(c.get('note', '') + f' ({exe})').strip())
    if c['kind'] == 'pty':
        out = pty_run(zsh_argv(c['cmd']), env, pal, timeout=c.get('timeout', 8.0), steps=c.get('steps', ()), cwd=c.get('cwd'))
        sample = out
        screen = re.sub(r'\x1b\[[0-9;:?]*[a-zA-Z]|\x1b\][^\x07]*\x07', '', out)
    else:
        e2 = dict(env)
        cmd = c['cmd']
        if c.get('cwd'):
            cmd = f"cd {c['cwd']} && {cmd}"
        elif c['kind'] == 'tmux':
            cmd = f'cd {S} && {cmd}'
        conf = tmux_conf(bare=c['group'] != 'tmux', extra=c.get('tmux_extra', ''))
        out, screen = tmux_run(f'pal-{idx}', cmd, e2, pal, wait=c.get('wait', 3.0), steps=c.get('steps', ()), conf=conf)
        sample = out
    sc = Scan(pal)
    sc.feed(sample)
    res = dict(c)
    res.update(sc.summary())
    res['seconds'] = round(time.time() - t0, 1)
    res['text'] = screen.strip()[:1500]
    res['raw'] = sample[:6000]
    res['empty'] = len(screen.strip()) < 4 and c['group'] != 'tmux'
    res['error'] = bool(re.search(r'Operation not permitted|Permission denied|command not found|No such file or directory|cannot open|Terminal size too small|not found', screen)) and sc.chars < 400
    return res

def static_scan(pal):
    """Escape codes written in the Carbonian scripts and binaries: no running."""
    import glob
    files = sorted(set(glob.glob('/usr/bin/carbonian-*') + glob.glob('/usr/lib/carbonian/*')))
    rows = []
    for f in files:
        if os.path.isdir(f) or f.endswith(('.so', '.pyc', '.orig', '.prev', '.018')):
            continue
        try:
            b = open(f, 'rb').read()
        except OSError:
            continue
        t = b.decode('latin-1')
        esc = re.findall(r'(?:\x1b|\\033|\\e|\\x1b|\\u001b)\[([0-9;:]*)m', t)
        sc = Scan(pal)
        sc.feed(''.join('\x1b[%sm.' % e for e in esc))
        hexes = sorted(set(re.findall(r'#[0-9a-fA-F]{6}\b', t)))
        curses = [w for w in ('init_color', 'init_pair', 'use_default_colors', 'A_REVERSE', 'color_pair') if w in t]
        if esc or hexes or curses:
            s = sc.summary()
            rows.append(dict(file=f, sgr=len(esc), ansi=s['ansi'], x256=sorted(int(k) for k in s['x256']), true=sorted(sc.true),
                             hexes=hexes[:12], nhex=len(hexes), curses=curses, verdict=s['verdict']))
    return rows

def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('only', nargs='*')
    ap.add_argument('--list', action='store_true')
    ap.add_argument('--group')
    ap.add_argument('--show', action='append', default=[])
    ap.add_argument('--raw', action='store_true', help='with --show: also the stream')
    ap.add_argument('--json')
    ap.add_argument('--markdown', action='store_true')
    ap.add_argument('--palette')
    ap.add_argument('--static', action='store_true')
    ap.add_argument('--jobs', type=int, default=4)
    a = ap.parse_args()
    if a.list:
        for c in CASES:
            print(f"{c['group']:10} {c['kind']:5} {c['label']}")
        return 0
    if not shutil.which('tmux') or not shutil.which('zsh'):
        print('needs tmux and zsh', file=sys.stderr)
        return 1
    pals = load_palettes()
    name = a.palette or current_name()
    pal = Pal(name, pals)
    prepare()
    todo = [c for c in CASES if (not a.only or c['label'] in a.only) and (not a.group or c['group'] == a.group)]
    todo_idx = [(c, i) for i, c in enumerate(todo)]
    res = []
    try:
        with cf.ThreadPoolExecutor(a.jobs) as ex:
            futs = [ex.submit(run_case, c, pal, i) for c, i in todo_idx]
            res = [f.result() for f in futs]
    finally:
        for _, i in todo_idx:
            subprocess.run(['tmux', '-L', f'pal-{i}', 'kill-server'], capture_output=True)
    print(f'palette: {name}   (own hexes: {len(pal.own)}; background {rgbhex(pal.bg)}, text {rgbhex(pal.fg)})\n')
    w = max(len(r['label']) for r in res)
    if a.markdown:
        print('| program | ANSI | 256 | 24-bit | verdict | note |\n|---|---|---|---|---|---|')
    for r in res:
        v = r['verdict']
        if v in ('NOT INSTALLED', 'NOT RUN'):
            line = (r['label'], '', '', '', v, r.get('note', ''))
        else:
            extra = []
            if r['x256']:
                extra.append('256: ' + ' '.join(f"{k}({d[1]})" for k, d in r['x256'].items()))
            if r['true_fixed']:
                extra.append('fixed24: ' + ' '.join(r['true_fixed'][:6]))
            if r['true_stale']:
                extra.append('stale24: ' + ' '.join(list(r['true_stale'])[:4]))
            if r['low_contrast']:
                extra.append('LOW: ' + ' '.join(f"{f}/{b}={x}" for f, b, x, n in r['low_contrast'][:3]))
            if r.get('error'):
                extra.append('ERROR IN OUTPUT (artefact?)')
            if r['empty']:
                extra.append('EMPTY OUTPUT (artefact?)')
            line = (r['label'], str(r['ansi']), str(r['x256_uses']), str(r['true_uses']), v, '; '.join(extra))
        if a.markdown:
            print('| ' + ' | '.join(line) + ' |')
        else:
            print(f'{line[0]:{w}}  {line[1]:>4} {line[2]:>4} {line[3]:>4}  {line[4]:28} {line[5]}')
    for r in res:
        if r['label'] in a.show:
            print(f"\n=== {r['label']} ({r.get('seconds')}s)\n--- screen text\n{r.get('text', '')}")
            if a.raw:
                print('--- stream (escapes visible)\n' + r.get('raw', '').replace('\x1b', '<ESC>')[:3000])
    if a.static:
        print('\nstatic scan (escape codes written in the Carbonian scripts and binaries)')
        for s in static_scan(pal):
            print(f"{s['file']:48} sgr={s['sgr']:3} ansi={s['ansi']:3} 256={s['x256']} 24bit={s['true']} hex#={s['nhex']} {s['hexes'][:4]} {s['curses']} {s['verdict']}")
    if a.json:
        with open(a.json, 'w') as fh:
            json.dump(dict(palette=name, results=res, static=static_scan(pal) if a.static else None), fh, indent=1)
    shutil.rmtree(f'{WORK}/mbuild', ignore_errors=True)
    return 0

if __name__ == '__main__':
    sys.exit(main())
