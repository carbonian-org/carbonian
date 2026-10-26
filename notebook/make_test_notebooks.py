#!/usr/bin/env python3
"""Writes test-python.ipynb and test-r.ipynb: one notebook per language that exercises every feature of the
terminal notebook (palette style, sixel plots, %figs, %replot, %savefigs, carbonian-view, palette switch).

    make_test_notebooks.py          (writes next to this file)
    run_notebook.py test-python.ipynb | test-r.ipynb      runs one in the terminal, cell by cell
"""
import json
import os

here = os.path.dirname(os.path.abspath(__file__))


def md(s):
    return {'cell_type': 'markdown', 'metadata': {}, 'source': s.strip('\n').splitlines(True)}


def code(s):
    return {'cell_type': 'code', 'metadata': {}, 'execution_count': None, 'outputs': [],
            'source': s.strip('\n').splitlines(True)}


def write(name, kernel, lang, cells):
    nb = {'nbformat': 4, 'nbformat_minor': 5, 'cells': cells,
          'metadata': {'kernelspec': kernel, 'language_info': {'name': lang}}}
    with open(os.path.join(here, name), 'w') as f:
        json.dump(nb, f, indent=1)
        f.write('\n')


PY = [
    md('''
# Carbonian notebook test: Python

Every feature of the terminal notebook, one cell each. Run with `run_notebook.py test-python.ipynb`
(or `jupyter console` and paste the cells). The backend is `carbonian_mplsixel`: `plt.show()` draws a sixel picture.
'''),
    md('## 1. Setup: backend and palette style'),
    code('''
import os, sys
sys.path.insert(0, os.environ.get('CARBONIAN_NOTEBOOK', os.path.dirname(os.path.abspath('__file__'))))
import matplotlib
matplotlib.use('module://carbonian_mplsixel')
import numpy as np, matplotlib.pyplot as plt
import carbonian_mplstyle
carbonian_mplstyle.use()                       # the system palette: terminal black, white text, accent first
plt.rcParams['figure.figsize'] = (10, 5)
rng = np.random.default_rng(7)
print(matplotlib.get_backend(), '| style:', plt.rcParams['axes.facecolor'])
'''),
    md('## 2. Lines with a legend'),
    code('''
x = np.linspace(0, 4 * np.pi, 400)
fig, ax = plt.subplots()
for lab, y in [('sin x', np.sin(x)), ('cos x', np.cos(x)), ('sin x cos x', np.sin(x) * np.cos(x)), ('sin x / x', np.sinc(x / np.pi))]:
    ax.plot(x, y, label=lab)
ax.set(title='Lines with a legend', xlabel='x (rad)', ylabel='y'); ax.legend(loc='upper right')
plt.show()
'''),
    md('## 3. Scatter with a colormap'),
    code('''
pts = rng.normal(size=(500, 2)) * [1.0, 0.7]; pts[:, 1] += 0.5 * pts[:, 0]
fig, ax = plt.subplots()
s = ax.scatter(pts[:, 0], pts[:, 1], c=np.hypot(*pts.T), s=28)
fig.colorbar(s, label='distance'); ax.set(title='Scatter with a colormap', xlabel='a', ylabel='b')
plt.show()
'''),
    md('## 4. Histogram, heatmap, subplots'),
    code('''
fig, ax = plt.subplots()
ax.hist(np.concatenate([rng.normal(-1, 0.6, 3000), rng.normal(1.5, 0.9, 2000)]), bins=40)
ax.set(title='Histogram, two modes', xlabel='value', ylabel='count')
plt.show()
'''),
    code('''
gx, gy = np.meshgrid(np.linspace(-3, 3, 120), np.linspace(-1.5, 1.5, 60))
heat = np.sin(gx * 2) * np.cos(gy * 3) * np.exp(-(gx ** 2 + gy ** 2) / 6)
fig, ax = plt.subplots()
im = ax.imshow(heat, extent=(-3, 3, -1.5, 1.5), aspect='auto'); fig.colorbar(im)
ax.set(title='Heatmap'); ax.grid(False)
plt.show()
'''),
    code('''
fig, axs = plt.subplots(2, 2, figsize=(10, 6))
axs[0, 0].plot(x, np.sin(x)); axs[0, 1].bar(range(6), rng.integers(2, 9, 6))
axs[1, 0].scatter(*rng.normal(size=(2, 80))); axs[1, 1].pie([4, 3, 2, 1])
fig.suptitle('Four axes in one figure'); fig.tight_layout()
plt.show()
'''),
    md('## 5. Text, accents and annotations'),
    code('''
t = np.linspace(0, 10, 300)
fig, ax = plt.subplots()
ax.plot(t, np.exp(-t / 4) * np.sin(3 * t), label='damped'); ax.fill_between(t, np.exp(-t / 4) * np.sin(3 * t), alpha=0.25)
ax.annotate('peak 0.84', (0.5, 0.84), (2.5, 0.8), arrowprops=dict(arrowstyle='->', color=plt.rcParams['text.color']))
ax.text(5, -0.55, 'Olá, ação: text 10 pt\\nthe quick brown fox 0123456789', fontsize=10)
ax.set(title='Text and grid', xlabel='time (s)', ylabel='amplitude'); ax.legend()
plt.show()
'''),
    md('''
## 6. The viewer, redraw and saving

These are IPython magics, interactive (they need a terminal):
`%figs` shows the figures one at a time (arrows, `s` saves one, `S` all, `q` leaves);
`%replot` draws the last ones again after resizing the pane; `%savefigs DIR` writes PNGs without the viewer.
'''),
    code('%replot'),
    code("%savefigs /tmp/carbonian-test-figs"),
    md('## 7. A picture file in the terminal (the same converter `carbonian-view` uses)'),
    code('''
import glob
from carbonian_mplsixel import png_to_sixel
png = sorted(glob.glob('/tmp/carbonian-test-figs/*.png'))[-1]
sys.stdout.flush(); os.write(1, png_to_sixel(png) + b'\\n')
print(png)
'''),
    md('''
## 8. Another palette

`carbonian_mplstyle.use('amber')` restyles the next figures; `use()` goes back to the system palette.
'''),
    code('''
carbonian_mplstyle.use('amber')
fig, ax = plt.subplots(); ax.plot(x, np.sin(x), x, np.cos(x)); ax.set(title='Amber palette')
plt.show()
carbonian_mplstyle.use()
'''),
    md('''
## 9. plotnine (optional, PyPI only)

Skipped when plotnine is not installed.
'''),
    code('''
try:
    import pandas as pd, plotnine as p9, carbonian_ggplot
    sc = carbonian_ggplot.use()
    df = pd.DataFrame({'a': pts[:, 0], 'b': pts[:, 1], 'd': np.hypot(*pts.T)})
    (p9.ggplot(df, p9.aes('a', 'b', color='d')) + p9.geom_point() + p9.labs(title='plotnine, same palette') + sc[2]).show()
except ImportError:
    print('plotnine not installed: skipped')
'''),
    md('Done. Try `%figs` now: it holds the figures above.'),
]

