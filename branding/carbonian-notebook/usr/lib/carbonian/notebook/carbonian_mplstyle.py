#!/usr/bin/env python3
"""carbonian_mplstyle: a matplotlib style (and colormap) generated from a Carbonian palette.

Plots then follow `carbonian-palette set NAME` like the terminal does: the figure is the terminal's
black, text is the palette's white, the grid is `tones.line`, and the colour cycle starts with the
accent (`magenta`, in every palette) and goes on through cyan, yellow, green, red, blue and the
bright variants. Stdlib only here; matplotlib is imported only by use()/register().

    carbonian_mplstyle.py [NAME|FILE.toml]   write the .mplstyle to stdout (default: the system palette)
    carbonian_mplstyle.py --install [NAME]   write ~/.config/matplotlib/stylelib/carbonian.mplstyle
    import carbonian_mplstyle; carbonian_mplstyle.use()        plt.style.use + the `carbonian` colormap
"""
import os
import re
import sys

PALETTE_DIRS = ('~/.config/carbonian/palettes', '/etc/carbonian/palettes', '/usr/share/carbonian/palettes')
CYCLE = ('magenta', 'cyan', 'yellow', 'green', 'red', 'blue',
         'bright_magenta', 'bright_cyan', 'bright_yellow', 'bright_green', 'bright_red', 'bright_blue')


def read_palette(choice=None):
    """The palette as {'ansi': {...}, 'tones': {...}}: a .toml path, a palette name, or (None) the system's."""
    choice = choice or os.environ.get('CARBONIAN_PALETTE_FILE') or ''
    if not choice:
        for p in ('~/.config/carbonian/palette', '/etc/carbonian/palette'):
            try:
                with open(os.path.expanduser(p)) as f:
                    choice = f.readline().strip()
                if choice:
                    break
            except OSError:
                pass
    choice = choice or 'oliva'
    if os.path.isfile(choice):
        path = choice
    else:
        path = next((os.path.join(os.path.expanduser(d), choice + '.toml') for d in PALETTE_DIRS
                     if os.path.isfile(os.path.join(os.path.expanduser(d), choice + '.toml'))), None)
        if path is None:
            raise SystemExit('carbonian_mplstyle: no palette %r' % choice)
    out, cur = {}, None
    with open(path, encoding='utf-8') as f:
        for raw in f:
            line = re.sub(r'\s+#.*$', '', raw).strip()
            mt = re.match(r'^\[([A-Za-z0-9_.-]+)\]$', line)
            if mt:
                cur = out.setdefault(mt.group(1), {})
                continue
            mt = re.match(r'^([A-Za-z0-9_.-]+)\s*=\s*"([^"]*)"$', line)
            if mt and cur is not None:
                cur[mt.group(1)] = mt.group(2).lstrip('#').lower()
    out['name'] = os.path.splitext(os.path.basename(path))[0]
    return out


def mix(a, b, t):
    """Hex colours a and b (no #) mixed, t of the way to b."""
    ca, cb = (int(a[i:i + 2], 16) for i in (0, 2, 4)), (int(b[i:i + 2], 16) for i in (0, 2, 4))
    return ''.join('%02x' % round(x + (y - x) * t) for x, y in zip(ca, cb))


def colors(pal):
    a, t = pal['ansi'], pal.get('tones', {})
    bg = a['black']          # the terminal's own background, so the picture melts into it
    return dict(bg=bg, panel=t.get('surface', bg), line=t.get('line') or a['bright_black'], fg=a['white'],
                dim=a['bright_black'], bright=a['bright_white'], cycle=[a[k] for k in CYCLE],
                ramp=[t.get('surface_2', bg), a['blue'], a['magenta'], a['bright_magenta'], a['bright_white']])


