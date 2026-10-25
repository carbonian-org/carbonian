#!/bin/bash
# Build an Carbonian-native package (code of our own, packaged in its debian/ directory) with
# the same sbuild pipeline as the Debian sources: makes a 3.0 (native) source package from
# the directory into /srv/build/src/<name>/ and queues it.
# Usage: build-native.sh <source-dir>      e.g. build-native.sh ~/src/shell/shell
set -e
. "$(dirname "$(readlink -f "$0")")/host.sh"
dir=$(cd "$1" && pwd); B=$BUILD_ROOT
name=$(dpkg-parsechangelog -l "$dir/debian/changelog" -S Source)
ver=$(dpkg-parsechangelog -l "$dir/debian/changelog" -S Version)
W=$(mktemp -d); trap 'rm -rf $W' EXIT
rsync -a --exclude .git --exclude build "$dir/" "$W/$name-$ver/"
(cd $W && dpkg-source -q -b "$name-$ver" >/dev/null)
mkdir -p $B/src/$name
rm -f $B/src/$name/*.dsc $B/src/$name/*.tar.*
mv $W/*.dsc $W/*.tar.* $B/src/$name/
echo "$name $ver: source in $B/src/$name"
rm -rf $B/locks/$name
grep -v -P "^$name\t" $B/logs/times.tsv > $B/logs/times.tsv.tmp && mv $B/logs/times.tsv.tmp $B/logs/times.tsv
$B/queue-one.sh $name
