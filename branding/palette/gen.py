#!/usr/bin/env python3
"""Put the Carbonian palettes into the packages.

Run from branding/: python3 palette/gen.py   (build.sh does it before packaging)

The palettes are palettes/*.toml; carbonianpalette.py renders every colour file from one. This
script ships both in carbonian-theme (an installed system makes its files with carbonian-palette, from
the palette chosen there), writes the default palette's files where packages fall back to them
before carbonian-palette has run, and the compositor's built-in palette (shell/src/carbonian-palette.h).
Colours that do not depend on the palette (ANSI by index: fzf, grep, eza, git) are written here.
"""
import pathlib
import shutil
import sys

HERE = pathlib.Path(__file__).resolve().parent
BR = HERE.parent
sys.path.insert(0, str(HERE))
import carbonianpalette as op   # noqa: E402

THEME = BR / 'carbonian-theme'
HEADER = 'Generated from branding/palette by gen.py: do not edit by hand.'
default = op.Palette(HERE / 'palettes' / 'oliva.toml')
IDX = {k: i for i, k in enumerate(op.ORDER)}
R = {'accent': 'magenta', 'highlight': 'bright_magenta', 'text': 'white', 'muted': 'bright_black',
     'title': 'bright_white', 'ok': 'green', 'warn': 'yellow', 'error': 'red', 'info': 'cyan'}


def role(name):
    return IDX[R[name]]


def write(rel, text):
    path = BR / rel if not isinstance(rel, pathlib.Path) else rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    print('wrote', path)


# 1. the palettes and the code that renders them, for carbonian-palette on the installed system
for f in sorted((HERE / 'palettes').glob('*.toml')):
    write(THEME / 'usr/share/carbonian/palettes' / f.name, f.read_text())
write(THEME / 'usr/lib/carbonian/carbonianpalette.py', (HERE / 'carbonianpalette.py').read_text())

# 2. the default palette's files, where they are read until carbonian-palette has made its own
#    (the console's vtrgb, the terminals' schemes for terminals outside Carbonian)
write('carbonian-theme/usr/share/carbonian/theme/vtrgb', default.vtrgb())
term = 'carbonian-theme/usr/share/carbonian/terminals'
write(f'{term}/windows-terminal.json', default.windows_terminal())
write(f'{term}/kitty.conf', default.kitty())
write(f'{term}/foot.ini', default.foot())
write(f'{term}/alacritty.toml', default.alacritty())
write(f'{term}/Xresources', default.xresources())

# 3. colours by ANSI index: they follow whatever palette the terminal shows
fzf = ','.join([
    f'fg:{role("text")}', 'bg:-1', f'hl:{role("highlight")}:bold',
    f'fg+:{role("title")}', 'bg+:-1', f'hl+:{role("highlight")}:bold',
    f'info:{role("muted")}', f'prompt:{role("accent")}', f'pointer:{role("highlight")}',
    f'marker:{role("ok")}', f'spinner:{role("accent")}', f'header:{role("muted")}',
    f'border:{role("muted")}', f'query:{role("title")}', 'gutter:-1',
])
m, d, h = 30 + role('accent'), 90, 90 + role('highlight') - 8   # SGR codes: 35, 90, 95
eza = ':'.join([f'ur={m}', f'uw={m}', f'ux={m}', f'ue={m}', f'gr={d}', f'gw={d}', f'gx={d}',
                f'tr={d}', f'tw={d}', f'tx={d}', f'da={d}', 'sn=37', f'sb={d}', f'uu={h}',
                f'un={d}', f'gu={d}', f'gn={d}', 'lp=36', 'cc=33'])
write('carbonian-theme/usr/share/carbonian/theme/colors.sh', f'''# {HEADER}
# Program colours by ANSI index, so they follow the terminal's palette (Carbonian's, on the console).
export GREP_COLORS='ms=01;{m}:mc=01;{m}:sl=:cx=:fn={m}:ln={d}:bn={d}:se={d}'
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
write('carbonian-theme/usr/share/carbonian/git/gitconfig', text)

# 4. the compositor's built-in palette, for a system where carbonian-palette has not run yet
# the shell is its own repository since the split: next to this one in a workspace (shell/shell/src),
# or not at all (then there is nothing to update here)
for src in (BR.parent.parent / 'shell' / 'shell' / 'src', BR.parent / 'shell' / 'src'):
    if src.is_dir():
        write(src / 'carbonian-palette.h', default.c_header())
        break

# 5. foot defaults for the Carbonian session: the colours are the chosen palette's
write('carbonian-theme/usr/share/carbonian/foot/foot.ini', f"""# Carbonian foot defaults. {HEADER}
# carbonian-session and the sheets use this file unless ~/.config/foot/foot.ini exists. The colours
# (and the cursor's) are the palette's: carbonian-palette makes /var/lib/carbonian/palette/foot.ini.
font=JetBrains Mono:size=12,Symbols Nerd Font Mono:size=12,Carbonian Logo:size=12
pad=24x20
login-shell=yes
include=/var/lib/carbonian/palette/foot.ini

[csd]
preferred=none

[tweak]
ligatures=yes
""")

# 6. the GTK theme's own colours (Carbonian's), before the chosen palette's in its gtk.css
write('carbonian-theme/usr/share/themes/Carbonian/gtk-3.0/colors.css', default.gtk())
