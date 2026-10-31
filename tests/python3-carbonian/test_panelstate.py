"""carbonian.panelstate against a fake compositor control socket (no display, no compositor)."""
import os
import pathlib
import socket
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock

REPO = pathlib.Path(__file__).resolve().parents[2]
sys.dont_write_bytecode = True
sys.path.insert(0, str(REPO / 'branding' / 'python3-carbonian' / 'usr' / 'lib' / 'python3' / 'dist-packages'))
from carbonian import panelstate   # noqa: E402


class FakeShell:
    """Answers one `state` connection per reply on a UNIX socket, as carbonian-shell's `state` verb does. `watch` gets an
    error, as from a shell older than 0.24.64, and uses no reply."""

    def __init__(self, path, replies):
        self.path, self.replies, self.asked = path, list(replies), []
        self.srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.srv.bind(path)
        self.srv.listen(4)
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self):
        replies = iter(self.replies)
        while True:
            try:
                conn, _ = self.srv.accept()
            except OSError:
                return
            with conn:
                verb = conn.recv(64)
                if verb.startswith(b'watch'):
                    conn.sendall(b'error unknown verb\n')
                    continue
                self.asked.append(verb)
                reply = next(replies, None)
                if reply is not None:
                    conn.sendall(reply)
            if len(self.asked) == len(self.replies):
                return

    def close(self):
        self.thread.join(2)
        self.srv.close()


class WatchShell:
    """A shell with `watch` (0.24.64+): the state line at once, then again at each change (set())."""

    def __init__(self, path, line):
        self.line, self.watchers = line, []
        self.srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.srv.bind(path)
        self.srv.listen(4)
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            try:
                conn, _ = self.srv.accept()
            except OSError:
                return
            verb = conn.recv(64)
            conn.sendall(self.line)
            if verb.startswith(b'watch'):
                self.watchers.append(conn)
            else:
                conn.close()

    def set(self, line):
        self.line = line
        for c in self.watchers:
            c.sendall(line)

    def close(self):
        self.srv.close()
        for c in self.watchers:
            c.close()


class PanelState(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.sock = os.path.join(self.tmp.name, 'carbonian-shell.sock')
        self.env = mock.patch.dict(os.environ, {'CARBONIAN_SHELL_SOCK': self.sock})
        self.env.start()
        # the module keeps its watch connection between calls: every test starts without one
        if panelstate._watch is not None:
            panelstate._watch.close()
        panelstate._watch, panelstate._retry_at = None, 0.0
        panelstate._seen.clear()

    def tearDown(self):
        self.env.stop()
        self.tmp.cleanup()

    def serve(self, *replies):
        shell = FakeShell(self.sock, replies)
        self.addCleanup(shell.close)
        return shell

    def watching(self, line):
        shell = WatchShell(self.sock, line)
        self.addCleanup(shell.close)
        return shell

    def test_state_asks_and_returns_the_line(self):
        shell = self.serve(b'ok quick=0 widgets=1 drawer=0\n')
        self.assertEqual(panelstate.state(), 'ok quick=0 widgets=1 drawer=0')
        shell.close()
        self.assertEqual(shell.asked, [b'state\n'])

    def test_shown_and_hidden(self):
        self.serve(b'ok quick=0 widgets=1\n', b'ok quick=0 widgets=1\n')
        self.assertTrue(panelstate.shown('widgets'))
        self.assertFalse(panelstate.shown('quick'))

    def test_error_reply_is_no_answer(self):
        self.serve(b'error unknown verb\n')
        self.assertIsNone(panelstate.state())

    def test_no_compositor_counts_as_shown(self):
        self.assertIsNone(panelstate.state())          # nothing listens on the path
        self.assertTrue(panelstate.shown('widgets'))

    def test_default_path_is_the_runtime_dir(self):
        with mock.patch.dict(os.environ, {'XDG_RUNTIME_DIR': self.tmp.name}):
            del os.environ['CARBONIAN_SHELL_SOCK']
            self.serve(b'ok widgets=0\n')
            self.assertFalse(panelstate.shown('widgets'))

    def test_watch_follows_the_changes(self):
        shell = self.watching(b'ok widgets=0 quick=0\n')
        self.assertFalse(panelstate.shown('widgets'))
        self.assertIsNotNone(panelstate.watch_fd())
        shell.set(b'ok widgets=1 quick=0\n')
        time.sleep(0.1)
        self.assertTrue(panelstate.shown('widgets'))

    def test_wait_hidden_sleeps_until_shown(self):
        shell = self.watching(b'ok widgets=0\n')
        self.assertFalse(panelstate.shown('widgets'))
        threading.Timer(0.6, shell.set, [b'ok widgets=1\n']).start()
        t = time.monotonic()
        panelstate.wait('widgets', 0.1)               # hidden: the 0.1 s does not count, the change does
        self.assertGreater(time.monotonic() - t, 0.5)
        self.assertTrue(panelstate.shown('widgets'))

    def test_wait_shown_takes_the_seconds(self):
        self.watching(b'ok widgets=1\n')
        self.assertTrue(panelstate.shown('widgets'))
        t = time.monotonic()
        self.assertEqual(panelstate.wait('widgets', 0.2), [])
        self.assertLess(time.monotonic() - t, 0.5)

    def test_wait_returns_the_ready_fds(self):
        self.watching(b'ok widgets=1\n')
        panelstate.shown('widgets')
        r, w = os.pipe()
        self.addCleanup(os.close, r)
        self.addCleanup(os.close, w)
        os.write(w, b'k')
        self.assertEqual(panelstate.wait('widgets', 5, [r]), [r])

    def test_wait_hidden_without_watch_looks_each_second(self):
        self.serve(b'ok widgets=0\n')
        self.assertFalse(panelstate.shown('widgets'))
        t = time.monotonic()
        panelstate.wait('widgets', 30)
        self.assertLess(time.monotonic() - t, 1.5)


if __name__ == '__main__':
    unittest.main()
