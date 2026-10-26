#!/bin/sh
# A carbonian-palette hook: VS Code takes the new palette's colour theme. "$1" is the palette's name (also in CARBONIAN_PALETTE).
# Every settings.json it knows of gets "workbench.colorTheme": "Carbonian NAME", by a one-line edit that leaves the comments and the rest of
# the file alone: VS Code's own (~/.config/Code), VSCodium's, and the profile of the vscode-work function (~/.vscode-work/data). Others:
# CARBONIAN_VSCODE_SETTINGS="FILE FILE...". The theme extension has to be in that VS Code (apply.sh --with-extension, or copy the folder to its
# extensions directory); a file without the Carbonian theme set (no "Carbonian" in its colorTheme) is changed only if CARBONIAN_VSCODE_FORCE=1.
# Install: cp palette-hook.sh ~/.config/carbonian/palette.d/50-vscode && chmod +x ~/.config/carbonian/palette.d/50-vscode
pal=${1:-$CARBONIAN_PALETTE}
[ -n "$pal" ] || exit 0
name="Carbonian $(printf '%s' "$pal" | cut -c1 | tr '[:lower:]' '[:upper:]')$(printf '%s' "$pal" | cut -c2-)"
for f in "$HOME/.config/Code/User/settings.json" "$HOME/.config/VSCodium/User/settings.json" "$HOME/.vscode-work/data/User/settings.json" $CARBONIAN_VSCODE_SETTINGS; do
    [ -f "$f" ] || continue
    python3 - "$f" "$name" <<'PY'
import os, re, sys
path, name = sys.argv[1:]
s = open(path).read()
pat = re.compile(r'("workbench\.colorTheme"\s*:\s*)"([^"]*)"')
m = pat.search(s)
if m:
    if 'Carbonian' not in m.group(2) and not os.environ.get('CARBONIAN_VSCODE_FORCE'):
        sys.exit(0)                      # the user chose another theme: not ours to change
    s = pat.sub(lambda m: m.group(1) + '"%s"' % name, s, count=1)
else:
    i = s.find('{')
    if i < 0:
        sys.exit(0)
    s = s[:i + 1] + '\n    "workbench.colorTheme": "%s",' % name + s[i + 1:]
open(path, 'w').write(s)
PY
done
exit 0
