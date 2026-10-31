#!/usr/bin/env python3
"""Tests carbonian-pause-hidden (carbonian-theme's /usr/lib/carbonian/pause-hidden; a Python script until theme 122, Rust since) against a fake compositor socket: the command runs while the panel is shown, is stopped (state T) while it is hidden, runs again when
shown, ends with the wrapper (SIGKILL of the wrapper takes it along; SIGTERM too, even stopped) and its exit status is passed on. Usage: test.py [PATH-TO-pause-hidden [legacy]]; a Python script given as the path runs under this Python"""
import os, signal, socket, subprocess, sys, tempfile, threading, time
HERE = os.path.dirname(os.path.abspath(__file__))
# default: cargo's build here (cargo build --release), else the installed one
BUILT = os.path.join(HERE, 'target', 'release', 'carbonian-pause-hidden')
WRAP = sys.argv[1] if len(sys.argv) > 1 else BUILT if os.path.exists(BUILT) else '/usr/bin/carbonian-pause-hidden'
LEGACY = 'legacy' in sys.argv[2:]   # a shell older than 0.24.64: `watch` is an error, `state` is polled
# a script runs under this Python (PYTHONPATH: the repository's python3-carbonian); a binary (carbonian-pause-hidden) by itself
RUN = [sys.executable, WRAP] if b'python' in open(WRAP, 'rb').readline() else [WRAP]
LIB = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'branding', 'python3-carbonian', 'usr', 'lib', 'python3', 'dist-packages')
work = tempfile.mkdtemp(prefix='pause-hidden.')
sock = os.path.join(work, 'shell.sock')
state = {'text': b'ok session drawer=0 widgets=1 quick=0 launcher=0 overview=0 hotspot=0 monitor=0\n'}
srv = socket.socket(socket.AF_UNIX); srv.bind(sock); srv.listen(4)
watchers = []
def push():   # a new state line to every open `watch`
    for c in list(watchers):
        try: c.sendall(state['text'])
        except OSError: watchers.remove(c)
def set_widgets(shown):
    state['text'] = state['text'].replace(b'widgets=%d' % (not shown), b'widgets=%d' % shown); push()
def serve():
    while True:
        try: c, _ = srv.accept()
        except OSError: return
        if c.recv(64).startswith(b'watch'):
            if LEGACY:
                c.sendall(b'error: unknown verb\n'); c.close()
            else:
                c.sendall(state['text']); watchers.append(c)
        else:
            c.sendall(state['text']); c.close()
threading.Thread(target=serve, daemon=True).start()
env = dict(os.environ, CARBONIAN_SHELL_SOCK=sock, PYTHONPATH=LIB)
out = os.path.join(work, 'out')
ok = True
def check(name, cond):
    global ok
    print('%-52s %s' % (name, 'ok' if cond else 'FAIL')); ok = ok and cond
def size(): return os.path.getsize(out) if os.path.exists(out) else 0
def stat(pid):
    try: return open('/proc/%d/stat' % pid).read().rsplit(')', 1)[1].split()[0]
    except OSError: return None
def child_of(pid):
    kids = subprocess.run(['pgrep', '-P', str(pid)], capture_output=True, text=True).stdout.split()
    return int(kids[0]) if kids else None
p = subprocess.Popen([*RUN, 'widgets', 'sh', '-c', 'while :; do echo x; sleep 0.05; done >> %s' % out], env=env)
time.sleep(5)
kid = child_of(p.pid)
a = size(); time.sleep(1.5); check('runs while the panel is shown', size() > a)
set_widgets(0); time.sleep(2.5)
a = size(); time.sleep(1.5)
check('stopped while it is hidden (output stops)', size() == a and stat(kid) == 'T')
set_widgets(1); time.sleep(2.5)
a = size(); time.sleep(1.5); check('runs again when shown', size() > a and stat(kid) != 'T')
set_widgets(0); time.sleep(2.5)
check('hidden again: stopped', stat(kid) == 'T')
p.terminate(); p.wait(timeout=5); time.sleep(0.5)
check('SIGTERM of the wrapper ends a STOPPED command too', stat(kid) is None)
# the wrapper killed hard takes the command along
p = subprocess.Popen([*RUN, 'widgets', 'sleep', '60'], env=env); time.sleep(2); kid = child_of(p.pid)
p.kill(); p.wait(); time.sleep(0.7)
check('SIGKILL of the wrapper takes the command along', stat(kid) is None)
r = subprocess.run([*RUN, 'widgets', 'sh', '-c', 'exit 7'], env=env)
check('the exit status is passed on', r.returncode == 7)
state['text'] = b''     # no answer from the compositor: counts as shown
p = subprocess.Popen([*RUN, 'widgets', 'sleep', '60'], env=env); time.sleep(6); kid = child_of(p.pid)
check('no answer from the compositor counts as shown', stat(kid) != 'T')
p.terminate(); p.wait(timeout=5)
srv.close()
import shutil; shutil.rmtree(work, ignore_errors=True)
sys.exit(0 if ok else 1)
