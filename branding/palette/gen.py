#!/usr/bin/env python3
"""Put the Carbonian palettes into the packages, without touching the repository.

    gen.py --theme-root DIR         write carbonian-theme's generated files into DIR, a staging copy
                                    of branding/carbonian-theme (build.sh passes one)
    gen.py --shell-header FILE      write the compositor's built-in palette (carbonian-palette.h in
                                    the shell repository: a tracked file there, so only on request)

Nothing in the repository is written: the generated files are not tracked (.gitignore lists them,
in case an old checkout made them), so a build never leaves a clone dirty and the factory's pull
is never blocked. Without an option nothing is written (old callers keep working).

The palettes are palettes/*.toml; the library python3-carbonian (carbonian.palette) renders every
colour file from one. This script ships the palettes and copies of the library's modules in
carbonian-theme (an installed system makes its files with carbonian-palette, from the palette chosen
there), writes the default palette's files where packages fall back to them before carbonian-palette
has run, and the compositor's built-in palette. Colours that do not depend on the palette (ANSI by
index: sk, fzf, grep, eza, git) are written here.
"""
import argparse
import os
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
BR = HERE.parent
LIB = BR / 'python3-carbonian' / 'usr' / 'lib' / 'python3' / 'dist-packages'
sys.dont_write_bytecode = True   # no __pycache__ in the library's package tree (build.sh packs it)
sys.path.insert(0, str(LIB))
from carbonian import palette as op   # noqa: E402

LIBSRC = LIB / 'carbonian'
HEADER = 'Generated from branding/palette by gen.py: do not edit by hand.'
IDX = {k: i for i, k in enumerate(op.ORDER)}
R = {'accent': 'magenta', 'highlight': 'bright_magenta', 'text': 'white', 'muted': 'bright_black',
     'title': 'bright_white', 'ok': 'green', 'warn': 'yellow', 'error': 'red', 'info': 'cyan'}


def role(name):
    return IDX[R[name]]


def write(path, text, mode=0o644):
    path = pathlib.Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    os.chmod(path, mode)
    print('wrote', path)


