#!/usr/bin/env python3
"""A scripted run of carbonian-launcher in a pseudo-terminal, with a fake compositor and fake programs.

    python3 tests/pty_run.py BINARY

The compositor is a Unix socket here (CARBONIAN_SHELL_SOCK): it answers `watch` with state lines, sent as the
test opens and closes the panel, and records `launcher close`. tmux, qalc, wl-copy and carbonian-dgpu are
scripts first on the PATH that write down how they were called. The run types, selects and starts: an app, a
command, a sum (qalc answers as it is typed, Enter copies), a web search, a `>` line, a path, Tab, Escape;
then it checks that the panel's hidden picker draws nothing and sleeps (no wakeup in 2 s; skipped under
qemu-user, the factory's foreign ports, whose own threads wake). Exit status 0 when every check passes.
"""
import os
import pty
import re
import select
import shutil
import signal
import socket
import struct
import sys
import tempfile
import termios
import fcntl
import threading
import time

BIN = os.path.abspath(sys.argv[1])
TMP = tempfile.mkdtemp(prefix='cl-pty-')
FAKE = os.path.join(TMP, 'bin')
CMDS = os.path.join(TMP, 'cmds')
DATA = os.path.join(TMP, 'data')
CONF = os.path.join(TMP, 'conf')
LOG = os.path.join(TMP, 'calls.log')
SOCK = os.path.join(TMP, 'shell.sock')
failures = []


def write(path, text, mode=0o644):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'w') as f:
        f.write(text)
    os.chmod(path, mode)


def setup():
    # builtins only: the PATH has nothing but these fakes and the test's commands
    rec = '#!/bin/sh\nprintf "%s" "${0##*/}" >> ' + LOG + '\nfor a in "$@"; do printf "\\t%s" "$a" >> ' + LOG + '; done\necho >> ' + LOG + '\n'
    # tmux: answers display with a space and "1" (a wide pane), records split-window
    write(f'{FAKE}/tmux', rec + 'case "$1" in display) echo "carbonian:2 1" ;; esac\n', 0o755)
    write(f'{FAKE}/qalc', rec + 'shift\ncase "$1" in "2+2") /bin/sleep 0.2; echo 4 ;; "20% of 80") echo 16 ;; *) echo "$1" ;; esac\n', 0o755)
    write(f'{FAKE}/wl-copy', rec + 'IFS= read -r x; printf "wl-copy-stdin\\t%s\\n" "$x" >> ' + LOG + '\n', 0o755)
    for name in ['hello-world', 'helix', 'hidden-tool', 'zeta']:
        write(f'{CMDS}/{name}', '#!/bin/sh\n', 0o755)
    write(f'{CMDS}/not-executable', '', 0o644)
    write(f'{DATA}/applications/fake.desktop', '[Desktop Entry]\nName=Fake Paint\nExec=fakepaint --new %U\nCategories=Graphics;\n')
    write(f'{DATA}/applications/nodisplay.desktop', '[Desktop Entry]\nName=Ghost\nExec=ghost\nNoDisplay=true\n')
    write(f'{CONF}/carbonian/launcher.conf', 'hide hidden-tool\n')
    write(f'{TMP}/home/script.sh', '#!/bin/sh\n', 0o755)


class FakeShell(threading.Thread):
    """The compositor's control socket: watch lines on demand, requests recorded."""

    def __init__(self):
        super().__init__(daemon=True)
        self.srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.srv.bind(SOCK)
        self.srv.listen(8)
        self.watchers = []
        self.requests = []
        self.state = 0
        self.lock = threading.Lock()

    def line(self):
        return f'ok session drawer=0 widgets=0 quick=0 launcher={self.state} overview=0 hotspot=0 monitor=0\n'.encode()

    def run(self):
        while True:
            c, _ = self.srv.accept()
            req = b''
            while not req.endswith(b'\n'):
                chunk = c.recv(256)
                if not chunk:
                    break
                req += chunk
            req = req.decode().strip()
            with self.lock:
                self.requests.append(req)
                if req == 'watch':
                    c.sendall(self.line())
                    self.watchers.append(c)
                    continue
                if req == 'launcher close':
                    c.sendall(b'ok closed\n')
                    c.close()
                    self.set(0)
                    continue
                c.sendall(b'error: unknown\n')
                c.close()

    def set(self, state):
        self.state = state
        for w in self.watchers:
            try:
                w.sendall(self.line())
            except OSError:
                pass


