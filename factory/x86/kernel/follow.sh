#!/bin/bash
# shellcheck disable=SC2086  # $B, $R, $K...: paths from host.sh, without spaces (/srv/build)
# follow.sh: Carbonian's x86 kernel follows Debian's.
#
# Debian's 6.12 (trixie, with trixie-security) built again with Debian's own config for that
# version plus Carbonian's fragment (config.carbonian: the console takes the screen only when there
# is text to show, so the boot never clears the firmware's picture; every module signed; BTF). Published to
# carbonian-x86 as linux-image-<release>-carbonian and linux-headers-<release>-carbonian, with the
# metapackage linux-image-carbonian pointing at the newest, so apt upgrade brings each new kernel.
#
# Run daily (Windows task "Carbonian kernel follow" on WSL, carbonian-kernel-follow.timer on a
# native host); does nothing when Carbonian is already at Debian's version. --force rebuilds the
# current one. Log: /srv/build/logs/kernel-follow.log. The build disk and the NAS come from the
# host configuration (factory/host.sh).
set -euo pipefail
HERE=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
# shellcheck source=../../host.sh
. "$HERE/../../host.sh"
B=$BUILD_ROOT; K=$B/kernel-x86; R=$B/carbonian/repo; L=$B/logs/kernel-follow.log
export GNUPGHOME=$B/carbonian/gnupg
mkdir -p $K; exec >> $L 2>&1
echo "=== $(date -Is) follow"
exec 9> $K/.lock; flock -n 9 || { echo "another run holds the lock"; exit 0; }

sudo apt-get update -q >/dev/null
src_ver=$(apt-cache policy linux-source-6.12 | awk '/Candidate:/ {print $2}')        # 6.12.113-1
deb_img=$(apt-cache depends linux-image-amd64 | awk '/Depends: linux-image-6/ {print $2; exit}')   # linux-image-6.12.113+deb13-amd64
ours=$(reprepro -b $R --list-format '${version}' list carbonian-x86 linux-image-carbonian | head -1)
want="${src_ver}carbonian1"
echo "debian: $src_ver ($deb_img); carbonian: ${ours:-none}"
# any carbonian revision of Debian's version is up to date (a --force made ...carbonian2: the daily run rebuilt
# ...carbonian1 after it, which the archive refused, from 01/11 to 02/11)
# a new config.carbonian is a rebuild too (release = push): its hash is kept with the last kernel built
cfg=$(sha256sum < $HERE/config.carbonian | cut -c1-16)
[ "$cfg" = "$(cat $K/config.sha 2>/dev/null)" ] || { [ -f $K/config.sha ] && echo "config.carbonian changed: rebuilding"; set -- --force; }
case "$ours" in "${src_ver}carbonian"*) [ "${1:-}" = --force ] || { echo "up to date ($ours)"; exit 0; } ;; esac
# --force on the same Debian version: the next carbonian revision, since the archive refuses a different
# package under a version it already has (a config change rebuilds 6.12.113-1carbonian1 as ...carbonian2)
case "$ours" in "${src_ver}carbonian"*) [ "${1:-}" = --force ] && want="${src_ver}carbonian$(( ${ours##*carbonian} + 1 ))" ;; esac

# the source and Debian's config for that very version
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q "linux-source-6.12=$src_ver" build-essential bc bison flex \
	libssl-dev libelf-dev dwarves rsync kmod cpio dpkg-dev debhelper >/dev/null
w=$(mktemp -d -p $K); cd $w
apt-get download -q "$deb_img" >/dev/null 2>&1 || apt-get download -q "${deb_img}-unsigned" >/dev/null
dpkg-deb --fsys-tarfile linux-image-*.deb | tar x --wildcards './boot/config-*'
tar xf /usr/src/linux-source-6.12.tar.xz; cd linux-source-6.12
cp ../boot/config-* .config
scripts/kconfig/merge_config.sh -m .config $HERE/config.carbonian >/dev/null
make olddefconfig >/dev/null
for o in FRAMEBUFFER_CONSOLE_DEFERRED_TAKEOVER DEBUG_INFO_BTF MODULE_SIG_ALL; do grep -q "^CONFIG_$o=y" .config || { echo "config: $o did not take"; exit 1; }; done
grep -q "^CONFIG_PCMCIA=" .config && { echo "config: PCMCIA is still on"; exit 1; }
kv=$(make -s kernelversion); rel="$kv-carbonian"
echo "building $rel ($want)"
make -j"$(nproc)" bindeb-pkg LOCALVERSION=-carbonian KDEB_PKGVERSION="$want" INSTALL_MOD_STRIP=1 >/dev/null 2>$K/make.err || { tail -30 $K/make.err; exit 1; }
cd $w
img=$(ls linux-image-${rel}_*.deb); hdr=$(ls linux-headers-${rel}_*.deb)

# the metapackage: the newest Carbonian kernel and its headers (DKMS modules, the NVIDIA driver)
m=$w/meta; mkdir -p $m/DEBIAN
cat > $m/DEBIAN/control <<EOF
Package: linux-image-carbonian
Version: $want
Architecture: amd64
Maintainer: Carbonian Build <carbonian@localhost>
Depends: linux-image-$rel (= $want), linux-headers-$rel (= $want)
Provides: linux-headers-carbonian
Section: kernel
Priority: optional
Description: Carbonian's kernel for x86-64 (the newest)
 Debian's 6.12 with Debian's own configuration, built again so the console takes the screen only
 when there is text to show: the boot never clears the firmware's picture, and the splash takes it
 over without a flash. This package always depends on the newest one.
EOF
dpkg-deb --root-owner-group --build $m linux-image-carbonian_${want}_amd64.deb >/dev/null

for d in "$img" "$hdr" linux-image-carbonian_${want}_amd64.deb; do reprepro -b $R includedeb carbonian-x86 "$d"; done
# reprepro only warns when it skips a version it already has above this one: that is a failure here
got=$(reprepro -b $R --list-format '${version}' list carbonian-x86 linux-image-carbonian | head -1)
[ "$got" = "$want" ] || { echo "FAILED: the archive kept linux-image-carbonian $got, not $want"; exit 1; }
echo "$cfg" > $K/config.sha
rsync -a --delete $R/dists $R/pool "$NAS_HOST:$NAS_DIR/"
mv "$img" "$hdr" linux-image-carbonian_${want}_amd64.deb $K/ && cd $K && rm -rf "$w"
reprepro -b $R list carbonian-x86 linux-image-carbonian
echo "=== $(date -Is) published $rel"
