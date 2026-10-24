"""Tests for carbonian-map: projection, Braille canvas, commands, --once and the control socket."""
import importlib.machinery
import importlib.util
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
PROG = os.path.join(HERE, 'carbonian-map')
_loader = importlib.machinery.SourceFileLoader('carbonian_map', PROG)
_spec = importlib.util.spec_from_loader('carbonian_map', _loader)
cm = importlib.util.module_from_spec(_spec)
_loader.exec_module(cm)

NOCONF = {'CARBONIAN_MAP_CONF': '/dev/null'}


def new_map(cols=100, rows=30):
    old = os.environ.get('CARBONIAN_MAP_CONF')
    os.environ['CARBONIAN_MAP_CONF'] = '/dev/null'
    try:
        m = cm.Map()
    finally:
        if old is None:
            del os.environ['CARBONIAN_MAP_CONF']
        else:
            os.environ['CARBONIAN_MAP_CONF'] = old
    m.set_size(cols, rows)
    return m


def run_once(*args):
    env = dict(os.environ, **NOCONF)
    r = subprocess.run([sys.executable, PROG, '--once'] + list(args), capture_output=True,
                       text=True, env=env, timeout=60)
    return r


class Projection(unittest.TestCase):
    def test_round_trip(self):
        for lat, lon in ((0, 0), (-23.55, -46.63), (51.5, -0.12), (80, 170), (-60, -179)):
            x, y = cm.to_merc(lat, lon)
            la, lo = cm.from_merc(x, y)
            self.assertAlmostEqual(lat, la, places=6)
            self.assertAlmostEqual(lon, lo, places=6)

    def test_known_points(self):
        self.assertEqual(cm.to_merc(0, 0), (0.5, 0.5))
        self.assertAlmostEqual(cm.to_merc(0, -180)[0], 0.0)
        self.assertLess(cm.to_merc(60, 0)[1], 0.5)        # north is up

    def test_poles_are_clamped(self):
        x, y = cm.to_merc(90, 0)
        self.assertTrue(-1e-6 < y < 0.01)


class CanvasTests(unittest.TestCase):
    def test_cell_encoding(self):
        cv = cm.Canvas(2, 1)
        cv.dot(0, 0, 1, 1)
        self.assertEqual(cv.mask[0], 0x01)
        cv.dot(1, 0, 1, 1)
        cv.dot(0, 3, 1, 1)
        cv.dot(1, 3, 1, 1)
        self.assertEqual(cv.mask[0], 0x01 | 0x08 | 0x40 | 0x80)
        for x, y in ((0, 1), (0, 2), (1, 1), (1, 2)):
            cv.dot(x, y, 1, 1)
        self.assertEqual(cv.mask[0], 0xFF)
        self.assertEqual(chr(0x2800 + cv.mask[0]), '⣿')
        cv.dot(2, 0, 1, 1)                                # second cell
        self.assertEqual(cv.mask[1], 0x01)

    def test_out_of_bounds_is_ignored(self):
        cv = cm.Canvas(2, 2)
        cv.dot(-1, 0, 1, 1)
        cv.dot(4, 0, 1, 1)
        cv.dot(0, 8, 1, 1)
        self.assertEqual(sum(cv.mask), 0)

    def test_horizontal_line(self):
        cv = cm.Canvas(4, 1)
        cv.line(0, 0, 7, 0, 1, 2)
        self.assertEqual(cv.mask, [0x09] * 4)             # top row of dots in every cell

    def test_diagonal_and_clipping(self):
        cv = cm.Canvas(4, 2)
        cv.line(0, 0, 7, 7, 1, 2)
        dots = sum(bin(m).count('1') for m in cv.mask)
        self.assertEqual(dots, 8)
        cv2 = cm.Canvas(4, 2)
        cv2.line(-1e9, 3, 1e9, 3, 1, 2)                   # huge segment: clipped, fast, no crash
        self.assertEqual(sum(bin(m).count('1') for m in cv2.mask), 8)
        cv3 = cm.Canvas(4, 2)
        cv3.line(-50, -50, -10, -10, 1, 2)                # entirely outside
        self.assertEqual(sum(cv3.mask), 0)

    def test_priority_wins_colour(self):
        cv = cm.Canvas(1, 1)
        cv.dot(0, 0, 5, 12)
        cv.dot(1, 0, 2, 3)
        self.assertEqual(cv.color[0], 12)
        self.assertEqual(cv.mask[0], 0x09)


