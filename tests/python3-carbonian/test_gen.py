"""branding/palette/gen.py and branding/stage.sh: the generated files go to the staging tree, never
into the repository, and the theme's copies of the library modules are the library's own."""
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
BR = REPO / 'branding'
LIBSRC = BR / 'python3-carbonian' / 'usr' / 'lib' / 'python3' / 'dist-packages' / 'carbonian'
GENERATED = [
    'usr/lib/carbonian/carbonianpalette.py', 'usr/lib/carbonian/panelstate.py',
    'usr/share/carbonian/palettes/oliva.toml', 'usr/share/carbonian/theme/vtrgb',
    'usr/share/carbonian/theme/colors.sh', 'usr/share/carbonian/terminals/windows-terminal.json',
    'usr/share/carbonian/terminals/kitty.conf', 'usr/share/carbonian/terminals/foot.ini',
    'usr/share/carbonian/terminals/alacritty.toml', 'usr/share/carbonian/terminals/Xresources',
    'usr/share/carbonian/git/gitconfig', 'usr/share/carbonian/foot/foot.ini',
    'usr/share/themes/Carbonian/gtk-3.0/colors.css',
]


def git_status():
    return subprocess.run(['git', '-C', str(REPO), 'status', '--porcelain', '--untracked-files=all', '--ignored'],
                          capture_output=True, text=True, check=True).stdout


class Gen(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        self.env = dict(os.environ, PYTHONDONTWRITEBYTECODE='1')

    def tearDown(self):
        self.tmp.cleanup()

    def run_gen(self, *args):
        return subprocess.run([sys.executable, str(BR / 'palette' / 'gen.py'), *args],
                              capture_output=True, text=True, env=self.env, check=True)

    def test_no_option_writes_nothing(self):
        before = git_status()
        r = self.run_gen()
        self.assertIn('nothing to do', r.stderr)
        self.assertEqual(git_status(), before)

    def test_theme_root(self):
        before = git_status()
        root = self.dir / 'theme'
        self.run_gen('--theme-root', str(root))
        self.assertEqual(git_status(), before)          # the repository is untouched
        for rel in GENERATED:
            with self.subTest(file=rel):
                f = root / rel
                self.assertTrue(f.is_file())
                self.assertEqual(f.stat().st_mode & 0o777, 0o644)
        self.assertEqual((root / 'usr/lib/carbonian/carbonianpalette.py').read_bytes(),
                         (LIBSRC / 'palette.py').read_bytes())
        self.assertEqual((root / 'usr/lib/carbonian/panelstate.py').read_bytes(),
                         (LIBSRC / 'panelstate.py').read_bytes())
        shipped = sorted(f.name for f in (BR / 'palette' / 'palettes').glob('*.toml'))
        self.assertEqual(sorted(f.name for f in (root / 'usr/share/carbonian/palettes').iterdir()), shipped)

    def test_stale_palette_is_removed(self):
        root = self.dir / 'theme'
        (root / 'usr/share/carbonian/palettes').mkdir(parents=True)
        (root / 'usr/share/carbonian/palettes/gone.toml').write_text('name = "gone"\n')
        self.run_gen('--theme-root', str(root))
        self.assertFalse((root / 'usr/share/carbonian/palettes/gone.toml').exists())

    def test_shell_header(self):
        h = self.dir / 'carbonian-palette.h'
        self.run_gen('--shell-header', str(h))
        self.assertIn('#pragma once', h.read_text())

    def test_stage_sh(self):
        before = git_status()
        root = self.dir / 'stage'
        subprocess.run(['sh', str(BR / 'stage.sh'), 'carbonian-theme', str(root)], check=True, env=self.env)
        self.assertEqual(git_status(), before)
        self.assertTrue((root / 'DEBIAN/control').is_file())
        self.assertTrue((root / 'usr/share/carbonian/theme/colors.sh').is_file())
        self.assertEqual(root.stat().st_mode & 0o777, 0o755)
        self.assertFalse(list(root.rglob('__pycache__')))


if __name__ == '__main__':
    unittest.main()
