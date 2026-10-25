"""carbonian.contrast: WCAG luminance and contrast ratios, and the shipped palettes' text contrast."""
import pathlib
import sys
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
sys.dont_write_bytecode = True
sys.path.insert(0, str(REPO / 'branding' / 'python3-carbonian' / 'usr' / 'lib' / 'python3' / 'dist-packages'))
from carbonian import contrast as C   # noqa: E402
from carbonian import palette as P    # noqa: E402


class Contrast(unittest.TestCase):
    def test_rgb(self):
        self.assertEqual(C.rgb('#ff0000'), [1.0, 0.0, 0.0])
        self.assertAlmostEqual(C.rgb('#808080')[1], 128 / 255)

    def test_extremes(self):
        self.assertAlmostEqual(C.hex_ratio('#000000', '#ffffff'), 21.0)
        self.assertAlmostEqual(C.hex_ratio('#777777', '#777777'), 1.0)

    def test_symmetric(self):
        self.assertAlmostEqual(C.hex_ratio('#121511', '#c9d0c8'), C.hex_ratio('#c9d0c8', '#121511'))

    def test_known_values(self):
        # #767676 on white is the classic "just passes 4.5" grey; #777777 just fails
        self.assertGreaterEqual(C.hex_ratio('#767676', '#ffffff'), 4.5)
        self.assertLess(C.hex_ratio('#777777', '#ffffff'), 4.5)
        self.assertAlmostEqual(C.lum([1, 1, 1]), 1.0)
        self.assertAlmostEqual(C.lum([0, 0, 0]), 0.0)

    def test_linear_segment(self):
        self.assertAlmostEqual(C.lin(0.04), 0.04 / 12.92)
        self.assertAlmostEqual(C.lin(1.0), 1.0)

    def test_clamped(self):   # a colour filter can push a channel out of 0..1
        self.assertAlmostEqual(C.lum([1.5, -0.2, 1.0]), C.lum([1, 0, 1]))

    def test_shipped_palettes_text_reads(self):
        """Text (ANSI white) on the background (ANSI black) reads as text in every palette."""
        for f in sorted((REPO / 'branding' / 'palette' / 'palettes').glob('*.toml')):
            with self.subTest(palette=f.stem):
                p = P.Palette(f)
                self.assertGreaterEqual(C.hex_ratio(p.fg, p.bg), 4.5)


if __name__ == '__main__':
    unittest.main()