def theme(root, default):
    """carbonian-theme's generated files, into the staging tree root."""
    root = pathlib.Path(root)

    # 1. the palettes and the code that renders them, for carbonian-palette on the installed system
    #    (R2 step 1: the theme keeps its copies of the library's modules; docs/r2-python-library.md)
    pals = root / 'usr/share/carbonian/palettes'
    for old in pals.glob('*.toml'):   # a palette removed from palettes/ must not linger
        old.unlink()
    for f in sorted((HERE / 'palettes').glob('*.toml')):
        write(pals / f.name, f.read_text())
    write(root / 'usr/lib/carbonian/carbonianpalette.py', (LIBSRC / 'palette.py').read_text())
    write(root / 'usr/lib/carbonian/panelstate.py', (LIBSRC / 'panelstate.py').read_text())

    # 2. the default palette's files, where they are read until carbonian-palette has made its own
    #    (the console's vtrgb, the terminals' schemes for terminals outside Carbonian)
    write(root / 'usr/share/carbonian/theme/vtrgb', default.vtrgb())
    term = root / 'usr/share/carbonian/terminals'
    write(term / 'windows-terminal.json', default.windows_terminal())
    write(term / 'kitty.conf', default.kitty())
    write(term / 'foot.ini', default.foot())
    write(term / 'alacritty.toml', default.alacritty())
    write(term / 'Xresources', default.xresources())

    # 3. colours by ANSI index: they follow whatever palette the terminal shows
    fzf = ','.join([
        f'fg:{role("text")}', 'bg:-1', f'hl:{role("highlight")}:bold',
        f'fg+:{role("title")}', 'bg+:-1', f'hl+:{role("highlight")}:bold',
        f'info:{role("muted")}', f'prompt:{role("accent")}', f'pointer:{role("highlight")}',
        f'marker:{role("ok")}', f'spinner:{role("accent")}', f'header:{role("muted")}',
        f'border:{role("muted")}', f'query:{role("title")}', 'gutter:-1',
    ])
    # skim (sk) takes most of fzf's names, but not "fg" (it is "normal"); "none" first, so that none
    # of its own 256-colour theme is left: every element is the terminal's palette, by ANSI index
    sk = ','.join([
        'none', f'normal:{role("text")}', 'bg:-1', f'matched:{role("highlight")}:bold',
        f'current:{role("title")}:bold', 'bg+:-1', f'current_match:{role("highlight")}:bold',
        f'info:{role("muted")}', f'prompt:{role("accent")}', f'cursor:{role("highlight")}',
        f'selected:{role("ok")}', f'spinner:{role("accent")}', f'header:{role("muted")}',
        f'border:{role("muted")}', f'query:{role("title")}', f'separator:{role("muted")}',
        f'scrollbar:{role("muted")}',
    ])
    m, d, h = 30 + role('accent'), 90, 90 + role('highlight') - 8   # SGR codes: 35, 90, 95
    eza = ':'.join([f'ur={m}', f'uw={m}', f'ux={m}', f'ue={m}', f'gr={d}', f'gw={d}', f'gx={d}',
                    f'tr={d}', f'tw={d}', f'tx={d}', f'da={d}', 'sn=37', f'sb={d}', f'uu={h}',
                    f'un={d}', f'gu={d}', f'gn={d}', 'lp=36', 'cc=33'])
    write(root / 'usr/share/carbonian/theme/colors.sh', f'''# {HEADER}
# Program colours by ANSI index, so they follow the terminal's palette (Carbonian's, on the console).
export GREP_COLORS='ms=01;{m}:mc=01;{m}:sl=:cx=:fn={m}:ln={d}:bn={d}:se={d}'
export SKIM_DEFAULT_OPTIONS="--color={sk} --prompt='» ' --marker='+' --layout=reverse --height=40% --border=rounded --info=inline-right"
export FZF_DEFAULT_OPTS="--color={fzf} --prompt='» ' --marker='+' --layout=reverse --height=40% --border=rounded --info=inline-right"
export BAT_THEME=ansi
export EZA_COLORS='{eza}'
''')

    gc = {
        'color': {'ui': 'auto'},
        'color "diff"': {'meta': f'{R["highlight"]} bold', 'frag': f'{R["accent"]}', 'func': f'{R["muted"]}',
                         'old': f'{R["error"]}', 'new': f'{R["ok"]}', 'commit': f'{R["warn"]}',
                         'whitespace': f'{R["error"]} reverse'},
        'color "status"': {'header': f'{R["muted"]}', 'branch': f'{R["accent"]} bold', 'added': f'{R["ok"]}',
                           'updated': f'{R["ok"]}', 'changed': f'{R["warn"]}', 'untracked': f'{R["muted"]}',
                           'unmerged': f'{R["error"]} bold', 'nobranch': f'{R["error"]} bold'},
        'color "branch"': {'current': f'{R["accent"]} bold', 'local': f'{R["text"]}', 'remote': f'{R["muted"]}',
                           'upstream': f'{R["info"]}'},
        'color "decorate"': {'HEAD': f'{R["highlight"]} bold', 'branch': f'{R["accent"]} bold',
                             'remoteBranch': f'{R["muted"]}', 'tag': f'{R["warn"]} bold', 'stash': f'{R["info"]}'},
        'color "grep"': {'match': f'{R["highlight"]} bold', 'filename': f'{R["accent"]}', 'linenumber': f'{R["muted"]}'},
        'alias': {'lg': "log --graph --date=relative --format='%C(brightblack)%h%C(reset) %C(bold magenta)%d%C(reset) %s %C(brightblack)%an, %ad%C(reset)'"},
    }
    text = f'# Carbonian git colours. {HEADER}\n# Included from /etc/gitconfig by carbonian-theme; ~/.gitconfig can override any of it.\n'
    for sec, kv in gc.items():
        text += f'[{sec}]\n' + ''.join(f'\t{k} = {v.replace("_", "") if sec != "alias" else v}\n' for k, v in kv.items())
    write(root / 'usr/share/carbonian/git/gitconfig', text)

    # 4. foot defaults for the Carbonian session: the colours are the chosen palette's
    write(root / 'usr/share/carbonian/foot/foot.ini', f"""# Carbonian foot defaults. {HEADER}
# carbonian-session and the sheets use this file unless ~/.config/foot/foot.ini exists. The colours
# (and the cursor's) are the palette's: carbonian-palette makes /var/lib/carbonian/palette/foot.ini.
font=JetBrains Mono:size=12,Symbols Nerd Font Mono:size=12,Carbonian Logo:size=12
pad=0x0
login-shell=yes
include=/var/lib/carbonian/palette/foot.ini

[csd]
preferred=none

[tweak]
ligatures=yes
# pictures sent with the kitty graphics protocol (carbonian-view, the notebooks' figures) drawn in full
# colour; foot keeps at most 512 MB of them (64 MB on 32-bit, the Pi 2): kitty-graphics-max-stored-mb
kitty-graphics=yes
""")

    # 5. the GTK theme's own colours (Carbonian's), before the chosen palette's in its gtk.css
    write(root / 'usr/share/themes/Carbonian/gtk-3.0/colors.css', default.gtk())


def main(argv=None):
    ap = argparse.ArgumentParser(description='Put the Carbonian palettes into the packages.')
    ap.add_argument('--theme-root', metavar='DIR', help='a staging copy of carbonian-theme to complete')
    ap.add_argument('--shell-header', metavar='FILE', help="write the compositor's built-in palette here")
    ap.add_argument('--palette', default='oliva', help='the default palette (palettes/NAME.toml)')
    a = ap.parse_args(argv)
    if not a.theme_root and not a.shell_header:
        print('gen.py: nothing to do (give --theme-root DIR and/or --shell-header FILE); '
              'the repository is never written', file=sys.stderr)
        return 0
    default = op.Palette(HERE / 'palettes' / f'{a.palette}.toml')
    if a.theme_root:
        theme(a.theme_root, default)
    if a.shell_header:
        # the compositor's built-in palette, for a system where carbonian-palette has not run yet
        write(a.shell_header, default.c_header())
    return 0


if __name__ == '__main__':
    sys.exit(main())
