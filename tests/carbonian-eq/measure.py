"""Measure the real filter in the running PipeWire, silently (a sink and a source of its own, no output
touched), against the program's own response. Needs python3-numpy. Run: python3 tests/carbonian-eq/measure.py [eq.conf...]"""
import os
import subprocess
import sys
import tempfile
import time

import numpy as np

from test_eq import ROOT, eq

NAME, FS = "carbonian-eq-test", 48000
curves = {}
for path in sys.argv[1:] or [ROOT + "/etc/carbonian/eq.conf"]:
    with open(path, encoding="utf-8") as f:
        eq.parse(f.read(), curves)
failed = False
with tempfile.TemporaryDirectory() as d:
    eq.write(d + "/pipewire/filter-chain.conf.d/t.conf", eq.filter_conf(
        eq.controls(*eq.resolve(curves, "flat", "full")), NAME, "media.class = Audio/Sink", "media.class = Audio/Source"))
    daemon = subprocess.Popen(["pipewire", "-c", "filter-chain.conf"], env={**os.environ, "XDG_CONFIG_HOME": d})
    x = np.zeros((FS, 2), "f4")
    x[FS // 2] = 0.25
    x.tofile(d + "/in")
    fmt = ["--rate", str(FS), "--channels", "2", "--format", "f32", "--raw", "-"]
    try:
        time.sleep(1.5)
        for name in ["flat"] + list(curves):
            for mode in eq.MODES:
                if mode == "full" and not (name in curves and curves[name]["reference"]):
                    continue
                pre, bs = eq.resolve(curves, name, mode)
                assert eq.send(eq.controls(pre, bs), NAME), "set-param failed"
                with open(d + "/in") as i, open(d + "/out", "wb") as o:
                    rec = subprocess.Popen(["pw-record", "--target", NAME + "-out", *fmt], stdout=o)
                    time.sleep(0.5)
                    subprocess.run(["pw-play", "--target", NAME, *fmt], stdin=i, check=True, timeout=10)
                    time.sleep(0.3)
                    rec.terminate()
                    rec.wait()
                y = np.fromfile(d + "/out", "f4")
                y = y[:len(y) // 2 * 2].reshape(-1, 2)
                err = 0
                for ch in (0, 1):
                    k = int(np.argmax(abs(y[:, ch])))
                    H = 20 * np.log10(abs(np.fft.rfft(y[max(0, k - 50):k + FS // 2, ch], FS)) / 0.25 + 1e-12)
                    err = max([err] + [abs(H[round(f)] - pre - eq.response(bs, round(f))) for f in eq.axis(200)])
                failed |= bool(err > 0.2)
                print(f"{name:16} {mode:11} preamp {pre:+5.1f}  error {err:.3f} dB{'  FAILED' if err > 0.2 else ''}", flush=True)
    finally:
        daemon.terminate()
        daemon.wait()
sys.exit(failed)