R = [
    md('''
# Carbonian notebook test: R

ggplot2 in the palette's colours, drawn as sixel pictures by the `ir` kernel. Needs `r-cran-irkernel r-cran-ggplot2
r-cran-ragg`. Run with `run_notebook.py test-r.ipynb`.
'''),
    md('## 1. Setup: theme from the palette, plots as sixel'),
    code('''
nb <- Sys.getenv("CARBONIAN_NOTEBOOK", getwd())
system2("python3", c(file.path(nb, "carbonian_ggplot.py"), "--install"), stdout = FALSE)
source("~/.config/carbonian/ggplot.R")     # theme_carbonian(), scales, geom defaults, carbonian_sixel()
carbonian_sixel(TRUE)
set.seed(7)
cat("accent:", carbonian$accent, " background:", carbonian$bg, "\\n")
'''),
    md('## 2. Lines with a legend'),
    code('''
x <- seq(0, 4 * pi, length.out = 400)
long <- data.frame(x = rep(x, 4), f = rep(c("sin x", "cos x", "sin x cos x", "sin x / x"), each = 400),
                   y = c(sin(x), cos(x), sin(x) * cos(x), sin(x) / x))
print(ggplot(long, aes(x, y, colour = f)) + geom_line(linewidth = 1) +
      labs(title = "Lines with a legend", x = "x (rad)", y = "y", colour = NULL))
'''),
    md('## 3. Scatter with a colour scale'),
    code('''
pts <- data.frame(a = rnorm(500)); pts$b <- rnorm(500, sd = 0.7) + 0.5 * pts$a; pts$d <- sqrt(pts$a^2 + pts$b^2)
print(ggplot(pts, aes(a, b, colour = d)) + geom_point(size = 2) + labs(title = "Scatter with a colormap", colour = "distance"))
'''),
    md('## 4. Histogram, heatmap, facets'),
    code('''
h <- data.frame(v = c(rnorm(3000, -1, 0.6), rnorm(2000, 1.5, 0.9)))
print(ggplot(h, aes(v)) + geom_histogram(bins = 40) + labs(title = "Histogram, two modes", x = "value", y = "count"))
'''),
    code('''
g <- expand.grid(x = seq(-3, 3, length.out = 120), y = seq(-1.5, 1.5, length.out = 60))
g$z <- sin(g$x * 2) * cos(g$y * 3) * exp(-(g$x^2 + g$y^2) / 6)
print(ggplot(g, aes(x, y, fill = z)) + geom_raster(interpolate = TRUE) +
      scale_x_continuous(expand = c(0, 0)) + scale_y_continuous(expand = c(0, 0)) + labs(title = "Heatmap"))
'''),
    code('''
print(ggplot(mtcars, aes(wt, mpg, colour = factor(cyl))) + geom_point(size = 2) + geom_smooth(method = "lm", se = FALSE) +
      facet_wrap(~ gear, labeller = label_both) + labs(title = "Facets: mtcars by gear", colour = "cyl"))
'''),
    md('## 5. Bars and boxplots'),
    code('''
print(ggplot(mpg, aes(class, hwy, fill = class)) + geom_boxplot(show.legend = FALSE) + labs(title = "Boxplot: highway mpg by class"))
'''),
    md('## 6. Text, accents and annotations'),
    code('''
d <- data.frame(t = seq(0, 10, length.out = 300)); d$y <- exp(-d$t / 4) * sin(3 * d$t)
print(ggplot(d, aes(t, y)) + geom_area(alpha = .25) + geom_line(linewidth = 1) +
      annotate("text", x = 5.5, y = -.5, label = "Olá, ação: text\\nthe quick brown fox 0123456789", hjust = 0, size = 3.2) +
      annotate("text", x = 2.5, y = .8, label = "peak 0.84", size = 3.4) + labs(title = "Text and grid", x = "time (s)", y = "amplitude"))
'''),
    md('## 7. Saving to PNG and looking at it'),
    code('''
dir.create("/tmp/carbonian-test-figs", showWarnings = FALSE)
p <- ggplot(mtcars, aes(hp, mpg)) + geom_point() + labs(title = "Saved with ggsave")
ggsave("/tmp/carbonian-test-figs/r-saved.png", p, width = 8, height = 4, dpi = 120, device = ragg::agg_png)
file.info("/tmp/carbonian-test-figs/r-saved.png")$size
system2("python3", c(file.path(nb, "carbonian_mplsixel.py"), "/tmp/carbonian-test-figs/r-saved.png"))
'''),
    md('## 8. Another palette'),
    code('''
system2("python3", c(file.path(nb, "carbonian_ggplot.py"), "--install", "amber"), stdout = FALSE)
source("~/.config/carbonian/ggplot.R"); carbonian_sixel(TRUE)
print(ggplot(mtcars, aes(wt, mpg)) + geom_point(size = 2) + labs(title = "Amber palette"))
system2("python3", c(file.path(nb, "carbonian_ggplot.py"), "--install"), stdout = FALSE)   # back to the system palette
'''),
    md('Done.'),
]

write('test-python.ipynb', {'display_name': 'Python 3', 'language': 'python', 'name': 'python3'}, 'python', PY)
write('test-r.ipynb', {'display_name': 'R', 'language': 'R', 'name': 'ir'}, 'R', R)
