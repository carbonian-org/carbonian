"""Tests for carbonian-map: projection, Braille canvas, commands, --once, the control socket, and the pixel
(sixel) mode: font, palette, rasteriser, sixel encoder, PNG, terminal probing."""
import importlib.machinery
import importlib.util
import json
import os
import re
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

PALETTE_TOML = '''# a test palette
name = "test"

[ansi]
black          = "#000000"
red            = "#ff0000"
green          = "#00ff00"
yellow         = "#ffff00"
blue           = "#0000ff"
magenta        = "#ff00ff"
cyan           = "#00ffff"
white          = "#c0c0c0"
bright_black   = "#404040"
bright_red     = "#ff8080"
bright_green   = "#80ff80"
bright_yellow  = "#ffff80"
bright_blue    = "#8080ff"
bright_magenta = "#ff80ff"
bright_cyan    = "#80ffff"
bright_white   = "#ffffff"

[tones]
idle_bg = "#101010"   # the land
idle_fg = "#808080"
'''
_PALDIR = tempfile.mkdtemp(prefix='cmp')
PALETTE_FILE = os.path.join(_PALDIR, 'test.toml')
with open(PALETTE_FILE, 'w') as _f:
    _f.write(PALETTE_TOML)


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


def run_once(*args, binary=False):
    env = dict(os.environ, **NOCONF)
    r = subprocess.run([sys.executable, PROG, '--once'] + list(args), capture_output=True,
                       text=not binary, env=env, timeout=60)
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
        self.env = dict(os.environ, XDG_RUNTIME_DIR=self.dir, CARBONIAN_MAP_SIXEL='yes',
                        CARBONIAN_PALETTE_FILE=PALETTE_FILE, **NOCONF)
        self.out = bytearray()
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
                    data = os.read(self.master, 65536)
                    if not data:
                        return
                    self.out += data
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

    def wait_for(self, needle, secs=5.0):
        end = time.time() + secs
        while time.time() < end:
            if needle in bytes(self.out):
                return True
            time.sleep(0.05)
        return False

    def test_mode_toggle(self):
        self.assertEqual(self.ask('mode'), 'ok braille')
        self.assertTrue(self.ask('goto -23.55 -46.63 11').startswith('ok'))
        self.assertTrue(self.ask('pin casa -23.55 -46.63 Casa').startswith('ok'))
        self.assertEqual(self.ask('mode pixel'), 'ok pixel')
        self.assertTrue(self.wait_for(b'\x1bP0;1;0q'), 'no sixel image was sent')
        self.assertEqual(self.ask('mode'), 'ok pixel')
        self.assertEqual(self.ask('get').split()[0], 'ok')
        snap = self.ask('snapshot')
        self.assertTrue(snap.startswith('ok\n'))
        self.assertIn('Casa', snap)                         # the label text, like in Braille
        self.assertNotIn('\u2800', snap)
        self.assertIn('[pixel x2]', snap)
        self.assertEqual(self.ask('scale 3'), 'ok')
        self.assertTrue(self.ask('scale 9').startswith('error'))
        self.assertEqual(self.ask('reload'), 'ok')
        self.assertEqual(self.ask('mode braille'), 'ok braille')
        self.assertTrue(self.ask('mode sixel').startswith('error'))
        self.assertTrue(any(0x2801 <= ord(ch) <= 0x28ff for ch in self.ask('snapshot')))

    def test_keys_m_and_scale(self):
        os.write(self.master, b'm')
        self.assertTrue(self.wait_for(b'\x1bP0;1;0q'))
        self.assertEqual(self.ask('mode'), 'ok pixel')
        os.write(self.master, b's')
        time.sleep(0.4)
        self.assertIn('x3]', self.ask('snapshot'))
        os.write(self.master, b'm')
        time.sleep(0.4)
        self.assertEqual(self.ask('mode'), 'ok braille')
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


