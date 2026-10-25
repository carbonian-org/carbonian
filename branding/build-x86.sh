#!/bin/sh
# Publish the Carbonian layer for x86-64 (distribution carbonian-x86): see docs/vision.md,
# "Beyond the Pi". Over stock Debian trixie amd64, only the curation:
#   - branding packages: Architecture: all ones are the very same files as on the Pi (from
#     the pool of the carbonian distribution); the ones with C (carbonian-greet, carbonian-splash)
#     are compiled here with the native gcc;
#   - carbonian-desktop, the metapackage that pulls the experience in;
#   - amd64 builds of carbonian-shell, carbonian-gears, carbonian-devtools and the patched foot, made
#     in the x86 VM (host/x86-vm), passed as arguments (.deb files).
# A version already in carbonian-x86 is left alone (a rebuilt .deb differs in its bytes).
# Usage: build-x86.sh [extra.deb ...]
set -e
D=$(cd "$(dirname "$0")" && pwd)
REPO=/srv/build/carbonian/repo
OUT=/srv/build/work-x86
export GNUPGHOME=/srv/build/carbonian/gnupg
mkdir -p $OUT
# (no palette/gen.py here: only carbonian-theme needs it, and build.sh stages it with stage.sh)

published() {   # published <package> <version>: already in carbonian-x86?
  [ "$(reprepro -b $REPO --list-format '${version}' list carbonian-x86 "$1" | head -1)" = "$2" ]
}

# Architecture: all, shared with the Pi (the carbonian distribution lists them under armhf
# only, so "reprepro copy" does not see them: include the same files)
for P in carbonian-release python3-carbonian carbonian-theme carbonian-zsh carbonian-rice carbonian-wallpapers carbonian-nvim carbonian-survey carbonian-dev-tools carbonian-sync fonts-carbonian-symbols foot-terminfo foot-themes foot-extra-terminfo; do
  V=$(reprepro -b $REPO --list-format '${version}' list carbonian-pi2 $P | head -1)
  published $P "$V" && continue
  deb=$(find $REPO/pool -name "${P}_${V}_all.deb" | head -1)
  [ -n "$deb" ] && reprepro -b $REPO includedeb carbonian-x86 "$deb"
done

# with C: native build
for P in carbonian-greet carbonian-splash; do
  V=$(awk '/^Version:/{print $2}' $D/$P/DEBIAN/control)
  published $P "$V" && continue
  root=$(mktemp -d); cp -a $D/$P/. $root/; rm -rf $root/src; mkdir -p $root/usr/lib/carbonian
  sed -i 's/^Architecture: .*/Architecture: amd64/' $root/DEBIAN/control
  for c in $D/$P/src/*.c; do
    gcc -O2 -Wall -Wextra -o $root/usr/lib/carbonian/$(basename $c .c) $c -lm
    strip $root/usr/lib/carbonian/$(basename $c .c)
  done
  dpkg-deb --root-owner-group --build $root $OUT/${P}_${V}_amd64.deb >/dev/null
  rm -rf $root
  reprepro -b $REPO includedeb carbonian-x86 $OUT/${P}_${V}_amd64.deb
done

# the metapackage, with the PC's own packages (carbonian-desktop/platform-amd64)
V=$(awk '/^Version:/{print $2}' $D/carbonian-desktop/DEBIAN/control)
published carbonian-desktop "$V" || reprepro -b $REPO includedeb carbonian-x86 $($D/desktop-deb.sh amd64 $OUT)

for deb in "$@"; do
  P=$(dpkg-deb -f "$deb" Package); V=$(dpkg-deb -f "$deb" Version)
  published $P "$V" || reprepro -b $REPO includedeb carbonian-x86 "$deb"
done

rsync -a --delete $REPO/dists $REPO/pool carbonian-nas:carbonian/www/carbonian/
reprepro -b $REPO list carbonian-x86
