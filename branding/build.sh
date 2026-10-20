#!/bin/sh
# Build branding packages (default: all of them) and add them to the repo.
# A package with src/*.c is compiled for Cortex-A7 with the cross gcc into usr/lib/carbonian.
# carbonian-desktop is built per platform (desktop-deb.sh armhf).
# Usage: build.sh [carbonian-release|carbonian-theme|carbonian-splash ...]
set -e
D=$(cd "$(dirname "$0")" && pwd)
python3 $D/palette/gen.py >/dev/null   # colours come from palette/palette.toml
# default: every package here (a directory with DEBIAN/control), carbonian-desktop last
[ $# -gt 0 ] || set -- $(for c in $D/*/DEBIAN/control; do p=$(basename $(dirname $(dirname $c))); [ $p = carbonian-desktop ] || echo $p; done) carbonian-desktop
published() {   # published <package> <version>: already in carbonian-pi2?
  [ "$(reprepro -b /srv/build/carbonian/repo --list-format '${version}' list carbonian-pi2 "$1" | head -1)" = "$2" ]
}
for P in "$@"; do
  published $P "$(awk '/^Version:/{print $2}' $D/$P/DEBIAN/control)" && continue
  if [ $P = carbonian-desktop ]; then
    GNUPGHOME=/srv/build/carbonian/gnupg reprepro -b /srv/build/carbonian/repo includedeb carbonian-pi2 $($D/desktop-deb.sh armhf /srv/build/work)
    continue
  fi
  V=$(awk '/^Version:/{print $2}' $D/$P/DEBIAN/control)
  A=$(awk '/^Architecture:/{print $2}' $D/$P/DEBIAN/control)
  # Architecture: all, already in the pool (published for x86 first): the very same file
  pooled=$(find /srv/build/carbonian/repo/pool -name "${P}_${V}_all.deb" | head -1)
  if [ "$A" = all ] && [ -n "$pooled" ]; then
    GNUPGHOME=/srv/build/carbonian/gnupg reprepro -b /srv/build/carbonian/repo includedeb carbonian-pi2 $pooled
    continue
  fi
  root=$D/$P
  if [ -d $D/$P/src ]; then
    root=$(mktemp -d); cp -a $D/$P/. $root/; rm -rf $root/src; mkdir -p $root/usr/lib/carbonian
    for c in $D/$P/src/*.c; do
      arm-linux-gnueabihf-gcc -O2 -Wall -Wextra -mcpu=cortex-a7 -mfpu=neon-vfpv4 -mfloat-abi=hard \
        -o $root/usr/lib/carbonian/$(basename $c .c) $c -lm
      arm-linux-gnueabihf-strip $root/usr/lib/carbonian/$(basename $c .c)
    done
  fi
  out=/srv/build/work/${P}_${V}_${A}.deb
  dpkg-deb --root-owner-group --build $root $out
  [ "$root" = $D/$P ] || rm -rf $root
  GNUPGHOME=/srv/build/carbonian/gnupg reprepro -b /srv/build/carbonian/repo includedeb carbonian-pi2 $out
done
rsync -a --delete /srv/build/carbonian/repo/dists /srv/build/carbonian/repo/pool carbonian-nas:carbonian/www/carbonian/
