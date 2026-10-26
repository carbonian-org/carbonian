#!/usr/bin/env python3
"""ggplot in Python: plotnine, with the palette (carbonian_ggplot.use). Needs plotnine (PyPI, not in Debian).
    MPLBACKEND=module://carbonian_mplsixel python3 demo_plotnine.py [palette]
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
import pandas as pd
import plotnine as p9
import matplotlib.pyplot as plt
import carbonian_ggplot

sc = carbonian_ggplot.use(sys.argv[1] if len(sys.argv) > 1 else None)
rng = np.random.default_rng(7)
x = np.linspace(0, 4 * np.pi, 400)
long = pd.DataFrame({'x': np.tile(x, 4), 'y': np.concatenate([np.sin(x), np.cos(x), np.sin(x) * np.cos(x), np.sinc(x / np.pi)]),
                     'f': np.repeat(['sin x', 'cos x', 'sin x cos x', 'sin x / x'], len(x))})
pts = rng.normal(size=(500, 2)) * [1.0, 0.7]
pts[:, 1] += 0.5 * pts[:, 0]
df = pd.DataFrame({'a': pts[:, 0], 'b': pts[:, 1], 'd': np.hypot(*pts.T)})
(p9.ggplot(long, p9.aes('x', 'y', color='f')) + p9.geom_line(size=1) + p9.labs(title='Lines with a legend (plotnine)', color='') + sc[0]).show()
(p9.ggplot(df, p9.aes('a', 'b', color='d')) + p9.geom_point() + p9.labs(title='Scatter with a colormap (plotnine)') + sc[2]).show()
plt.show()