class Commands(unittest.TestCase):
    def setUp(self):
        self.m = new_map()

    def ex(self, line):
        return cm.execute(self.m, line)

    def test_pin_route_circle_list(self):
        self.assertTrue(self.ex('pin a -23.5 -46.6 Hello world').startswith('ok'))
        self.assertTrue(self.ex('route r color=5 -23.5,-46.6 -23.6,-46.7').startswith('ok'))
        self.assertTrue(self.ex('circle c -23.5 -46.6 2.5 ring').startswith('ok'))
        self.assertTrue(self.ex('label t -23.5 -46.6 just text').startswith('ok'))
        lst = self.ex('list').split('\n')
        self.assertEqual(lst[0], 'ok 4')
        self.assertEqual(len(lst), 5)
        self.assertEqual(self.m.overlays['r'].color, 5)

    def test_replace_and_remove(self):
        self.ex('pin a 1 2 one')
        self.ex('pin a 3 4 two')
        self.assertEqual(len(self.m.overlays), 1)
        self.assertIn('two', self.ex('list'))
        self.assertTrue(self.ex('rm a').startswith('ok'))
        self.assertTrue(self.ex('rm a').startswith('error'))
        self.ex('pin b 1 2')
        self.assertEqual(self.ex('clear'), 'ok')
        self.assertEqual(len(self.m.overlays), 0)

    def test_bad_input(self):
        bad = ['', 'frobnicate', 'pin', 'pin a', 'pin a 1', 'pin a 91 0', 'pin a 0 181', 'pin a x y',
               'pin a nan 0', 'pin bad/id 1 2', 'pin ' + 'a' * 33 + ' 1 2', 'route r 1,2',
               'route r 1,2 3', 'route r 1,2 3,4,5', 'route r 1,2 200,4', 'route r color=99 1,2 3,4',
               'circle c 1 2', 'circle c 1 2 0', 'circle c 1 2 -5', 'circle c 1 2 99999',
               'label l 1 2', 'geojson g', 'geojson g /nonexistent/file', 'geojson g /etc',
               'goto 1', 'goto 100 0', 'goto 0 0 99', 'zoom', 'zoom abc', 'zoom 25', 'rm', 'fit']
        for line in bad:
            r = self.ex(line)
            self.assertTrue(r.startswith('error: '), '%r -> %r' % (line, r))
        self.assertEqual(len(self.m.overlays), 0)

    def test_labels_cannot_inject_escapes(self):
        self.ex('pin a 1 2 hi\x1b[31m\x07there')
        label = self.m.overlays['a'].pins[0][2]
        self.assertNotIn('\x1b', label)
        self.assertNotIn('\x07', label)

    def test_caps(self):
        for i in range(cm.MAX_OVERLAYS):
            self.assertTrue(self.ex('pin p%d 1 2' % i).startswith('ok'))
        self.assertTrue(self.ex('pin extra 1 2').startswith('error: too many overlays'))
        self.assertTrue(self.ex('pin p0 3 4').startswith('ok'))       # replacing is still fine
        self.ex('clear')
        pts = ' '.join('1,%d' % (i % 100) for i in range(cm.MAX_POINTS + 1))
        self.assertTrue(self.ex('route big ' + pts).startswith('error: too many points'))

    def test_goto_zoom_get(self):
        self.assertEqual(self.ex('goto 10 20 5'), 'ok')
        lat, lon, z, cols, rows = self.ex('get').split()[1:]
        self.assertAlmostEqual(float(lat), 10, places=4)
        self.assertAlmostEqual(float(lon), 20, places=4)
        self.assertEqual((float(z), int(cols), int(rows)), (5.0, 100, 30))
        self.ex('zoom 7.5')
        self.assertEqual(self.m.zoom, 7.5)

    def test_fit(self):
        self.ex('pin a -23.5 -46.6')
        self.ex('pin b -23.6 -46.7')
        self.assertEqual(self.ex('fit'), 'ok')
        lat, lon = self.m.centre()
        self.assertAlmostEqual(lat, -23.55, places=1)
        self.assertGreater(self.m.zoom, 9)

    def test_geojson(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, 'x.geojson')
            with open(p, 'w') as f:
                json.dump({'type': 'FeatureCollection', 'features': [
                    {'type': 'Feature', 'properties': {'name': 'Home'},
                     'geometry': {'type': 'Point', 'coordinates': [-46.63, -23.55]}},
                    {'type': 'Feature', 'properties': {},
                     'geometry': {'type': 'LineString',
                                  'coordinates': [[-46.63, -23.55], [-46.65, -23.56], [-46.7, -23.6]]}},
                    {'type': 'Feature', 'properties': {},
                     'geometry': {'type': 'MultiPolygon', 'coordinates': [
                         [[[-46.6, -23.5], [-46.5, -23.5], [-46.5, -23.6], [-46.6, -23.5]]]]}},
                ]}, f)
            r = self.ex('geojson g ' + p)
            self.assertTrue(r.startswith('ok'), r)
            ov = self.m.overlays['g']
            self.assertEqual(ov.pins[0][2], 'Home')
            self.assertGreaterEqual(len(ov.lines), 2)
            bad = os.path.join(d, 'bad.json')
            with open(bad, 'w') as f:
                f.write('{"type": "Point", "coordinates": [500, 0]}')
            self.assertTrue(self.ex('geojson b ' + bad).startswith('error'))
            with open(bad, 'w') as f:
                f.write('not json')
            self.assertTrue(self.ex('geojson b ' + bad).startswith('error'))
            big = os.path.join(d, 'big.json')
            with open(big, 'w') as f:
                f.write(' ' * (cm.MAX_FILE + 1))
            self.assertIn('too large', self.ex('geojson b ' + big))

    def test_snapshot_has_label(self):
        self.ex('goto -23.55 -46.63 11')
        self.ex('pin a -23.55 -46.63 Marco')
        snap = self.ex('snapshot').split('\n')
        self.assertEqual(snap[0], 'ok')
        self.assertEqual(len(snap) - 1, 30)
        self.assertTrue(any('Marco' in ln for ln in snap))
        self.assertFalse(any('\x1b' in ln for ln in snap))


