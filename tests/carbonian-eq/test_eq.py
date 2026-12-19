"""carbonian-eq without PipeWire: the file, the curves, the preamp. Run: python3 tests/carbonian-eq/test_eq.py"""
import importlib.machinery
import importlib.util
import os
import sys
import unittest

sys.dont_write_bytecode = True
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../branding/carbonian-eq")
loader = importlib.machinery.SourceFileLoader("eq", ROOT + "/usr/bin/carbonian-eq")
eq = importlib.util.module_from_spec(importlib.util.spec_from_loader("eq", loader))
loader.exec_module(eq)


class Eq(unittest.TestCase):
    def test_shipped_file(self):
        bad = []
        with open(ROOT + "/etc/carbonian/eq.conf", encoding="utf-8") as f:
            curves = eq.parse(f.read(), {}, lambda *a: bad.append(a))
        self.assertEqual(bad, [])
        self.assertGreaterEqual(len(curves), 5)
        for name in curves:
            pre, bs = eq.resolve(curves, name, "full")
            top = max(pre + eq.response(bs, f) for f in eq.axis(2000))
            self.assertTrue(-0.2 < top < 0.05, (name, top))

    def test_bad_lines_are_skipped(self):
        bad = []
        text = "peak 1Hz 1dB 1\ncurve a # note\npeak 100Hz 3dB 1\npeak 100Hz x 1\npeak 100Hz 99dB 1\nnope 1\ncurve flat\npeak 100Hz 3dB 1\n"
        curves = eq.parse(text, {}, lambda n, l: bad.append(n))
        self.assertEqual(bad, [1, 4, 5, 6, 7, 8])
        self.assertEqual(curves["a"]["pk"], [(100.0, 3.0, 1.0)])

    def test_limits_and_override(self):
        curves = eq.parse("curve a\n" + "peak 100Hz 1dB 1\n" * 13, {})
        self.assertEqual(len(curves["a"]["pk"]), 12)
        eq.parse("curve a\npreamp +4dB\n", curves)
        self.assertEqual((curves["a"]["pk"], curves["a"]["preamp"]), ([], 0.0))

    def test_shelves(self):
        low, high = [("ls", (100.0, 6.0, 0.7))], [("hs", (8000.0, -4.0, 0.7))]
        self.assertAlmostEqual(eq.response(low, 10), 6, 1)
        self.assertAlmostEqual(eq.response(low, 10000), 0, 1)
        self.assertAlmostEqual(eq.response(high, 23000), -4, 1)
        self.assertAlmostEqual(eq.response(high, 100), 0, 1)

    def test_difference(self):
        text = "curve r\nlow-shelf 90Hz 3dB 0.7\npeak 2000Hz -8dB 2\nhigh-shelf 9000Hz 2dB 0.7\ncurve s\nreference r\n" \
               "low-shelf 90Hz 3dB 0.7\npeak 2000Hz -8dB 2\nhigh-shelf 9000Hz 2dB 0.7\n"
        curves = eq.parse(text, {})
        pre, bs = eq.resolve(curves, "s", "difference")
        self.assertEqual(pre, 0.0)
        for f in eq.axis(200):
            self.assertAlmostEqual(eq.response(bs, f), 0, 9)
        self.assertLess(eq.response(eq.resolve(curves, "s", "full")[1], 2000), -7)

    def test_treble_as_at_96k(self):
        for f0, g, q in ((7000, -10, 3), (8900, 8, 3), (11000, -10, 3), (12400, -8, 2)):
            curves = eq.parse(f"curve a\npeak {f0}Hz {g}dB {q}\n", {})
            miss = [max(abs(eq.response(eq.bands(curves, "a", "full", c), f) - eq.response(eq.bands(curves, "a", "full", False), f, 96000))
                        for f in eq.axis(300, 1000, 16000)) for c in (False, True)]
            self.assertLess(miss[1], 0.5, (f0, miss))
            self.assertLess(miss[1], miss[0] / 2, (f0, miss))
        self.assertAlmostEqual(eq.widen(100, 1.0), 1.0, 3)


if __name__ == "__main__":
    unittest.main()
