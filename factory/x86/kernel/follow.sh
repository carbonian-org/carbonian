#!/bin/bash
# shellcheck disable=SC2086  # $B, $R, $K...: paths from host.sh, without spaces (/srv/build)
# follow.sh: Carbonian's x86 kernel follows kernel.org's newest stable (the user, 02/11; before, Debian's 6.12).
#
# kernel.org's latest_stable (releases.json; 7.3.x on 02/11, and the next series by itself when it is out; KERNEL_VERSION=
# pins one), its tarball checked against kernel.org's sha256sums, configured from Debian's own config of trixie's
# newest kernel (every driver Debian builds) brought to the new version by olddefconfig, plus Carbonian's fragment
# (config.carbonian: the console takes the screen only when there is text to show, so the boot never clears the
# firmware's picture; every module signed; BTF; no PCMCIA). Published to carbonian-x86 as
# linux-image-<version>-carbonian and linux-headers-<version>-carbonian (<version>-1carbonian<N>), with the
# metapackage linux-image-carbonian pointing at the newest, so apt upgrade brings each new kernel; beside them its source
# (source-deb.sh: linux-source-<version>-carbonian, the tarball and the exact .config, to build a kernel of one's own).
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
# the version: kernel.org's newest stable
V=${KERNEL_VERSION:-$(curl -fsS https://www.kernel.org/releases.json | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["latest_stable"]["version"])')}
case $V in [0-9]*.[0-9]*) ;; *) echo "FAILED: no kernel.org version ($V)"; exit 1 ;; esac
src_ver="$V-1"                                                                              # 7.3.1-1
deb_img=$(apt-cache depends linux-image-amd64 | awk '/Depends: linux-image-[0-9]/ {print $2; exit}')   # Debian's config comes from it
ours=$(reprepro -b $R --list-format '${version}' list carbonian-x86 linux-image-carbonian | head -1)
want="${src_ver}carbonian1"
echo "kernel.org: $V; config from $deb_img; carbonian: ${ours:-none}"
# any carbonian revision of Debian's version is up to date (a --force made ...carbonian2: the daily run rebuilt
# ...carbonian1 after it, which the archive refused, from 01/11 to 02/11)
# a new config.carbonian is a rebuild too (release = push): its hash is kept with the last kernel built
# PACKAGING: raise it when the packages change without config.carbonian (their scripts below): a rebuild too
PACKAGING=2   # 2: the headers package runs /etc/kernel/header_postinst.d (DKMS) and the image recommends it, 04/11
cfg=$( (cat $HERE/config.carbonian; echo "packaging $PACKAGING") | sha256sum | cut -c1-16)
[ "$cfg" = "$(cat $K/config.sha 2>/dev/null)" ] || { [ -f $K/config.sha ] && echo "config.carbonian changed: rebuilding"; set -- --force; }
case "$ours" in "${src_ver}carbonian"*) [ "${1:-}" = --force ] || { echo "up to date ($ours)"; exit 0; } ;; esac
# --force on the same Debian version: the next carbonian revision, since the archive refuses a different
# package under a version it already has (a config change rebuilds 6.12.113-1carbonian1 as ...carbonian2)
case "$ours" in "${src_ver}carbonian"*) [ "${1:-}" = --force ] && want="${src_ver}carbonian$(( ${ours##*carbonian} + 1 ))" ;; esac

# the source (kernel.org's tarball, kept in $K/src, checked against kernel.org's sha256sums over https) and Debian's config
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q build-essential bc bison flex libssl-dev libelf-dev libdw-dev \
	dwarves rsync kmod cpio dpkg-dev debhelper python3 curl xz-utils >/dev/null
M=${V%%.*}; mkdir -p $K/src
if [ ! -f $K/src/linux-$V.tar.xz ]; then
	curl -fsSL -o $K/src/linux-$V.tar.xz.part https://cdn.kernel.org/pub/linux/kernel/v$M.x/linux-$V.tar.xz && mv $K/src/linux-$V.tar.xz.part $K/src/linux-$V.tar.xz
fi
curl -fsS https://cdn.kernel.org/pub/linux/kernel/v$M.x/sha256sums.asc | grep " linux-$V.tar.xz\$" | (cd $K/src && sha256sum -c --quiet -) ||
	{ echo "FAILED: linux-$V.tar.xz does not match kernel.org's sha256sums"; rm -f $K/src/linux-$V.tar.xz; exit 1; }