class Input(unittest.TestCase):
    def test_keys_and_mouse(self):
        ev, rest = cm.parse_input(b'q\x1b[A\x1bOB+\x1b[<64;10;5M\x1b[<0;3;4M')
        self.assertEqual(ev[0], ('key', 'q'))
        self.assertEqual(ev[1], ('key', 'up'))
        self.assertEqual(ev[2], ('key', 'down'))
        self.assertEqual(ev[3], ('key', '+'))
        self.assertEqual(ev[4], ('mouse', 64, 9, 4, True))
        self.assertEqual(ev[5], ('mouse', 0, 2, 3, True))
        self.assertEqual(rest, b'')
        ev, rest = cm.parse_input(b'\x1b[<6')               # cut in the middle: wait for more
        self.assertEqual((ev, rest), ([], b'\x1b[<6'))
        self.assertEqual(cm.parse_input(b'\x1b')[0], [('key', 'esc')])


class Frames(unittest.TestCase):
    def test_once_saopaulo(self):
        r = run_once('--size', '100x30', '--pin', '-23.5505,-46.6333,Se')
        self.assertEqual(r.returncode, 0, r.stderr)
        rows = r.stdout.split('\n')
        if rows[-1] == '':
            rows.pop()
        self.assertEqual(len(rows), 30)
        self.assertTrue(all(len(x) == 100 for x in rows))
        self.assertTrue(any('Se' in x for x in rows[:-1]))
        self.assertIn('OpenStreetMap', rows[-1])
        self.assertGreater(sum(1 for ch in r.stdout if 0x2801 <= ord(ch) <= 0x28ff), 300)
        self.assertNotIn('\x1b', r.stdout)

    def test_once_world(self):
        r = run_once('--size', '120x40', '--center', '20,0', '--zoom', '0.3')
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertGreater(sum(1 for ch in r.stdout if 0x2801 <= ord(ch) <= 0x28ff), 400)
        self.assertNotIn('OpenStreetMap contributors, Natural Earth\x1b', r.stdout)

    def test_once_ansi_uses_only_basic_colours(self):
        r = run_once('--size', '80x24', '--ansi', '--route', '-23.55,-46.63:-23.6,-46.7')
        self.assertEqual(r.returncode, 0, r.stderr)
        import re
        codes = set(re.findall(r'\x1b\[([0-9;]*)m', r.stdout))
        self.assertTrue(codes)
        for c in codes:
            self.assertTrue(c in ('0', '39') or (c.isdigit() and (30 <= int(c) <= 37 or 90 <= int(c) <= 97)), c)
        self.assertIn('\x1b[95m', r.stdout)                 # the route, bright magenta

    def test_once_bad_args(self):
        r = run_once('--zoom')
        self.assertNotEqual(r.returncode, 0)

    def test_conf_layers(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, 'map.conf')
            with open(p, 'w') as f:
                f.write('# test\nstart 10N 20E 6\nlayer places off\nlayer mine ne_110m_admin_0_countries.geojson '
                        'countries 0 9 red\nlayer broken\nstart oops\n')
            m = cm.Map(conf=p)
            self.assertAlmostEqual(m.start[0], 10)
            self.assertEqual(m.start[2], 6.0)
            self.assertFalse([ly for ly in m.layers if ly.name == 'places'][0].enabled)
            self.assertEqual([ly for ly in m.layers if ly.name == 'mine'][0].color, 1)


