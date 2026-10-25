"""Is a panel on screen? The compositor knows, and says so on its control socket: one line, no process.

    import panelstate
    if panelstate.shown('widgets'): ...        # 'quick', 'drawer', 'widgets', 'launcher', 'hotspot', 'monitor'

A widget that reads the system or runs a program to draw has nothing to do while nobody sees it: it asks first, and waits
a second when the answer is no. No answer at all (no compositor, an old one) counts as shown."""
import os
import socket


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


def shown(name):
    s = state()
    return s is None or f'{name}=1' in s
