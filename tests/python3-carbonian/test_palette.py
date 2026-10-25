"""carbonian.palette: loading palettes, the colour helpers, and the files rendered from a palette.

Run from the repository root (no display needed):
    python3 -m unittest discover -s tests/python3-carbonian -v
"""
import json
import pathlib
import re
import sys
import tempfile
import tomllib
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
sys.dont_write_bytecode = True   # the library tree is packed as it is: no __pycache__ in it
sys.path.insert(0, str(REPO / 'branding' / 'python3-carbonian' / 'usr' / 'lib' / 'python3' / 'dist-packages'))
from carbonian import palette as P   # noqa: E402

PALETTES = sorted((REPO / 'branding' / 'palette' / 'palettes').glob('*.toml'))
HEX = re.compile(r'^#[0-9a-f]{6}$', re.I)
MINIMAL = '''name = "test"
[ansi]
''' + ''.join(f'{k} = "#{i:02x}{i:02x}{i:02x}"\n' for i, k in enumerate(P.ORDER))


class Helpers(unittest.TestCase):
    def test_rgb(self):
        self.assertEqual(P.rgb('#ff8000'), (255, 128, 0))
        self.assertEqual(P.rgb('00ff10'), (0, 255, 16))

    def test_hexs_rounds_and_clamps(self):
        self.assertEqual(P.hexs((255, 128, 0)), '#ff8000')
        self.assertEqual(P.hexs((-10, 300, 127.6)), '#00ff80')

    def test_roundtrip(self):
        for h in ('#000000', '#ffffff', '#121511', '#9cc48a'):
            self.assertEqual(P.hexs(P.rgb(h)), h)

    def test_mix(self):
        self.assertEqual(P.mix('#000000', '#ffffff', 0), '#000000')
        self.assertEqual(P.mix('#000000', '#ffffff', 1), '#ffffff')
        self.assertEqual(P.mix('#000000', '#ffffff', 0.5), '#808080')   # 127.5 rounds to even: 128
        self.assertEqual(P.mix('#204060', '#204060', 0.3), '#204060')

    def test_order(self):
        self.assertEqual(len(P.ORDER), 16)
        self.assertEqual(P.ORDER[5], 'magenta')        # the accent's slot, in every palette
        self.assertEqual(P.ORDER[13], 'bright_magenta')


class Shipped(unittest.TestCase):
    """Every palette in branding/palette/palettes loads and is complete."""

    def test_there_are_palettes(self):
        self.assertIn('oliva', [f.stem for f in PALETTES])   # the default (gen.py, carbonian-palette)

    def test_each_loads(self):
        for f in PALETTES:
            with self.subTest(palette=f.stem):
                p = P.Palette(f)
                self.assertEqual(p.name, tomllib.loads(f.read_text()).get('name', f.stem))
                self.assertEqual(len(p.hex), 16)
                for h in p.hex + list(p.t.values()):
                    self.assertRegex(h, HEX)
                self.assertEqual(p.accent, p.a['magenta'])
                self.assertEqual(p.bg, p.hex[0])
                self.assertEqual(p.fg, p.hex[7])


class Loading(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def load(self, text, name='x.toml'):
        f = self.dir / name
        f.write_text(text)
        return P.Palette(f)

    def test_defaults_from_the_file(self):
        p = self.load(MINIMAL.replace('name = "test"\n', ''), 'plain.toml')
        self.assertEqual(p.name, 'plain')       # the file's stem
        self.assertEqual(p.label, 'Plain')      # the name, capitalised

    def test_missing_tones_are_mixed(self):
        p = self.load(MINIMAL)
        self.assertEqual(set(p.t), {'surface', 'surface_2', 'line', 'idle_bg', 'idle_fg',
                                    'ramp_1', 'ramp_2', 'ramp_3', 'second_1', 'second_2'})
        bg, acc = p.a['black'], p.a['magenta']
        self.assertEqual(p.t['ramp_1'], P.mix(bg, acc, 0.55))
        self.assertEqual(p.t['idle_bg'], P.mix(bg, '#000000', 0.3))

    def test_given_tones_win(self):
        p = self.load(MINIMAL + '[tones]\nsurface = "#123456"\n')
        self.assertEqual(p.t['surface'], '#123456')

    def test_missing_ansi_colour_fails(self):
        with self.assertRaises(KeyError):
            self.load(MINIMAL.replace('red = ', 'rouge = '))

    def test_bad_toml_fails(self):
        with self.assertRaises(tomllib.TOMLDecodeError):
            self.load('name = \n')


class Rendered(unittest.TestCase):
    """The files every program reads, from the default palette."""

    @classmethod
    def setUpClass(cls):
        cls.p = P.Palette(REPO / 'branding' / 'palette' / 'palettes' / 'oliva.toml')

    def test_kv(self):
        kv = dict(line.split('=', 1) for line in self.p.kv().splitlines() if '=' in line and not line.startswith('#'))
        self.assertEqual(kv['name'], 'oliva')
        for i in range(16):
            self.assertEqual(kv[f'color{i}'], self.p.hex[i])
        self.assertEqual(kv['accent'], self.p.accent)
        self.assertEqual(kv['surface'], self.p.t['surface'])

    def test_vtrgb(self):
        lines = self.p.vtrgb().splitlines()
        self.assertEqual(len(lines), 3)
        for c, line in enumerate(lines):
            vals = [int(v) for v in line.split(',')]
            self.assertEqual(vals, [P.rgb(h)[c] for h in self.p.hex])

    def test_c_header(self):
        h = self.p.c_header()
        self.assertIn('#pragma once', h)
        self.assertIn('CARBONIAN_ANSI_PALETTE {0x' + self.p.hex[0][1:], h)

    def test_windows_terminal_is_json(self):
        data = json.loads(self.p.windows_terminal())
        self.assertIsInstance(data, dict)

    def test_every_renderer_runs(self):
        for name in ('foot', 'tmux', 'btop', 'vim', 'firefox', 'chromium', 'gtk', 'kitty',
                     'alacritty', 'xresources', 'swaylock', 'osc'):
            with self.subTest(renderer=name):
                out = getattr(self.p, name)()
                self.assertTrue(out)


if __name__ == '__main__':
    unittest.main()
