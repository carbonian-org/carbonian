"""The palette functions of gen-dbeaver-theme.py: a copy of read_palette, mix and colors of carbonian_mplstyle (the notebook package), so that this package needs nothing else."""
import os
import re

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
