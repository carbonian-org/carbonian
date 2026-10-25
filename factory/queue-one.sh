#!/bin/bash
# Fetch source if needed, then build: native x86 gcc first, fully emulated fallback.
. "$(dirname "$(readlink -f "$0")")/host.sh"
p=$1; B=$BUILD_ROOT; T=$B/chroots/tools
mountpoint -q $T/src || { sudo mkdir -p $T/src && sudo mount --bind $B/src $T/src; }   # /src: our sources
mkdir $B/locks/$p 2>/dev/null || exit 0
mkdir -p $B/src/$p
ls $B/src/$p/*.dsc >/dev/null 2>&1 || sudo chroot $T sh -c "cd /src/$p && apt-get source --only-source --download-only -q $p" > $B/logs/fetch-$p.txt 2>&1
ls $B/src/$p/*.dsc >/dev/null 2>&1 || { echo -e "$p\tFETCH-FAIL\t0s\t$(date -Is)" >> $B/logs/times.tsv; exit 1; }
# Carbonian source patches (packaging: patches/<source>): rebuild the source as +carbonian1
[ -d $B/patches/$p ] && { $B/apply-patches.sh $p >> $B/logs/fetch-$p.txt 2>&1 || { echo -e "$p\tPATCH-FAIL\t0s\t$(date -Is)" >> $B/logs/times.tsv; exit 1; }; }
if grep -qx "$p" $B/emu-only.txt 2>/dev/null; then exec $B/build-one-emu.sh $p 4; fi
$B/build-one.sh $p 4 && exit 0
mv $B/logs/$p.log $B/logs/$p.native-fail.log
exec $B/build-one-emu.sh $p 4
