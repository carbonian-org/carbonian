#!/bin/sh
# A carbonian-palette hook: VS Code takes the new palette's colour theme. "$1" is the palette's name (also in CARBONIAN_PALETTE).
# It follows what the user chose: only a settings.json that already names a Carbonian theme ("workbench.colorTheme": "Carbonian ...", which
# carbonian-vscode --apply sets) gets the new one, by a one-line edit that leaves the comments and the rest of the file alone. It knows VS Code's own
# (~/.config/Code, extensions in ~/.vscode), VSCodium's, and every portable profile ~/.vscode-<name>/data (code --user-data-dir); more:
# CARBONIAN_VSCODE_PROFILES="SETTINGS_FILE:EXTENSIONS_DIR ...". In each of these profiles the theme extension is installed (copied) if it is missing.
# Installed by the package carbonian-vscode as /etc/carbonian/palette.d/50-vscode; by hand: cp palette-hook.sh ~/.config/carbonian/palette.d/50-vscode
pal=${1:-$CARBONIAN_PALETTE}
[ -n "$pal" ] || exit 0
SRC=/usr/share/carbonian/vscode
[ -f "$SRC/package.json" ] || SRC=${CARBONIAN_VSCODE:-$HOME/dev/carbonian/carbonian/vscode}
name="Carbonian $(printf '%s' "$pal" | cut -c1 | tr '[:lower:]' '[:upper:]')$(printf '%s' "$pal" | cut -c2-)"
for prof in "$HOME/.config/Code/User/settings.json:$HOME/.vscode/extensions" \
            "$HOME/.config/VSCodium/User/settings.json:$HOME/.vscode-oss/extensions" \
            $(for d in "$HOME"/.vscode-*/data; do [ -d "$d" ] && printf '%s ' "$d/User/settings.json:${d%/data}/extensions"; done) \
            $CARBONIAN_VSCODE_PROFILES; do
    f=${prof%%:*}; ext=${prof#*:}
    [ -f "$f" ] || continue
    python3 - "$f" "$name" "$ext" "$SRC" <<'PY'
import json, os, re, shutil, sys
path, name, ext, src = sys.argv[1:]
s = open(path).read()
pat = re.compile(r'("workbench\.colorTheme"\s*:\s*)"([^"]*)"')
m = pat.search(s)
if not m or 'Carbonian' not in m.group(2):
    sys.exit(0)                          # not a profile that uses the Carbonian theme: not ours to change
s = pat.sub(lambda m: m.group(1) + '"%s"' % name, s, count=1)
open(path, 'w').write(s)
try:                                     # the theme extension in that profile, if it is missing
    ver = json.load(open(os.path.join(src, 'package.json')))['version']
    dst = os.path.join(ext, 'carbonian.carbonian-theme-' + ver)
    if os.path.isdir(ext) and not os.path.isdir(dst):
        os.makedirs(dst)
        for n in ('package.json', 'LICENSE.md', 'README.md'):
            if os.path.exists(os.path.join(src, n)):
                shutil.copy2(os.path.join(src, n), dst)
        shutil.copytree(os.path.join(src, 'themes'), os.path.join(dst, 'themes'))
except (OSError, ValueError, KeyError):
    pass
PY
done
exit 0