def rc(pal):
    """The rcParams of the style, as an ordered list of (key, value) with colours as hex without #."""
    c = colors(pal)
    grid = mix(c['bg'], c['line'], 0.8)
    pane = mix(c['bg'], c['line'], 0.35)
    return [
        ('figure.facecolor', c['bg']), ('figure.edgecolor', c['bg']), ('savefig.facecolor', c['bg']),
        ('savefig.edgecolor', c['bg']),
        ('axes.facecolor', c['bg']), ('axes.edgecolor', c['line']), ('axes.labelcolor', c['fg']),
        ('axes.titlecolor', c['bright']), ('axes.titleweight', 'normal'), ('axes.linewidth', 1.0),
        ('axes.grid', True), ('grid.color', grid), ('grid.linewidth', 0.8), ('axes.axisbelow', True),
        ('axes.spines.top', False), ('axes.spines.right', False),
        ('xtick.color', mix(c['fg'], c['bg'], 0.25)),
        ('ytick.color', mix(c['fg'], c['bg'], 0.25)), ('text.color', c['fg']),
        ('legend.facecolor', c['panel']), ('legend.edgecolor', c['line']), ('legend.framealpha', 0.9),
        ('axes3d.xaxis.panecolor', pane), ('axes3d.yaxis.panecolor', pane), ('axes3d.zaxis.panecolor', pane),   # the 3D panes
        ('lines.linewidth', 2.0), ('patch.edgecolor', c['bg']), ('hist.bins', 30),
        ('font.family', 'DejaVu Sans Mono'), ('font.size', 11),
        ('axes.prop_cycle', "cycler('color', [%s])" % ', '.join("'%s'" % x for x in c['cycle'])),
    ]


def mplstyle(pal):
    lines = ['# carbonian.mplstyle, generated from the palette %r by carbonian_mplstyle.py; do not edit.' % pal['name'],
             '# Regenerate after `carbonian-palette set NAME`. The `carbonian` colormap is registered by use().']
    for k, v in rc(pal):
        lines.append('%s: %s' % (k, v if isinstance(v, str) and v.startswith('cycler') else
                                 ('True' if v is True else 'False' if v is False else v)))
    return '\n'.join(lines) + '\n'


def register(pal=None):
    """Register the `carbonian` colormap (surface -> blue -> accent -> bright accent -> white) and its reverse."""
    import matplotlib
    from matplotlib.colors import LinearSegmentedColormap
    pal = pal if isinstance(pal, dict) else read_palette(pal)
    cm = LinearSegmentedColormap.from_list('carbonian', ['#' + x for x in colors(pal)['ramp']], N=256)
    for m in (cm, cm.reversed()):
        try:
            matplotlib.colormaps.register(m, force=True)
        except TypeError:
            matplotlib.colormaps.register(m)
    return cm


def use(palette=None):
    """Apply the palette to matplotlib (rcParams + the `carbonian` colormap as the default). Returns the palette."""
    import matplotlib
    pal = palette if isinstance(palette, dict) else read_palette(palette)
    register(pal)
    from cycler import cycler
    for k, v in rc(pal):
        if k == 'axes.prop_cycle':
            matplotlib.rcParams[k] = cycler('color', ['#' + x for x in colors(pal)['cycle']])
        elif isinstance(v, str) and re.fullmatch(r'[0-9a-f]{6}', v):
            matplotlib.rcParams[k] = '#' + v
        else:
            matplotlib.rcParams[k] = v
    matplotlib.rcParams['image.cmap'] = 'carbonian'
    return pal


def main(argv):
    args = [a for a in argv if not a.startswith('--')]
    pal = read_palette(args[0] if args else None)
    if '--install' in argv:
        d = os.path.expanduser('~/.config/matplotlib/stylelib')
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, 'carbonian.mplstyle'), 'w') as f:
            f.write(mplstyle(pal))
        print('wrote', os.path.join(d, 'carbonian.mplstyle'), '(palette %s)' % pal['name'])
    else:
        sys.stdout.write(mplstyle(pal))


if __name__ == '__main__':
    main(sys.argv[1:])