class Socket(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix='cmt')           # short: sun_path is 108 bytes
        self.env = dict(os.environ, XDG_RUNTIME_DIR=self.dir, **NOCONF)
        self.path = os.path.join(self.dir, 'carbonian-map.sock')
        self.master, slave = os.openpty()
        import fcntl
        import struct
        import termios
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 30, 100, 0, 0))
        self.proc = subprocess.Popen([sys.executable, PROG], stdin=slave, stdout=slave, stderr=subprocess.PIPE,
                                     env=self.env, start_new_session=True)
        os.close(slave)
        for _ in range(100):
            if os.path.exists(self.path):
                break
            time.sleep(0.05)
        self.assertTrue(os.path.exists(self.path), 'the map did not start')
        self.drain()

    def drain(self):
        """Read what the map draws, like a terminal would; otherwise its writes fill the pty and block."""
        def pump():
            while True:
                try:
                    if not os.read(self.master, 65536):
                        return
                except OSError:
                    return
        threading.Thread(target=pump, daemon=True).start()

    def tearDown(self):
        if self.proc.poll() is None:
            self.proc.terminate()
            self.proc.wait(timeout=5)
        self.proc.stderr.close()
        os.close(self.master)
        shutil.rmtree(self.dir, ignore_errors=True)

    def ask(self, cmd):
        s = socket.socket(socket.AF_UNIX)
        s.connect(self.path)
        s.sendall(cmd.encode() + b'\n')
        s.shutdown(socket.SHUT_WR)
        data = b''
        while True:
            c = s.recv(65536)
            if not c:
                break
            data += c
        s.close()
        return data.decode().rstrip('\n')

    def cli(self, *args):
        return subprocess.run([sys.executable, PROG] + list(args), capture_output=True, text=True,
                              env=self.env, timeout=30)

    def test_round_trip(self):
        self.assertEqual(oct(os.stat(self.path).st_mode & 0o777), '0o600')
        self.assertEqual(self.ask('goto -23.55 -46.63 11'), 'ok')
        self.assertTrue(self.ask('pin casa -23.55 -46.63 Casa').startswith('ok'))
        self.assertTrue(self.ask('route r1 -23.55,-46.63 -23.58,-46.68').startswith('ok'))
        self.assertTrue(self.ask('circle c1 -23.53 -46.60 2 raio').startswith('ok'))
        lst = self.ask('list').split('\n')
        self.assertEqual(lst[0], 'ok 3')
        self.assertTrue(any(ln.startswith('casa pin') for ln in lst))
        snap = self.ask('snapshot')
        self.assertTrue(snap.startswith('ok\n'))
        self.assertIn('Casa', snap)
        self.assertIn('raio', snap)
        self.assertEqual(self.ask('rm r1'), 'ok')
        self.assertTrue(self.ask('rm r1').startswith('error'))
        self.assertEqual(self.ask('clear'), 'ok')
        self.assertEqual(self.ask('list'), 'ok 0')
        self.assertTrue(self.ask('get').startswith('ok -23.55'))
        self.assertTrue(self.ask('garbage ' * 3).startswith('error'))

    def test_client_exit_codes(self):
        r = self.cli('pin', 'a', '1', '2', 'x')
        self.assertEqual((r.returncode, r.stdout.split()[0]), (0, 'ok'))
        r = self.cli('pin', 'a', '1')
        self.assertEqual(r.returncode, 1)
        self.assertIn('error:', r.stdout)
        self.assertIn('a pin', self.cli('list').stdout)

    def test_geojson_relative_path(self):
        with open(os.path.join(self.dir, 'r.geojson'), 'w') as f:
            json.dump({'type': 'LineString', 'coordinates': [[-46.6, -23.5], [-46.7, -23.6]]}, f)
        r = subprocess.run([sys.executable, PROG, 'geojson', 'rt', 'r.geojson'], capture_output=True, text=True,
                           env=self.env, cwd=self.dir, timeout=30)
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_slow_and_broken_clients_do_not_block(self):
        slow = socket.socket(socket.AF_UNIX)
        slow.connect(self.path)
        slow.sendall(b'pin half 1 2')                       # no newline yet
        junk = socket.socket(socket.AF_UNIX)
        junk.connect(self.path)
        junk.sendall(b'\xff\xfe\x00 garbage\n')
        self.assertTrue(self.ask('pin fast 1 2').startswith('ok'))
        self.assertTrue(junk.recv(100).startswith(b'error'))
        slow.sendall(b' label\n')
        slow.shutdown(socket.SHUT_WR)
        self.assertTrue(slow.recv(100).startswith(b'ok'))
        slow.close()
        junk.close()
        self.assertEqual(self.ask('list').split('\n')[0], 'ok 2')

    def test_keys_and_clean_exit(self):
        os.write(self.master, b'+')
        time.sleep(0.3)
        self.assertGreater(float(self.ask('get').split()[3]), 11.0 - 0.01)
        os.write(self.master, b'q')
        self.proc.wait(timeout=5)
        self.assertEqual(self.proc.returncode, 0)
        self.assertFalse(os.path.exists(self.path))

    def test_sigterm_removes_socket(self):
        self.proc.terminate()
        self.proc.wait(timeout=5)
        self.assertFalse(os.path.exists(self.path))

    def test_second_instance_refuses(self):
        master, slave = os.openpty()
        r = subprocess.run([sys.executable, PROG], stdin=slave, stdout=slave, stderr=subprocess.PIPE,
                           env=self.env, timeout=10)
        os.close(master)
        os.close(slave)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn('already running', r.stderr.decode())
        self.assertTrue(os.path.exists(self.path))          # and it did not steal the first one's socket


class NoMap(unittest.TestCase):
    def test_client_without_tui(self):
        d = tempfile.mkdtemp(prefix='cmt')
        try:
            r = subprocess.run([sys.executable, PROG, 'list'], capture_output=True, text=True,
                               env=dict(os.environ, XDG_RUNTIME_DIR=d), timeout=10)
            self.assertEqual(r.returncode, 1)
            self.assertIn('no map is running', r.stderr)
        finally:
            shutil.rmtree(d)


if __name__ == '__main__':
    unittest.main()