class PixelTests(unittest.TestCase):
    """Font, palette, rasteriser, sixel, PNG, probing."""

    def pixel_map(self, w=32, h=16, scale=1):
        m = new_map(10, 3)
        m.palette_choice = PALETTE_FILE
        m.mode = 'pixel'
        m.pixel_scale = scale
        m.px_area = (w * scale, h * scale)
        m.layers = []
        return m

    # -- font

    def test_font_glyphs_are_7_rows_of_5(self):
        for ch, (up, core, down) in cm.FONT.items():
            self.assertEqual(len(core), 7, ch)
            for row in up + core + down:
                self.assertEqual(len(row), 5, ch)
                self.assertFalse(set(row) - set('.#'), ch)
            self.assertLessEqual(len(up), 2)
            self.assertLessEqual(len(down), 2)
        for ch in ' !0123456789ABCXYZabcxyz.,:;-()/%\'?':
            self.assertIn(ch, cm.FONT)
        self.assertTrue(any('#' in r for r in cm.FONT['A'][1]))

    def test_font_has_portuguese_accents(self):
        for ch in '\u00e1\u00e9\u00ed\u00f3\u00fa\u00e2\u00ea\u00f4\u00e3\u00f5\u00e7\u00c1\u00c9\u00cd\u00d3\u00da'\
                  '\u00c2\u00ca\u00d4\u00c3\u00d5\u00c7\u00e0\u00fc':
            self.assertIn(ch, cm.FONT, ch)
        # an accented glyph differs from its base, and keeps the base underneath
        self.assertNotEqual(cm.FONT['\u00e1'][1], cm.FONT['a'][1])
        self.assertEqual(cm.FONT['\u00e1'][1][2:], cm.FONT['a'][1][2:])
        self.assertEqual(cm.FONT['\u00c1'][1], cm.FONT['A'][1])
        self.assertEqual(len(cm.FONT['\u00c1'][0]), 2)
        self.assertEqual(len(cm.FONT['\u00e7'][2]), 1)

    def test_font_fallbacks_and_metrics(self):
        self.assertEqual(cm.glyph_for('\u00f1'), cm.FONT['n'])          # unknown accent: the plain letter
        self.assertEqual(cm.glyph_for('\u4e2d'), cm.FONT['?'])
        self.assertEqual(cm.text_width('abc'), 17)
        self.assertEqual(cm.text_rows('Ab'), (0, 0))
        self.assertEqual(cm.text_rows('\u00c1g'), (2, 2))
        self.assertTrue(all(0 <= dx < 5 for dx, dy in cm.glyph_pixels('W')))

    # -- palette

    def test_palette_roles(self):
        pal, problem = cm.load_pal(PALETTE_FILE)
        self.assertIsNone(problem)
        self.assertEqual(pal.rgb[0], (16, 16, 16))                      # the land is idle_bg
        self.assertEqual(pal.rgb[pal.role['major']], (255, 255, 255))   # bright white
        self.assertEqual(pal.rgb[pal.role['primary']], (192, 192, 192))  # white
        self.assertEqual(pal.rgb[pal.role['river']], (0, 0, 255))
        self.assertEqual(pal.rgb[pal.role['rail']], (64, 64, 64))
        self.assertEqual(pal.rgb[pal.role['name']], (128, 128, 128))
        self.assertEqual(pal.rgb[pal.ansi(9)], (255, 128, 128))
        self.assertEqual(pal.rgb[pal.ansi(-1)], (192, 192, 192))
        lum = [sum(pal.rgb[pal.role[r]]) for r in ('bg', 'minor', 'tertiary', 'secondary', 'primary', 'major')]
        self.assertEqual(lum, sorted(lum))                              # roads get stronger with their class
        self.assertLess(len(pal.rgb), 64)
        g = pal.rgb[pal.role['park']]
        self.assertTrue(g[1] > g[0] and g[1] > g[2])                    # the park is greenish

    def test_palette_lookup_and_fallback(self):
        self.assertEqual(cm.palette_path(PALETTE_FILE)[0], PALETTE_FILE)
        old = cm.PALETTE_DIRS
        try:
            cm.PALETTE_DIRS = (os.path.dirname(PALETTE_FILE),)
            self.assertEqual(cm.palette_path('test')[0], PALETTE_FILE)
            self.assertIsNone(cm.palette_path('nosuch')[0])
            self.assertIsNone(cm.palette_path('../etc')[0])             # names are names, not paths
        finally:
            cm.PALETTE_DIRS = old
        pal, problem = cm.load_pal('/nonexistent/x.toml')
        self.assertIn('not found', problem)
        self.assertEqual(pal.source, 'built-in')
        old = os.environ.get('CARBONIAN_PALETTE_FILE')
        os.environ['CARBONIAN_PALETTE_FILE'] = PALETTE_FILE
        try:
            self.assertEqual(cm.load_pal()[0].source, PALETTE_FILE)
        finally:
            if old is None:
                del os.environ['CARBONIAN_PALETTE_FILE']
            else:
                os.environ['CARBONIAN_PALETTE_FILE'] = old

    def test_mini_toml_reads_what_tomllib_reads(self):
        try:
            import tomllib
        except ImportError:
            self.skipTest('no tomllib')
        self.assertEqual(cm.mini_toml(PALETTE_TOML), tomllib.loads(PALETTE_TOML))
        real = '/usr/share/carbonian/palettes/forest.toml'
        if os.path.isfile(real):
            with open(real) as f:
                text = f.read()
            self.assertEqual(cm.mini_toml(text), tomllib.loads(text))

    def test_shipped_palettes_load(self):
        for name in ('forest', 'grey', 'oliva'):
            path = '/usr/share/carbonian/palettes/%s.toml' % name
            if os.path.isfile(path):
                pal, problem = cm.load_pal(path)
                self.assertIsNone(problem, name)

    # -- sixel

    @staticmethod
    def decode_sixel(data):
        """A small sixel reader for the tests: (w, h, rows of colour numbers or None, registers)."""
        assert data.startswith(b'\x1bP') and data.endswith(b'\x1b\\')
        body = data[2:-2].decode('ascii')
        head, _, body = body.partition('q')
        mt = re.match(r'"(\d+);(\d+);(\d+);(\d+)', body)
        w, h = int(mt.group(3)), int(mt.group(4))
        body = body[mt.end():]
        regs, grid = {}, [[None] * w for _ in range(h + 6)]
        band, x, cur, i = 0, 0, 0, 0
        while i < len(body):
            ch = body[i]
            if ch == '#':
                mt = re.match(r'#(\d+)(?:;(\d+);(\d+);(\d+);(\d+))?', body[i:])
                cur = int(mt.group(1))
                if mt.group(2):
                    regs[cur] = tuple(int(mt.group(k)) for k in (3, 4, 5))
                i += mt.end()
                continue
            if ch == '!':
                mt = re.match(r'!(\d+)(.)', body[i:])
                n, ch = int(mt.group(1)), mt.group(2)
                i += mt.end()
            else:
                n = 1
                i += 1
            if ch == '$':
                x = 0
            elif ch == '-':
                band, x = band + 1, 0
            else:
                v = ord(ch) - 63
                assert 0 <= v < 64, repr(ch)
                for _ in range(n):
                    for k in range(6):
                        if v >> k & 1:
                            grid[band * 6 + k][x] = cur
                    x += 1
        return w, h, grid[:h], regs

    RGB = [(0, 0, 0), (255, 0, 0), (0, 255, 0), (0, 0, 255)]

    def test_sixel_golden(self):
        out = cm.encode_sixel(bytes([0, 1, 1]), 3, 1, self.RGB)
        self.assertEqual(out, b'\x1bP0;1;0q"1;1;3;1#0;2;0;0;0#1;2;100;0;0#0@$#1?@@-\x1b\\')

    def test_sixel_rle_and_unused_colours(self):
        out = cm.encode_sixel(bytes([2] * 10), 10, 1, self.RGB)
        self.assertIn(b'!10@', out)
        self.assertEqual(out.count(b';2;'), 1)                  # only the colour in use is defined
        self.assertTrue(out.startswith(b'\x1bP') and out.endswith(b'\x1b\\'))
        self.assertNotIn(b'!3@', cm.encode_sixel(bytes([2] * 3), 3, 1, self.RGB))   # short runs stay plain

    def test_sixel_round_trip_with_scaling(self):
        import random
        rnd = random.Random(5)
        w, h = 13, 9
        raster = bytes(rnd.choice((0, 0, 0, 1, 2, 3)) for _ in range(w * h))
        for sx, sy in ((1, 1), (2, 2), (3, 2), (1, 4), (4, 3)):
            out = cm.encode_sixel(raster, w, h, self.RGB, sx, sy)
            dw, dh, grid, regs = self.decode_sixel(out)
            self.assertEqual((dw, dh), (w * sx, h * sy))
            for y in range(h * sy):
                for x in range(w * sx):
                    idx = raster[(y // sy) * w + x // sx]
                    self.assertEqual(regs[grid[y][x]], tuple(round(c * 100 / 255) for c in self.RGB[idx]), (sx, sy, x, y))

    def test_sixel_colour_limit(self):
        rgb = [(i * 3 % 256, i * 7 % 256, i * 11 % 256) for i in range(100)]
        raster = bytes(range(100)) * 2
        out = cm.encode_sixel(raster, 100, 2, rgb)
        self.assertEqual(out.count(b';2;'), 64)
        dw, dh, grid, regs = self.decode_sixel(out)
        self.assertEqual(len(regs), 64)
        self.assertTrue(all(c is not None for row in grid for c in row))     # every pixel still has a colour
        out = cm.encode_sixel(raster, 100, 2, rgb, maxcolors=8)
        self.assertEqual(out.count(b';2;'), 8)

    def test_sixel_partial_band_and_tmux_wrap(self):
        out = cm.encode_sixel(bytes([1] * 8), 4, 2, self.RGB)       # 2 rows: one band of 2 bits
        self.assertIn(b'#0', out.replace(b'#1', b'#0')[:60])
        self.assertIn(b'!4B', out)                                 # rows 0 and 1: 1 + 2 = 3, chr(63 + 3) = B
        wrapped = cm.tmux_wrap(out)
        self.assertTrue(wrapped.startswith(b'\x1bPtmux;\x1b\x1bP0;1;0q'))
        self.assertTrue(wrapped.endswith(b'\x1b\x1b\\\x1b\\'))

    # -- rasteriser

    def test_pixel_surface_draws_a_known_viewport(self):
        m = self.pixel_map()
        ly = cm.Layer('t', 'x', 'osm', 0, 20, 7, {})
        ly.loaded = True
        sc = cm.scale(m.zoom)
        m.goto(-23.55, -46.63, 11)
        sc = cm.scale(m.zoom)
        x, y = m.cx, m.cy
        ly.lines = {'major': cm.chunks([x - 8 / sc, y, x + 8 / sc, y]),
                    'minor': cm.chunks([x, y - 5 / sc, x, y + 5 / sc])}
        m.layers = [ly]
        m.zoom = 11
        f = m.frame()
        s = f.surf
        self.assertEqual((s.w, s.h), (32, 16))
        pal = s.pal
        major, minor = pal.role['major'], pal.role['minor']
        # minor streets only from 12.5, and the major one is 2 px wide (rows 8 and 9)
        for yy in range(16):
            row = list(s.buf[yy * 32:(yy + 1) * 32])
            if yy in (8, 9):
                self.assertEqual(row, [0] * 8 + [major] * 17 + [0] * 7, yy)
            else:
                self.assertEqual(row, [0] * 32, yy)
        m.zoom = 13
        s = m.frame().surf
        self.assertEqual(s.buf[3 * 32 + 16], minor)
        self.assertEqual(s.buf[3 * 32 + 15], 0)

    def test_pixel_overlays_and_pin(self):
        m = self.pixel_map()
        m.goto(-23.55, -46.63, 11)
        self.assertTrue(cm.execute(m, 'pin p -23.55 -46.63').startswith('ok'))
        s = m.frame().surf
        cx, cy = 16, 8
        pal = s.pal
        self.assertEqual(s.buf[cy * 32 + cx], pal.role['halo'])          # the centre mark
        self.assertEqual(s.buf[cy * 32 + cx - 2], pal.ansi(9))           # fill: bright red
        self.assertEqual(s.buf[cy * 32 + cx - 4], pal.role['text'])      # the ring
        self.assertEqual(s.buf[0], 0)

    def test_pixel_text_has_a_halo_and_collisions(self):
        m = self.pixel_map(120, 40)
        m.goto(-23.55, -46.63, 11)
        cm.execute(m, 'label a -23.55 -46.63 Hi')
        s = m.frame().surf
        lit = [i for i, v in enumerate(s.buf) if v == s.pal.role['text']]
        self.assertGreater(len(lit), 10)
        # two labels on the same spot: the second is dropped
        cm.execute(m, 'label b -23.55 -46.63 Hi')
        s2 = m.frame().surf
        self.assertEqual(bytes(s.buf), bytes(s2.buf))

    def test_fill_polygon(self):
        m = self.pixel_map()
        m.goto(-23.55, -46.63, 11)
        s = cm.PixelSurface(32, 16, m.palette())
        sc = cm.scale(11)
        x, y = m.cx, m.cy
        flat = []
        for dx, dy in ((-6, -4), (6, -4), (6, 4), (-6, 4), (-6, -4)):
            flat += [x + dx / sc, y + dy / sc]
        xs, ys = flat[0::2], flat[1::2]
        s.fill([(min(xs), max(xs), min(ys), max(ys), flat)], (x - 1, x + 1, y - 1, y + 1), x, y, sc)
        inside = sum(1 for v in s.buf if v == m.palette().role['park'])
        self.assertEqual(inside, 12 * 8)

    def test_cache_survives_overlay_changes_only(self):
        m = self.pixel_map(64, 32)
        m.layers = [cm.Layer('t', 'x', 'osm', 0, 20, 7, {})]
        m.layers[0].loaded = True
        m.goto(-23.55, -46.63, 11)
        calls = []
        be = m.backend
        orig = be.surface
        be.surface = lambda mm, key=None: (calls.append(1), orig(mm))[1]
        m.frame()
        m.frame()
        cm.execute(m, 'pin p -23.55 -46.63 X')
        m.frame()
        self.assertEqual(len(calls), 1)                         # the base layers were drawn once
        m.pan_dots(5, 0)
        m.frame()
        self.assertEqual(len(calls), 2)                         # a pan drew them again
        m.reload_palette()
        m.frame()
        self.assertEqual(len(calls), 3)                         # so did a new palette
        m.zoom_to(12)
        m.frame()
        self.assertEqual(len(calls), 4)

    def test_dims_follow_cell_size_and_scale(self):
        m = new_map(160, 46)
        m.mode = 'pixel'
        m.cell = (8, 16)
        m.pixel_scale = 2
        self.assertEqual(m.dims(), (640, 360))                   # 45 map rows of 16 px, half of it
        m.pixel_scale = 4
        self.assertEqual(m.dims(), (320, 180))
        m.cell = (10, 20)
        self.assertEqual(m.cell_dots(), (2.5, 5.0))

    # -- the data layer

    def test_cursino_layer_classes(self):
        ly = cm.Layer('cursino', 'cursino.json', 'osm', 12, 20, 7, {'labels': 12.0})
        ly.load([os.path.join(HERE, 'data')])
        self.assertIsNone(ly.error)
        n = {k: len(v) for k, v in ly.lines.items()}
        for k in ('minor', 'tertiary', 'secondary', 'primary', 'major', 'rail', 'river', 'stream', 'park'):
            self.assertGreater(n.get(k, 0), 0, k)
        self.assertGreater(n['minor'], n['major'])
        self.assertGreater(len(ly.polys['park']), 300)           # the closed park ways, to fill
        self.assertGreater(len(ly.names), 30)

    def test_cursino_replaces_saopaulo_inside_its_box(self):
        m = new_map(100, 30)
        sp = [ly for ly in m.layers if ly.name == 'saopaulo'][0]
        cu = [ly for ly in m.layers if ly.name == 'cursino'][0]
        self.assertEqual(m.exclusion(sp, [sp, cu]), cu.cover)
        self.assertIsNone(m.exclusion(cu, [sp, cu]))
        self.assertIsNone(m.exclusion(sp, [sp]))
        calls = []
        chunk = cm.chunks([0.5, 0.5, 0.6, 0.6])
        cm.draw_chunks(lambda *a: calls.append(a), 10, 10, chunk, (0, 1, 0, 1), 0.5, 0.5, 100, (0.4, 0.7, 0.4, 0.7))
        self.assertEqual(calls, [])                              # inside: left to the other layer
        cm.draw_chunks(lambda *a: calls.append(a), 10, 10, chunk, (0, 1, 0, 1), 0.5, 0.5, 100, (0.0, 0.3, 0.0, 0.3))
        self.assertEqual(len(calls), 1)

    def test_braille_shows_small_streets_only_when_close(self):
        def dots(z):
            m = new_map(100, 30)
            m.goto(-23.62365, -46.61747, z)
            return sum(1 for ch in cm.plain(m.render()) if 0x2801 <= ord(ch) <= 0x28ff)
        self.assertGreater(dots(15), dots(13.5))                # residential from zoom 14
        m = new_map(100, 30)
        m.goto(-23.62365, -46.61747, 13)
        sp_only = [ly for ly in m.layers if ly.name == 'cursino'][0]
        sp_only.enabled = False
        before = cm.plain(m.render())
        sp_only.enabled = True
        self.assertNotEqual(before, cm.plain(m.render()))

    def test_conf_pixel_keys(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, 'map.conf')
            with open(p, 'w') as f:
                f.write('mode pixel\npixel-scale 3\npassthrough yes\npalette grey\n'
                        'layer mine cursino.json osm 12 20 white labels=12 cover=-23.6,-46.6,-23.5,-46.5\n')
            m = cm.Map(conf=p)
            self.assertEqual((m.mode, m.pixel_scale, m.passthrough, m.palette_choice), ('pixel', 3, True, 'grey'))
            mine = [ly for ly in m.layers if ly.name == 'mine'][0]
            self.assertIsNotNone(mine.cover)
            with open(p, 'w') as f:
                f.write('mode vr\npixel-scale 99\npassthrough no\npalette auto\n')
            m = cm.Map(conf=p)
            self.assertEqual((m.mode, m.pixel_scale, m.passthrough, m.palette_choice), ('braille', 4, False, ''))

    # -- --once, PNG, probing

    def test_once_pixel_is_a_sixel_stream(self):
        r = run_once('--mode', 'pixel', '--palette', PALETTE_FILE, '--size', '40x12', '--zoom', '12',
                     '--pin', '-23.55,-46.63,Se', binary=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(r.stdout.startswith(b'\x1bP'))
        self.assertTrue(r.stdout.endswith(b'\x1b\\'))
        w, h, grid, regs = self.decode_sixel(r.stdout)
        self.assertEqual((w, h), (40 * 8 // 2 * 2, 11 * 16 // 2 * 2))      # 320 x 176 px
        self.assertLessEqual(len(regs), 64)
        r = run_once('--mode', 'pixel', '--palette', PALETTE_FILE, '--size', '40x12', '--passthrough', binary=True)
        self.assertTrue(r.stdout.startswith(b'\x1bPtmux;\x1b\x1bP'))

    def test_once_png(self):
        with tempfile.TemporaryDirectory() as d:
            out = os.path.join(d, 'm.png')
            r = run_once('--png', out, '--palette', PALETTE_FILE, '--size', '640x360', '--zoom', '13',
                         '--center', '-23.62365,-46.61747', '--pin', '-23.62365,-46.61747,CEP')
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(r.stdout, '')
            with open(out, 'rb') as f:
                data = f.read()
        self.assertTrue(data.startswith(b'\x89PNG\r\n\x1a\n'))
        import struct
        import zlib
        self.assertEqual(struct.unpack('>II', data[16:24]), (640, 360))
        pos, idat, plte = 8, b'', b''
        while pos < len(data):
            n, tag = struct.unpack('>I4s', data[pos:pos + 8])
            body = data[pos + 8:pos + 8 + n]
            self.assertEqual(zlib.crc32(tag + body) & 0xffffffff, struct.unpack('>I', data[pos + 8 + n:pos + 12 + n])[0])
            if tag == b'IDAT':
                idat += body
            if tag == b'PLTE':
                plte = body
            pos += 12 + n
        raw = zlib.decompress(idat)
        self.assertEqual(len(raw), 360 * (640 + 1))
        self.assertEqual(tuple(plte[:3]), (16, 16, 16))           # index 0: the land

    def test_png_scaling(self):
        data = cm.png_bytes(bytes([0, 1, 1, 0]), 2, 2, [(0, 0, 0), (9, 9, 9)], 3)
        import struct
        self.assertEqual(struct.unpack('>II', data[16:24]), (6, 6))

    def test_parse_probe(self):
        self.assertEqual(cm.parse_probe(b'\x1b[?62;22c'), (False, None))
        self.assertEqual(cm.parse_probe(b'\x1b[?62;4;22c'), (True, None))
        self.assertEqual(cm.parse_probe(b'\x1b[?1;2;4c'), (True, None))                 # what tmux answers
        self.assertEqual(cm.parse_probe(b'\x1b[?14c'), (False, None))                   # 14 is not 4
        self.assertEqual(cm.parse_probe(b''), (None, None))
        self.assertEqual(cm.parse_probe(b'\x1b[6;18;9t\x1b[?62;4c'), (True, (9, 18)))

    def test_probe_terminal_reads_an_answer(self):
        r, w = os.pipe()
        o_r, o_w = os.pipe()
        os.write(w, b'\x1b[6;16;8t\x1b[?65;4c')
        self.assertEqual(cm.probe_terminal(r, o_w, 1.0), (True, (8, 16)))
        self.assertEqual(os.read(o_r, 100), cm.PROBE)
        self.assertEqual(cm.probe_terminal(r, o_w, 0.1), (None, None))               # silence: no answer
        for fd in (r, w, o_r, o_w):
            os.close(fd)


class PixelTui(unittest.TestCase):
    """The TUI picks its mode from what the terminal says it can do (a fake terminal answers DA1)."""

    def run_tui(self, answer, *args, env=None):
        d = tempfile.mkdtemp(prefix='cmt')
        e = dict(os.environ, XDG_RUNTIME_DIR=d, CARBONIAN_PALETTE_FILE=PALETTE_FILE, **NOCONF)
        e.pop('TMUX', None)
        e.pop('CARBONIAN_MAP_SIXEL', None)
        e.update(env or {})
        master, slave = os.openpty()
        import fcntl
        import struct
        import termios
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 30, 100, 800, 480))
        proc = subprocess.Popen([sys.executable, PROG] + list(args), stdin=slave, stdout=slave,
                                stderr=subprocess.PIPE, env=e, start_new_session=True)
        os.close(slave)
        out = bytearray()
        end = time.time() + 6
        done = False
        while time.time() < end and not done:
            r, _, _ = select_([master], 0.1)
            if r:
                try:
                    data = os.read(master, 65536)
                except OSError:
                    break
                out += data
                if b'\x1b[c' in data and answer is not None:
                    os.write(master, answer)
                if b'\x1bP0;1;0q' in out or (b'\xe2\xa0' in out and b'braille' in out):
                    while select_([master], 0.3)[0]:
                        out += os.read(master, 65536)
                    done = True
        proc.terminate()
        end = time.time() + 5
        while proc.poll() is None and time.time() < end:        # keep reading: its exit sequence must not block
            r, _, _ = select_([master], 0.1)
            if r:
                try:
                    os.read(master, 65536)
                except OSError:
                    break
        self.assertIsNotNone(proc.poll())
        proc.stderr.close()
        os.close(master)
        shutil.rmtree(d, ignore_errors=True)
        return bytes(out)

    def test_sixel_terminal_gets_the_image(self):
        out = self.run_tui(b'\x1b[?62;4;22c', '--mode', 'pixel')
        self.assertIn(b'\x1bP0;1;0q"1;1;800;', out)           # 100 cols x 8 px, from TIOCGWINSZ
        self.assertIn(b'\x1b[?80h', out)
        self.assertIn(b'\x1b[?2026h', out)

    def test_terminal_without_sixel_falls_back_to_braille(self):
        out = self.run_tui(b'\x1b[?62;22c', '--mode', 'pixel')
        self.assertNotIn(b'\x1bP0;1;0q', out)
        self.assertIn(b'braille: no sixel', out)               # said in the status line
        self.assertTrue(any(bytes(out[i:i + 2]) in (b'\xe2\xa0', b'\xe2\xa1', b'\xe2\xa2', b'\xe2\xa3')
                            for i in range(len(out) - 1)))             # Braille cells

    def test_silent_terminal_falls_back_too(self):
        out = self.run_tui(None, '--mode', 'pixel')
        self.assertNotIn(b'\x1bP0;1;0q', out)
        self.assertIn(b'braille: no sixel', out)

    def test_passthrough_assumes_sixel_inside_tmux(self):
        out = self.run_tui(None, '--mode', 'pixel', '--passthrough', env={'TMUX': '/tmp/x,1,0'})
        self.assertIn(b'\x1bPtmux;\x1b\x1bP0;1;0q', out)


def select_(fds, t):
    import select
    return select.select(fds, [], [], t)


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
