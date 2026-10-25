"""carbonian.panelstate against a fake compositor control socket (no display, no compositor)."""
import os
import pathlib
import socket
import sys
import tempfile
import threading
import unittest
from unittest import mock

REPO = pathlib.Path(__file__).resolve().parents[2]
sys.dont_write_bytecode = True
sys.path.insert(0, str(REPO / 'branding' / 'python3-carbonian' / 'usr' / 'lib' / 'python3' / 'dist-packages'))
from carbonian import panelstate   # noqa: E402


class FakeShell:
    """Answers one connection per reply on a UNIX socket, as carbonian-shell's `state` verb does."""

    def __init__(self, path, replies):
        self.path, self.replies, self.asked = path, list(replies), []
        self.srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.srv.bind(path)
        self.srv.listen(4)
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self):
        for reply in self.replies:
            conn, _ = self.srv.accept()
            with conn:
                self.asked.append(conn.recv(64))
                if reply is not None:
                    conn.sendall(reply)

    def close(self):
        self.thread.join(2)
        self.srv.close()


class PanelState(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.sock = os.path.join(self.tmp.name, 'carbonian-shell.sock')
        self.env = mock.patch.dict(os.environ, {'CARBONIAN_SHELL_SOCK': self.sock})
        self.env.start()

    def tearDown(self):
        self.env.stop()
        self.tmp.cleanup()

    def serve(self, *replies):
        shell = FakeShell(self.sock, replies)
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


if __name__ == '__main__':
    unittest.main()
