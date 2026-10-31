"""Is a panel on screen? The compositor knows, and says so on its control socket: one line, no process.

    from carbonian import panelstate
    if panelstate.shown('widgets'): ...        # 'quick', 'drawer', 'widgets', 'launcher', 'hotspot', 'monitor'

A widget that reads the system or runs a program to draw has nothing to do while nobody sees it. The whole loop:

    while True:
        if panelstate.shown('widgets'):
            draw()
        panelstate.wait('widgets', 30)     # shown: look again in 30 s; hidden: asleep until the panel is shown

With a shell that has `watch` (0.24.64) one socket stays open and the compositor sends a line only when a panel changes: a
hidden widget sleeps with no timer at all, and wakes the moment its panel opens. Older ones are asked with `state`, once a
second while hidden. No answer at all (no compositor, an old one) counts as shown."""
import os
import time

try:
    import _socket as socket   # the C module: what panelstate needs, without socket.py's enum and selectors (about 80 ms on a Pi 2)
except ImportError:
    import socket


def _sock_path():
    return os.environ.get('CARBONIAN_SHELL_SOCK') or os.path.join(
        os.environ.get('XDG_RUNTIME_DIR') or f'/run/user/{os.getuid()}', 'carbonian-shell.sock')


def state(timeout=1.0):
    try:
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    except OSError:
        return None
    try:
        s.settimeout(timeout)
        s.connect(_sock_path())
        s.sendall(b'state\n')
        out = b''
        while True:
            chunk = s.recv(512)
            if not chunk:
                break
            out += chunk
    except OSError:
        return None
    finally:
        s.close()
    out = out.decode(errors='replace').strip()
    return out if out.startswith('ok') else None


_watch = None        # the open `watch` socket (shell 0.24.64+): the compositor sends a line only when a panel changes
_buf = b''
_last = None         # the last state line seen on it
_retry_at = 0.0      # an older shell answers `error` to watch: ask again now and then
_seen = {}           # what shown() last answered, per panel (wait() sleeps by it)
_wake = None         # the read end of the signal wake-up pipe (wait())


def watch_fd():
    """The watch socket's descriptor, to put in a select() next to other things (None: no watch, poll with state()).
    Call drain() when it is readable."""
    global _watch, _buf, _last, _retry_at
    if _watch is not None:
        return _watch.fileno()
    if time.monotonic() < _retry_at:
        return None
    _buf, _last = b'', None
    s = None
    try:
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.settimeout(1.0)
        s.connect(_sock_path())
        s.sendall(b'watch\n')
        while b'\n' not in _buf:          # the first line comes at once
            chunk = s.recv(512)
            if not chunk:
                raise OSError
            _buf += chunk
        line, _, _buf = _buf.partition(b'\n')
        line = line.decode(errors='replace').strip()
        if not line.startswith('ok'):
            raise OSError
        s.setblocking(False)
    except OSError:
        if s is not None:
            s.close()
        _retry_at = time.monotonic() + 30
        return None
    _watch, _last = s, line
    return s.fileno()


def drain():
    """Read what the watch socket has, without waiting; keeps the last whole line. False when it ended (it reconnects next time)."""
    global _watch, _buf, _last, _retry_at
    if _watch is None:
        return False
    try:
        while True:
            chunk = _watch.recv(4096)
            if not chunk:
                raise OSError
            _buf += chunk
    except BlockingIOError:
        pass
    except OSError:
        _watch.close()
        _watch = None
        _retry_at = time.monotonic() + 1.0   # not at once: a shell that closes at every connect would spin us
        return False
    lines = _buf.split(b'\n')
    _buf = lines[-1]
    if len(lines) > 1:
        _last = lines[-2].decode(errors='replace').strip()
    return True


def shown(name):
    if watch_fd() is not None:
        drain()
        if _watch is not None and _last is not None:
            _seen[name] = f'{name}=1' in _last
            return _seen[name]
    s = state()
    _seen[name] = s is None or f'{name}=1' in s
    return _seen[name]


def _signal_fd():
    """A pipe that a signal with a Python handler writes to (SIGWINCH: the pane was resized), so that it ends wait()'s
    select. None when the program has its own (signal.set_wakeup_fd is one per process) or this is not the main thread."""
    global _wake
    if _wake is None:
        import signal
        r, w = os.pipe()
        os.set_blocking(r, False)
        os.set_blocking(w, False)
        try:
            old = signal.set_wakeup_fd(w, warn_on_full_buffer=False)
        except ValueError:   # not the main thread
            old = None
        if old != -1:        # not ours to take
            if old is not None:
                signal.set_wakeup_fd(old)
            os.close(r)
            os.close(w)
            r = -1
        _wake = r
    return _wake if _wake >= 0 else None


def wait(name, seconds, fds=()):
    """Sleep after a look: while the panel NAME is shown, SECONDS at most; while it is hidden, until it is shown again (no timer
    with `watch`; one look a second on an older shell). A panel change, a signal the program handles (SIGWINCH) or one of FDS
    ready to read (sys.stdin, for keys) ends it sooner. Returns the FDS that are ready. Call shown(NAME) before it: it sleeps
    by what that said."""
    import select
    wfd = watch_fd()
    if _seen.get(name, True):
        timeout = seconds
    else:
        timeout = None if wfd is not None else 1.0
    fds = list(fds)
    sig = _signal_fd()
    ready = select.select(fds + [f for f in (wfd, sig) if f is not None], [], [], timeout)[0]
    if wfd is not None and wfd in ready:
        drain()   # read now: a line left unread would end every select at once
    if sig is not None and sig in ready:
        try:
            while os.read(sig, 512):
                pass
        except OSError:
            pass
    return [f for f in fds if f in ready]
