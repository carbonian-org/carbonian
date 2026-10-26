#!/usr/bin/env python3
"""The five plots every candidate draws, from the same seeded data (1000x500 px).

    demo.py [--style carbonian|default] [--palette NAME|FILE] [--save DIR] [--only 1,3] [--each]
Under a sixel backend (MPLBACKEND=module://carbonian_mplsixel) plt.show() puts the pictures in the
terminal; --save DIR writes PNGs instead (Agg). Times go to stderr.
"""
import argparse
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import matplotlib
import numpy as np

ap = argparse.ArgumentParser()
ap.add_argument('--style', default='default')
ap.add_argument('--palette')
ap.add_argument('--save')
ap.add_argument('--dump', help='write the data as CSV in DIR (demo.R reads it)')
ap.add_argument('--only', default='1,2,3,4,5')
a = ap.parse_args()
if a.save:
    matplotlib.use('Agg')
import matplotlib.pyplot as plt

if a.style == 'carbonian':
    import carbonian_mplstyle
    carbonian_mplstyle.use(a.palette)

rng = np.random.default_rng(7)
x = np.linspace(0, 4 * np.pi, 400)
pts = rng.normal(size=(500, 2)) * [1.0, 0.7]
pts[:, 1] += 0.5 * pts[:, 0]
z = np.hypot(pts[:, 0], pts[:, 1])
hist = np.concatenate([rng.normal(-1, 0.6, 3000), rng.normal(1.5, 0.9, 2000)])
gx, gy = np.meshgrid(np.linspace(-3, 3, 120), np.linspace(-1.5, 1.5, 60))
heat = np.sin(gx * 2) * np.cos(gy * 3) * np.exp(-(gx ** 2 + gy ** 2) / 6)


if a.dump:
    os.makedirs(a.dump, exist_ok=True)
    np.savetxt(a.dump + '/lines.csv', np.column_stack([x, np.sin(x), np.cos(x), np.sin(x) * np.cos(x), np.sinc(x / np.pi)]), delimiter=',', header='x,sin x,cos x,sin x cos x,sin x / x', comments='')
    np.savetxt(a.dump + '/pts.csv', np.column_stack([pts, z]), delimiter=',', header='a,b,d', comments='')
    np.savetxt(a.dump + '/hist.csv', hist, header='v', comments='')
    np.savetxt(a.dump + '/heat.csv', np.column_stack([gx.ravel(), gy.ravel(), heat.ravel()]), delimiter=',', header='x,y,z', comments='')
    sys.exit(0)


def fig_():
    return plt.figure(figsize=(10, 5), dpi=100)


def p1():
    f = fig_(); ax = f.add_subplot()
    for i, (lab, fn) in enumerate([('sin x', np.sin), ('cos x', np.cos), ('sin x cos x', lambda t: np.sin(t) * np.cos(t)),
                                   ('sin x / x', lambda t: np.sinc(t / np.pi))]):
        ax.plot(x, fn(x), label=lab)
    ax.set(title='Lines with a legend', xlabel='x (rad)', ylabel='y'); ax.legend(loc='upper right')


def p2():
    f = fig_(); ax = f.add_subplot()
    s = ax.scatter(pts[:, 0], pts[:, 1], c=z, s=28)
    f.colorbar(s, label='distance'); ax.set(title='Scatter with a colormap', xlabel='a', ylabel='b')


def p3():
    f = fig_(); ax = f.add_subplot()
    ax.hist(hist, bins=40); ax.set(title='Histogram, two modes', xlabel='value', ylabel='count')


def p4():
    f = fig_(); ax = f.add_subplot()
    im = ax.imshow(heat, extent=(-3, 3, -1.5, 1.5), aspect='auto'); f.colorbar(im)
    ax.set(title='Heatmap', xlabel='x', ylabel='y'); ax.grid(False)


def p5():
    ctx = plt.style.context('dark_background') if a.style == 'default' else plt.style.context({})
    with ctx:
        f = fig_(); ax = f.add_subplot()
        t = np.linspace(0, 10, 300)
        ax.plot(t, np.exp(-t / 4) * np.sin(3 * t), lw=2, label='damped')
        ax.fill_between(t, np.exp(-t / 4) * np.sin(3 * t), alpha=0.25)
        ax.annotate('peak 0.84', (0.5, 0.84), (2.5, 0.8), arrowprops=dict(arrowstyle='->', color=plt.rcParams['text.color']))
        ax.text(5, -0.55, 'Olá, ação: text 10 pt / 8 pt\nthe quick brown fox 0123456789', fontsize=10)
        ax.grid(True); ax.set(title='Dark figure: text and grid', xlabel='time (s)', ylabel='amplitude'); ax.legend()
        draw(f, 5)
    return None


def draw(f, n):
    if a.save:
        os.makedirs(a.save, exist_ok=True)
        f.savefig(os.path.join(a.save, 'plot%d.png' % n))


for n in a.only.split(','):
    t0 = time.perf_counter()
    r = dict(zip('12345', (p1, p2, p3, p4, p5)))[n]()
    if n != '5':
        draw(plt.gcf(), int(n))
    plt.show() if not a.save else plt.close('all')
    sys.stderr.write('plot %s: %.2f s\n' % (n, time.perf_counter() - t0))
