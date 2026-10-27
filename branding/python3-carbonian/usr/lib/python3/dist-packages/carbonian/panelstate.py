"""Is a panel on screen? The compositor knows, and says so on its control socket: one line, no process.

    import panelstate
    if panelstate.shown('widgets'): ...        # 'quick', 'drawer', 'widgets', 'launcher', 'hotspot', 'monitor'

A widget that reads the system or runs a program to draw has nothing to do while nobody sees it: it asks first, and waits
a second when the answer is no. With a shell that has `watch` (0.24.64) one socket stays open and the compositor sends a line only when a panel changes: no
question, no wake-up of the shell. Older ones are asked with `state`. No answer at all (no compositor, an old one) counts as shown."""
import os
import socket
import time


def state(timeout=1.0):
    path = os.environ.get('CARBONIAN_SHELL_SOCK') or os.path.join(
        os.environ.get('XDG_RUNTIME_DIR') or f'/run/user/{os.getuid()}', 'carbonian-shell.sock')
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
            s.settimeout(timeout)
            s.connect(path)
            s.sendall(b'state\n')
            out = b''
            while True:
                chunk = s.recv(512)
                if not chunk:
                    break
                out += chunk
    except OSError:
        return None
    out = out.decode(errors='replace').strip()
    return out if out.startswith('ok') else None


_watch = None        # the open `watch` socket (shell 0.24.64+): the compositor sends a line only when a panel changes
_buf = b''
_last = None         # the last state line seen on it
_retry_at = 0.0      # an older shell answers `error` to watch: ask again now and then


def _sock_path():
    return os.environ.get('CARBONIAN_SHELL_SOCK') or os.path.join(
        os.environ.get('XDG_RUNTIME_DIR') or f'/run/user/{os.getuid()}', 'carbonian-shell.sock')


def watch_fd():
    """The watch socket's descriptor, to put in a select() next to other things (None: no watch, poll with state()).
    Call drain() when it is readable."""
    global _watch, _buf, _last, _retry_at
    if _watch is not None:
        return _watch.fileno()
    if time.monotonic() < _retry_at:
        return None
    _buf, _last = b'', None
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
        try:
            s.close()
        except (OSError, UnboundLocalError):
            pass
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
            return f'{name}=1' in _last
    s = state()
    return s is None or f'{name}=1' in s