w=$(mktemp -d -p $K); cd $w
apt-get download -q "$deb_img" >/dev/null 2>&1 || apt-get download -q "${deb_img}-unsigned" >/dev/null
dpkg-deb --fsys-tarfile linux-image-*.deb | tar x --wildcards './boot/config-*'
tar xf $K/src/linux-$V.tar.xz; cd linux-$V
cp ../boot/config-* .config
scripts/kconfig/merge_config.sh -m .config $HERE/config.carbonian >/dev/null
make olddefconfig >/dev/null 2>$K/olddefconfig.err
# Debian's config is of an older series: a value the new Kconfig refuses ("symbol value 'm' invalid for HYPERV",
# a tristate made bool) is dropped to n without an error, and with it every driver that depends on it. Each one
# must be settled in config.carbonian; these are known harmless (selected again by what needs them, or a bool
# that became an int)
bad=$(grep "invalid for" $K/olddefconfig.err | grep -v -E "invalid for (NETFILTER_NETLINK|FB_BACKLIGHT|CRYPTO_LIB_[A-Z0-9_]+|BOOTPARAM_[A-Z_]+_PANIC)\$" || true)
[ -z "$bad" ] || { echo "config: olddefconfig dropped values (settle them in config.carbonian):"; echo "$bad"; exit 1; }
for o in FRAMEBUFFER_CONSOLE_DEFERRED_TAKEOVER DEBUG_INFO_BTF MODULE_SIG_ALL; do grep -q "^CONFIG_$o=y" .config || { echo "config: $o did not take"; exit 1; }; done
grep -q "^CONFIG_PCMCIA=" .config && { echo "config: PCMCIA is still on"; exit 1; }
grep -qx 'CONFIG_ANDROID_BINDER_DEVICES=""' .config || { echo "config: binder would make devices at boot"; exit 1; }
for o in HYPERV ANDROID_BINDER_IPC ANDROID_BINDERFS IMA_ARCH_POLICY MODULE_SIG SCHED_CLASS_EXT BPF_JIT; do grep -q "^CONFIG_$o=y" .config || { echo "config: $o is not y"; exit 1; }; done
kv=$(make -s kernelversion); rel="$kv-carbonian"
echo "building $rel ($want)"
make -j"$(nproc)" bindeb-pkg LOCALVERSION=-carbonian KDEB_PKGVERSION="$want" INSTALL_MOD_STRIP=1 >/dev/null 2>$K/make.err || { tail -30 $K/make.err; exit 1; }
cd $w
img=$(ls linux-image-${rel}_*.deb); hdr=$(ls linux-headers-${rel}_*.deb)
# the headers package runs /etc/kernel/header_postinst.d, as Debian's do: that is where DKMS builds its modules (the NVIDIA
# driver) when the headers come after the image. bindeb-pkg gives it no scripts, so a kernel installed before its headers
# booted without NVIDIA (PC Carbonian, 04/11)
hd=$(mktemp -d -p $w); dpkg-deb -R "$hdr" $hd
cat > $hd/DEBIAN/postinst <<EOS
#!/bin/sh
set -e
if [ "\$1" = configure ] && [ -d /etc/kernel/header_postinst.d ]; then
	DEB_MAINT_PARAMS="\$*" run-parts --report --exit-on-error --arg=$rel /etc/kernel/header_postinst.d
fi
exit 0
EOS
chmod 755 $hd/DEBIAN/postinst; dpkg-deb --root-owner-group -Zxz --build $hd "$hdr" >/dev/null; rm -rf $hd
# the image recommends its headers: installed alone (not through linux-image-carbonian, which depends on both) it still
# brings them, so DKMS has what it builds against
id=$(mktemp -d -p $w); dpkg-deb -R "$img" $id
sed -i "/^Depends:/a Recommends: linux-headers-$rel (= $want)" $id/DEBIAN/control
grep -q '^Recommends:' $id/DEBIAN/control || echo "Recommends: linux-headers-$rel (= $want)" >> $id/DEBIAN/control
dpkg-deb --root-owner-group -Zxz --build $id "$img" >/dev/null; rm -rf $id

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
 kernel.org's newest stable, configured from Debian's own configuration (every driver Debian builds)
 with Carbonian's changes: the console takes the screen only when there is text to show, so the boot
 never clears the firmware's picture and the splash takes it over without a flash. This package
 always depends on the newest one.
EOF
dpkg-deb --root-owner-group --build $m linux-image-carbonian_${want}_amd64.deb >/dev/null

# the source it was built from (kernel.org's tarball and the exact .config): linux-source-<release>, linux-source-carbonian
srcdebs=$("$HERE/source-deb.sh" "$w/$img" "$w")
for d in "$img" "$hdr" linux-image-carbonian_${want}_amd64.deb $srcdebs; do reprepro -b $R includedeb carbonian-x86 "$d"; done
# reprepro only warns when it skips a version it already has above this one: that is a failure here
got=$(reprepro -b $R --list-format '${version}' list carbonian-x86 linux-image-carbonian | head -1)
[ "$got" = "$want" ] || { echo "FAILED: the archive kept linux-image-carbonian $got, not $want"; exit 1; }
echo "$cfg" > $K/config.sha
rsync -a --delete $R/dists $R/pool "$NAS_HOST:$NAS_DIR/"
mv "$img" "$hdr" linux-image-carbonian_${want}_amd64.deb $srcdebs $K/ && cd $K && rm -rf "$w"
reprepro -b $R list carbonian-x86 linux-image-carbonian
echo "=== $(date -Is) published $rel"
