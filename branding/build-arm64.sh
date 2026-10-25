#!/bin/sh
# Publish the Carbonian layer for arm64 (distribution carbonian-arm64): the twin of build-x86.sh.
#   - Architecture: all branding packages: the very same files as on the other archives;
#   - carbonian-greet and carbonian-splash (C): cross-compiled here with aarch64-linux-gnu-gcc;
#   - carbonian-desktop for arm64 (carbonian-desktop/platform-arm64).
# A version already in carbonian-arm64 is left alone.
set -e
D=$(cd "$(dirname "$0")" && pwd)
REPO=/srv/build/carbonian/repo
OUT=/srv/build/work-arm64
export GNUPGHOME=/srv/build/carbonian/gnupg
mkdir -p $OUT
python3 $D/palette/gen.py >/dev/null
command -v aarch64-linux-gnu-gcc >/dev/null || sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q gcc-aarch64-linux-gnu libc6-dev-arm64-cross >/dev/null

published() {   # published <package> <version>: already in carbonian-arm64?
  [ "$(reprepro -b $REPO --list-format '${version}' list carbonian-arm64 "$1" | head -1)" = "$2" ]
}

# Architecture: all, the same files x86 publishes
for P in carbonian-release carbonian-theme carbonian-zsh carbonian-rice carbonian-wallpapers carbonian-nvim carbonian-survey carbonian-dev-tools carbonian-sync fonts-carbonian-symbols foot-terminfo foot-themes foot-extra-terminfo; do
  V=$(reprepro -b $REPO --list-format '${version}' list carbonian-x86 $P | head -1)
  [ -n "$V" ] || continue
  published $P "$V" && continue
  deb=$(find $REPO/pool -name "${P}_${V}_all.deb" | head -1)
  [ -n "$deb" ] && reprepro -b $REPO includedeb carbonian-arm64 "$deb"
done

# with C: cross-compiled
for P in carbonian-greet carbonian-splash; do
  V=$(awk '/^Version:/{print $2}' $D/$P/DEBIAN/control)
  published $P "$V" && continue
  root=$(mktemp -d); cp -a $D/$P/. $root/; rm -rf $root/src; mkdir -p $root/usr/lib/carbonian
  sed -i 's/^Architecture: .*/Architecture: arm64/' $root/DEBIAN/control
  for c in $D/$P/src/*.c; do
    aarch64-linux-gnu-gcc -O2 -Wall -Wextra -o $root/usr/lib/carbonian/$(basename $c .c) $c -lm
    aarch64-linux-gnu-strip $root/usr/lib/carbonian/$(basename $c .c)
  done
  dpkg-deb --root-owner-group --build $root $OUT/${P}_${V}_arm64.deb >/dev/null
  rm -rf $root
  reprepro -b $REPO includedeb carbonian-arm64 $OUT/${P}_${V}_arm64.deb
done

# the metapackage
V=$(awk '/^Version:/{print $2}' $D/carbonian-desktop/DEBIAN/control)
published carbonian-desktop "$V" || reprepro -b $REPO includedeb carbonian-arm64 $($D/desktop-deb.sh arm64 $OUT)

reprepro -b $REPO list carbonian-arm64 | wc -l
