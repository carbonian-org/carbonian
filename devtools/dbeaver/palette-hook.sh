#!/bin/sh
# A carbonian-palette hook: DBeaver's theme is made again in the new palette's colours, so that the next start of DBeaver (the dbeaver
# launcher of this folder) takes it; a DBeaver that is open keeps the old colours until it is restarted, and the hook says so.
# Installed by the package carbonian-dbeaver as /etc/carbonian/palette.d/70-dbeaver; by hand: cp palette-hook.sh ~/.config/carbonian/palette.d/70-dbeaver
# (and gen-dbeaver-theme.py in ~/.local/bin, where the launcher is). Nothing happens for a user who never installed them.
pal=${1:-$CARBONIAN_PALETTE}
GEN=/usr/lib/carbonian/dbeaver/gen-dbeaver-theme.py
[ -f "$GEN" ] || GEN=$HOME/.local/bin/gen-dbeaver-theme.py
[ -n "$pal" ] && [ -f "$GEN" ] && [ -f "$HOME/.local/share/carbonian/dbeaver-theme/plugin.xml" ] || exit 0
D=$HOME/.local/share/carbonian/dbeaver-theme
python3 "$GEN" "$pal" --out "$D" >/dev/null 2>&1 && printf '%s\n' "$pal" > "$D/.palette"
if pgrep -x dbeaver >/dev/null 2>&1 || pgrep -f 'dbeaver-ce/jre/bin/java' >/dev/null 2>&1; then
    command -v notify-send >/dev/null 2>&1 && notify-send -a carbonian-palette "DBeaver" "Restart DBeaver to take the palette $pal"
fi
exit 0
