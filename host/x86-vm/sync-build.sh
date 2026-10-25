#!/bin/bash
# Sync Carbonian's portable code into the x86 dev VM, build it natively there and install it.
#   /srv/x86/sync-build.sh [SRC]      SRC defaults to ~/src (with shell/ and carbonian/ in it)
# Installs to /usr in the guest (carbonian-greeter starts /usr/bin/carbonian-session by absolute path):
#   carbonian-shell, carbonian-session, carbonian-greeter, carbonian-gears (+ glgears), carbonian-glinfo,
#   /usr/share/carbonian/{foot,terminals,theme} from branding/carbonian-theme.
set -euo pipefail
SRC=$(realpath "${1:-$HOME/src/carbonian}")
D=/srv/x86
SSH=(ssh -F $D/ssh/config carbonian-x86)
for d in shell gears branding; do [ -d "$SRC/$d" ] || { echo "no $SRC/$d" >&2; exit 1; }; done
"${SSH[@]}" -n true || { echo "VM not reachable; start it with $D/run-vm.sh" >&2; exit 1; }
rsync -a --delete -e "ssh -F $D/ssh/config" --exclude build/ \
  "$SRC/shell" "$SRC/gears" "$SRC/branding" carbonian-x86:carbonian/
"${SSH[@]}" -n 'set -e
cd ~/carbonian
for p in shell gears; do
  [ -d build-$p ] || meson setup build-$p $p --prefix=/usr -Dbuildtype=release >/dev/null
  meson compile -C build-$p
  sudo meson install -C build-$p --quiet
done
sudo mkdir -p /usr/share/carbonian
# the theme with its generated files (foot.ini, terminals, vtrgb), staged as the package build does
rm -rf build-theme; sh branding/stage.sh carbonian-theme build-theme
sudo cp -r build-theme/usr/share/carbonian/. /usr/share/carbonian/
# stock Debian foot lacks the Carbonian ligatures patch: drop the option it would reject
dpkg-query -W foot 2>/dev/null | grep -q carbonian || sudo sed -i '/^ligatures=/d' /usr/share/carbonian/foot/foot.ini
# the Carbonian console palette, as on the Pi: entry 0 is the background of the compositor, so the
# console between two compositors shows that colour (greetd re-applies it at start)
sudo /usr/bin/setvtrgb /usr/share/carbonian/theme/vtrgb
echo "installed: $(carbonian-shell -h 2>&1 | head -1 || true)"
ls -l /usr/bin/carbonian-shell /usr/bin/carbonian-session /usr/bin/carbonian-greeter /usr/bin/carbonian-gears /usr/bin/glgears /usr/bin/carbonian-glinfo'