def check(name, ok, detail=''):
    print(f'{"ok  " if ok else "FAIL"} {name}{": " + detail if detail and not ok else ""}')
    if not ok:
        failures.append(name)


def main():
    setup()
    shell = FakeShell()
    shell.start()
    env = {
        'HOME': f'{TMP}/home', 'PATH': f'{FAKE}:{CMDS}', 'XDG_DATA_HOME': DATA, 'XDG_CONFIG_HOME': CONF,
        'CARBONIAN_SHELL_SOCK': SOCK, 'LANG': 'C.UTF-8', 'TERM': 'xterm-256color',
        'CARBONIAN_SEARCH': 'https://search.example/?q=',
    }
    # under qemu-user (a wrapper script runs the foreign binary) the emulator's PATH must still find it
    # (`exec qemu-ARCH -L ... BINARY`): only the emulator is added to the PATH, in a directory of its own
    wrapped = open(BIN, 'rb').read(2) == b'#!'
    if wrapped:
        words = open(BIN).read().split()
        emu = shutil.which(words[words.index('exec') + 1])
        os.makedirs(f'{TMP}/emu')
        os.symlink(emu, f'{TMP}/emu/{os.path.basename(emu)}')
        env['PATH'] += f':{TMP}/emu'
    pid, fd = pty.fork()
    if pid == 0:
        os.execve(BIN, [BIN], env)
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 18, 72, 0, 0))
    os.kill(pid, signal.SIGWINCH)
    screen = bytearray()

    def read_for(sec):
        end = time.time() + sec
        got = bytearray()
        while time.time() < end:
            r, _, _ = select.select([fd], [], [], max(0, end - time.time()))
            if not r:
                break
            try:
                b = os.read(fd, 65536)
            except OSError:
                break
            if not b:
                break
            got += b
        screen.extend(got)
        return bytes(got)

    mark = [0]   # where the output of the last thing typed starts

    def wait_for(text, sec=5.0):
        """The text on screen since the last keys, colours and cursor moves left out."""
        end = time.time() + sec
        while True:
            shown = re.sub(rb'\x1b\[[0-9;?<>]*[A-Za-z~]', b'', bytes(screen[mark[0]:])).decode(errors='replace')
            if text in shown:
                return True
            if time.time() >= end:
                return False
            read_for(0.1)

    def type_(s):
        mark[0] = len(screen)
        os.write(fd, s.encode() if isinstance(s, str) else s)

    def web(q):
        # the search, as the pane's command line has it (in carbonian-dgpu's quotes)
        return "xdg-open '\\''https://search.example/?q=" + q + "'\\''"

    def calls():
        try:
            return open(LOG).read()
        except FileNotFoundError:
            return ''

    def wait_call(text, sec=5.0):
        end = time.time() + sec
        while time.time() < end:
            if text in calls():
                return True
            read_for(0.05)
        return False

    def open_panel():
        shell.set(1)
        read_for(0.3)

    try:
        check('first frame: the hint', wait_for('apps, commands'))
        check('the list: app first, with its glyph', wait_for('\uf1c5  Fake Paint'))
        open_panel()
        # an app: its Exec without the field code
        type_('fake p')
        check('typing narrows the list', wait_for('Paint'))
        type_('\r')
        check('Enter starts the app in a new pane', wait_call("split-window\t-h\t-t\tcarbonian:2\t-c\t" + f'{TMP}/home' + "\tcarbonian-dgpu auto 'fakepaint --new'"), calls())
        check('the panel is closed after it', 'launcher close' in shell.requests)
        read_for(0.3)
        # a command, chosen with Down
        open_panel()
        type_('hel')
        read_for(0.3)
        type_('\x1b[B\r')
        # helix and hello-world tie; the shorter first, Down to the second
        check('Down then Enter starts the second match', wait_call("carbonian-dgpu auto 'hello-world'"), calls())
        read_for(0.3)
        # launcher.conf hides, NoDisplay apps are left out, files without x are not commands
        open_panel()
        type_('hidden-tool')
        read_for(0.4)
        type_('\r')
        check('a hidden command is not listed (Enter searches the web)', wait_call(web('hidden-tool')), calls())
        read_for(0.3)
        # a sum: qalc answers as it is typed, Enter copies the answer
        open_panel()
        type_('2+2')
        check('a sum is answered in the header', wait_for(' = 4', 3))
        type_('\r')
        check('Enter copies the answer', wait_call('wl-copy-stdin\t4'), calls())
        read_for(0.3)
        # =sum, Tab
        open_panel()
        type_('=20% of 80\r')
        check('=sum copies its answer', wait_call('wl-copy-stdin\t16'), calls())
        read_for(0.3)
        open_panel()
        type_('zeta now\t')
        check('Tab takes the query as typed: a web search', wait_call(web('zeta+now')), calls())
        read_for(0.3)
        # ?web and >line
        open_panel()
        type_('?carbonian linux\r')
        check('?words searches the web', wait_call(web('carbonian+linux')), calls())
        read_for(0.3)
        open_panel()
        type_(">echo 'hi there'\r")
        check('>line runs the line as typed', wait_call("carbonian-dgpu auto 'echo '\\''hi there'\\'''"), calls())
        read_for(0.3)
        # a path to an executable file
        open_panel()
        type_('~/script.sh')
        check('a path says what Enter does', wait_for('run ' + f'{TMP}/home/script.sh'))
        type_('\r')
        check('Enter runs the path', wait_call(f"carbonian-dgpu auto ''\\''{TMP}/home/script.sh'\\'''"), calls())
        read_for(0.3)
        # editing: Ctrl-U clears, Backspace, Ctrl-W
        open_panel()
        type_('zzz\x15zet\x7f\x7f\x7fzeta\r')
        check('Ctrl-U and Backspace edit the query', wait_call("carbonian-dgpu auto 'zeta'"), calls())
        read_for(0.3)
        # Escape closes without starting anything
        open_panel()
        n = calls().count('split-window')
        before = len(shell.requests)
        type_('hel')
        read_for(0.2)
        type_('\x1b')
        after = read_for(0.6)
        check('Escape closes', 'launcher close' in shell.requests[before:])
        check('Escape starts nothing', calls().count('split-window') == n)
        # once closed, the fresh list is drawn while hidden: the hint, the first app, an empty prompt
        check('closing clears the query and draws the fresh list', b'apps, commands' in after and 'Fake Paint'.encode() in after)
        # resize
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 10, 40, 0, 0))
        os.kill(pid, signal.SIGWINCH)
        check('a resize redraws', len(read_for(0.5)) > 0)
        # hidden and idle: no output, no wakeup
        read_for(0.5)
        if wrapped:
            print('skip idle wakeups (qemu-user)')
        else:
            def switches():
                total = 0
                for t in os.listdir(f'/proc/{pid}/task'):
                    for line in open(f'/proc/{pid}/task/{t}/status'):
                        if line.startswith(('voluntary_ctxt_switches', 'nonvoluntary_ctxt_switches')):
                            total += int(line.split()[1])
                return total
            s0 = switches()
            quiet = read_for(2.0)
            s1 = switches()
            check('hidden: nothing drawn in 2 s', len(quiet) == 0, f'{len(quiet)} bytes')
            check('hidden: no wakeup in 2 s', s1 == s0, f'{s1 - s0} context switches')
        # the compositor goes and comes back: the picker connects again
        for w in shell.watchers:
            w.close()
        shell.watchers.clear()
        time.sleep(1.5)
        check('it connects again after the compositor restarts', len(shell.watchers) == 1)
    finally:
        os.kill(pid, signal.SIGTERM)
        os.waitpid(pid, 0)
    print(f'{len(failures)} failed' if failures else 'all passed')
    return 1 if failures else 0


if __name__ == '__main__':
    sys.exit(main())
