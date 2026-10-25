#!/bin/bash
# Add the build-dependency closure of source packages to the local build-dep mirror.
# Usage: mirror-add-bd.sh <source|/srv/build/src/<pkg>/<file>.dsc> [...]
# (a .dsc for sources Raspbian does not have: our own packages, upstream ones)
# The closure is resolved against an empty dpkg status, so it lists everything the
# build chroot could need; only name=version pairs the mirror lacks are downloaded.
set -e
. "$(dirname "$(readlink -f "$0")")/host.sh"
B=$BUILD_ROOT; T=$B/chroots/tools; M=$B/mirror
[ $# -gt 0 ] || { echo "usage: $0 <source>..."; exit 1; }
mountpoint -q $T/mirror || sudo mount --bind $M $T/mirror
mountpoint -q $T/src || { sudo mkdir -p $T/src && sudo mount --bind $B/src $T/src; }   # /src: our sources
want=$(mktemp); have=$(mktemp)
for s in "$@"; do
  case $s in *.dsc) s=/src/${s#$B/src/} ;; esac   # $B/src is /src in the tools chroot
  sudo chroot $T apt-get -s -q -o Dir::State::status=/dev/null --arch-only build-dep "$s" 2>/dev/null \
    | awk '/^Inst /{v=$3; gsub(/[()\[\]]/,"",v); print $2"="v}' >> $want
done
ls $M/*.deb | xargs -n1 basename | sed -E 's/_([^_]+)_[^_]+\.deb$/=\1/; s/%3a/:/' > $have
missing=$(sort -u $want | grep -vxF -f $have || true)
rm -f $want $have
n=$(printf '%s' "$missing" | grep -c . || true)
echo "missing in mirror: $n"
[ "$n" -gt 0 ] || exit 0
printf '%s\n' $missing | xargs -n40 -P8 sudo chroot $T sh -c 'cd /mirror && apt-get download -q "$@" >/dev/null 2>&1 || echo "BATCH-FAILED $1"' _
sudo chown -R "$(id -un):" $M
cd $M && dpkg-scanpackages --multiversion . /dev/null 2>/dev/null > Packages && gzip -kf Packages
echo "mirror now: $(grep -c '^Package:' Packages) entries"
