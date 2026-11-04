#!/bin/sh
# Build branding packages (default: all of them) and add them to the repo.
# A package with src/*.c is compiled for Cortex-A7 with the cross gcc into usr/lib/carbonian.
# carbonian-desktop is built per platform (desktop-deb.sh armhf).
# A package with a file "rust" is a Rust program: rust-deb.sh pi2 builds it (armv7, Cortex-A7).
# A package with a file "bundle" carries Debian's files (bundle-deb.sh; built only for its control's
# Architecture: carbonian-xcontainer, amd64, is skipped here).
# Usage: build.sh [carbonian-release|carbonian-theme|carbonian-splash ...]
set -e
D=$(cd "$(dirname "$0")" && pwd)
. "$D/../factory/host.sh"
# default: every package here (a directory with DEBIAN/control), carbonian-desktop last
[ $# -gt 0 ] || set -- $(for c in $D/*/DEBIAN/control; do p=$(basename $(dirname $(dirname $c))); [ $p = carbonian-desktop ] || echo $p; done) carbonian-desktop
published() {   # published <package> <version>: already in carbonian-pi2?
  [ "$(reprepro -b $BUILD_ROOT/carbonian/repo --list-format '${version}' list carbonian-pi2 "$1" | head -1)" = "$2" ]
}
for P in "$@"; do
  published $P "$(awk '/^Version:/{print $2}' $D/$P/DEBIAN/control)" && continue
  if [ $P = carbonian-desktop ]; then
    GNUPGHOME=$BUILD_ROOT/carbonian/gnupg reprepro -b $BUILD_ROOT/carbonian/repo includedeb carbonian-pi2 $($D/desktop-deb.sh armhf $BUILD_ROOT/work)
    continue
  fi
  if [ -f $D/$P/rust ]; then sh $D/rust-deb.sh pi2 $P; continue; fi
  if [ -f $D/$P/bundle ]; then sh $D/bundle-deb.sh pi2 $P; continue; fi
  V=$(awk '/^Version:/{print $2}' $D/$P/DEBIAN/control)
  A=$(awk '/^Architecture:/{print $2}' $D/$P/DEBIAN/control)
  # Architecture: all, already in the pool (published for x86 first): the very same file
  pooled=$(find $BUILD_ROOT/carbonian/repo/pool -name "${P}_${V}_all.deb" | head -1)
  if [ "$A" = all ] && [ -n "$pooled" ]; then
    GNUPGHOME=$BUILD_ROOT/carbonian/gnupg reprepro -b $BUILD_ROOT/carbonian/repo includedeb carbonian-pi2 $pooled
    continue
  fi
  # a staging copy (stage.sh adds the generated files): the build never writes into the repository
  root=$(mktemp -d)
  sh $D/stage.sh $P $root
  if [ -d $D/$P/src ]; then
    mkdir -p $root/usr/lib/carbonian
    for c in $D/$P/src/*.c; do
      arm-linux-gnueabihf-gcc -O2 -Wall -Wextra -mcpu=cortex-a7 -mfpu=neon-vfpv4 -mfloat-abi=hard \
        -o $root/usr/lib/carbonian/$(basename $c .c) $c -lm
      arm-linux-gnueabihf-strip $root/usr/lib/carbonian/$(basename $c .c)
    done
  fi
  out=$BUILD_ROOT/work/${P}_${V}_${A}.deb
  dpkg-deb --root-owner-group --build $root $out
  rm -rf $root
  GNUPGHOME=$BUILD_ROOT/carbonian/gnupg reprepro -b $BUILD_ROOT/carbonian/repo includedeb carbonian-pi2 $out
done
rsync -a --delete $BUILD_ROOT/carbonian/repo/dists $BUILD_ROOT/carbonian/repo/pool "$NAS_HOST:$NAS_DIR/"
