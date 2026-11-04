#!/bin/sh
# Publish the Carbonian branding layer to one port's suite (factory/ports.conf), for every port whose
# branding field is publish-port (x86, arm64, riscv64...). Over stock Debian trixie, only the curation:
#   - the Architecture: all packages (every branding package here with Architecture: all, and foot's
#     arch-all binaries): the very same files as on the other suites, taken from the pool at the
#     version the arch-all port has (the one whose branding is build.sh: carbonian-pi2, where
#     branding/build.sh builds them; the sync runs it first);
#   - the packages with C (src/*.c: carbonian-greet, carbonian-splash): compiled here with the
#     build machine's gcc (cross field "-") or with <cross>-gcc (installed on first use);
#   - the Rust programs (a package with a file "rust": carbonian-sixel), built for the port by
#     rust-deb.sh with the pinned rustup toolchain and the port's cross linker;
#   - the bundles (a package with a file "bundle": carbonian-xcontainer), Debian's files carried
#     without installing their packages, by bundle-deb.sh;
#   - carbonian-desktop for the port (desktop-deb.sh, carbonian-desktop/platform-<platform>);
#   - extra .debs given as arguments.
# A version already in the suite is left alone (a rebuilt .deb differs in its bytes). Nothing is
# rsynced to the NAS here: the sync does it at its end (build-x86.sh, the manual way, does too).
# The Pi (pi2) keeps branding/build.sh: it is where the arch-all packages are built (staged with
# stage.sh), and its C programs need the Cortex-A7 flags of the baked toolchain.
# Usage: publish-port.sh <port> [extra.deb ...]
set -e
D=$(cd "$(dirname "$0")" && pwd); F=$(dirname "$D")/factory
. "$F/host.sh"; . "$F/ports.sh"
PORT=${1:?usage: publish-port.sh <port> [extra.deb ...]}; shift
SUITE=$(port_get $PORT suite) || { echo "publish-port.sh: no port $PORT in $PORTS_CONF" >&2; exit 2; }
A=$(port_get $PORT arch); CROSS=$(port_get $PORT cross); PLAT=$(port_get $PORT platform)
[ "$(port_get $PORT branding)" = publish-port ] || { echo "publish-port.sh: $PORT's branding is $(port_get $PORT branding)" >&2; exit 2; }
ALLPORT=$(port_table | awk '$9 == "build.sh" {print $1; exit}')
ALLSUITE=$(port_get ${ALLPORT:-x86} suite)
REPO=$BUILD_ROOT/carbonian/repo
OUT=$BUILD_ROOT/work-$PORT
export GNUPGHOME=$BUILD_ROOT/carbonian/gnupg
mkdir -p $OUT

published() {   # published <package> <version>: already in the port's suite?
  [ "$(reprepro -b $REPO --list-format '${version}' list $SUITE "$1" | head -1)" = "$2" ]
}

# Architecture: all, shared (the other suites list them under their own architecture only, so
# "reprepro copy" does not see them: include the same files)
# (an "if", not "&&": with the last package not arch-all, the loop's status would stop set -e here)
ALL=$(for c in $D/*/DEBIAN/control; do if awk '/^Architecture: all$/{f=1} END{exit !f}' $c; then basename $(dirname $(dirname $c)); fi; done)
for P in $ALL foot-terminfo foot-themes foot-extra-terminfo; do
  V=$(reprepro -b $REPO --list-format '${version}' list $ALLSUITE $P | head -1)
  [ -n "$V" ] || continue
  published $P "$V" && continue
  deb=$(find $REPO/pool -name "${P}_${V}_all.deb" | head -1)
  [ -n "$deb" ] && reprepro -b $REPO includedeb $SUITE "$deb"
done

# with C: native or cross
if [ "$CROSS" = - ]; then CC=gcc; STRIP=strip
else
  CC=$CROSS-gcc; STRIP=$CROSS-strip
  command -v $CC >/dev/null || sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q gcc-$CROSS libc6-dev-$A-cross >/dev/null
fi
for src in $D/*/src; do
  P=$(basename $(dirname $src)); [ -f $D/$P/DEBIAN/control ] && ls $src/*.c >/dev/null 2>&1 || continue
  V=$(awk '/^Version:/{print $2}' $D/$P/DEBIAN/control)
  published $P "$V" && continue
  root=$(mktemp -d); cp -a $D/$P/. $root/; rm -rf $root/src; mkdir -p $root/usr/lib/carbonian
  sed -i "s/^Architecture: .*/Architecture: $A/" $root/DEBIAN/control
  for c in $src/*.c; do
    $CC -O2 -Wall -Wextra -o $root/usr/lib/carbonian/$(basename $c .c) $c -lm
    $STRIP $root/usr/lib/carbonian/$(basename $c .c)
  done
  dpkg-deb --root-owner-group --build $root $OUT/${P}_${V}_$A.deb >/dev/null
  rm -rf $root
  reprepro -b $REPO includedeb $SUITE $OUT/${P}_${V}_$A.deb
done

# Rust: before the metapackage, which may depend on them
for r in $D/*/rust; do
  [ -f $r ] && [ -f $(dirname $r)/DEBIAN/control ] || continue
  sh $D/rust-deb.sh $PORT $(basename $(dirname $r))
done

# files of Debian's packages, carried without installing them (a file "bundle": carbonian-xcontainer)
for b in $D/*/bundle; do
  [ -f $b ] && [ -f $(dirname $b)/DEBIAN/control ] || continue
  sh $D/bundle-deb.sh $PORT $(basename $(dirname $b))
done

# the metapackage, with the port's own packages (carbonian-desktop/platform-<platform>)
V=$(awk '/^Version:/{print $2}' $D/carbonian-desktop/DEBIAN/control)
published carbonian-desktop "$V" || reprepro -b $REPO includedeb $SUITE $($D/desktop-deb.sh $A $OUT $PLAT)

for deb in "$@"; do
  P=$(dpkg-deb -f "$deb" Package); V=$(dpkg-deb -f "$deb" Version)
  published $P "$V" || reprepro -b $REPO includedeb $SUITE "$deb"
done
echo "$SUITE: $(reprepro -b $REPO list $SUITE | wc -l) entries"
