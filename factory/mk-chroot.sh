#!/bin/bash
# shellcheck disable=SC2086  # $B, $R, $K...: paths from host.sh, without spaces (/srv/build)
# factory/mk-chroot.sh: the recipes for the factory's chroots, one per name (H5). Each makes its
# result under a temporary name and moves it into place at the end, so a running build never sees
# half a tarball; an existing result is kept unless --force.
#
#   mk-chroot.sh raspbian      /srv/build/chroots/raspbian-trixie-armhf.tar: plain Raspbian trixie
#                              armhf (mmdebstrap, buildd variant). Raspbian's key has a SHA-1 binding
#                              that trixie's sqv refuses: the policy raspbian-sequoia.config allows
#                              it for this command only (docs/decisions.md).
#   mk-chroot.sh tools         /srv/build/chroots/tools: that tarball unpacked, plus deb-src. Not for
#                              building: apt-get source, apt-cache and the build-dep resolution of
#                              queue-one.sh, sync.sh, mirror-add-bd.sh, closure.sh, import-all.sh.
#   mk-chroot.sh xgcc          /srv/build/xgcc: the native x86-64 armhf cross gcc bundle (mk-xgcc.sh)
#   mk-chroot.sh mirror        /srv/build/mirror: the build-dependency closure of every source of the
#                              base (manifests/all-sources.txt), through mirror-add-bd.sh; served on
#                              127.0.0.1:8088 by build-mirror.service
#   mk-chroot.sh baked         /srv/build/chroots/raspbian-trixie-armhf-baked.tar (mk-baked.sh: the
#                              mirror only, common build-deps in, Cortex-A7 flags, xgcc), and the
#                              link ~/.cache/sbuild/trixie-armhf.tar to it (what sbuild uses)
#   mk-chroot.sh debian ARCH   ~/.cache/sbuild/trixie-ARCH.tar: plain Debian trixie for sbuild
#                              (amd64, arm64, riscv64: build-amd64.sh and the ports)
#   mk-chroot.sh armhf         raspbian, tools, xgcc, mirror, baked in that order
#
# Order on a new factory: armhf needs build-mirror.service running (rebuild.sh does it all).
set -euo pipefail
F=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
# shellcheck source=host.sh
. "$F/host.sh"   # BUILD_ROOT (/srv/build; mk-xgcc.sh, mk-baked.sh and mirror-add-bd.sh still say /srv/build)
B=$BUILD_ROOT; C=$B/chroots; CACHE=$HOME/.cache/sbuild
RASPBIAN="deb http://raspbian.raspberrypi.com/raspbian/ trixie main contrib non-free rpi"
force=0; args=()
for a in "$@"; do case $a in --force) force=1 ;; *) args+=("$a") ;; esac; done
set -- "${args[@]}"
say() { echo "mk-chroot: $*"; }
have() { [ $force = 0 ] && [ -e "$1" ] && { say "$1 exists (--force to make it again)"; return 0; }; return 1; }

raspbian() {
	local out=$C/raspbian-trixie-armhf.tar
	have $out && return 0
	mkdir -p $C $B/tmp
	say "mmdebstrap Raspbian trixie armhf -> $out"
	TMPDIR=$B/tmp SEQUOIA_CRYPTO_POLICY=$F/raspbian-sequoia.config \
	mmdebstrap --variant=buildd --arch=armhf \
		--include=ca-certificates,ccache,devscripts,distcc,eatmydata,fakeroot \
		--keyring=$F/keys/raspbian-archive-keyring.gpg \
		trixie ${out%.tar}.new.tar "$RASPBIAN"
	mv ${out%.tar}.new.tar $out
}

tools() {
	local t=$C/tools
	[ $force = 0 ] && sudo test -x $t/usr/bin/apt-get && { say "$t exists (--force to make it again)"; return 0; }
	[ -s $C/raspbian-trixie-armhf.tar ] || raspbian
	for m in src mirror carbonian-repo; do mountpoint -q $t/$m 2>/dev/null && { say "$t/$m is mounted: not touching a chroot in use"; return 1; }; done
	say "unpacking the tools chroot -> $t"
	sudo rm -rf $t.new; sudo mkdir -p $t.new
	sudo tar -C $t.new -xf $C/raspbian-trixie-armhf.tar
	echo "${RASPBIAN/deb /deb-src }" | sudo tee $t.new/etc/apt/sources.list.d/src.list >/dev/null
	sudo mkdir -p $t.new/src $t.new/mirror $t.new/carbonian-repo
	sudo cp -L /etc/resolv.conf $t.new/etc/resolv.conf
	sudo chroot $t.new apt-get -q update >/dev/null
	sudo rm -rf $t; sudo mv $t.new $t
}

xgcc() {
	have $B/xgcc && return 0
	mkdir -p $B/logs
	say "native cross gcc bundle -> $B/xgcc (log logs/xgcc-bundle.log)"
	"$F/mk-xgcc.sh"
	grep -q DONE $B/logs/xgcc-bundle.log
}

mirror() {
	if [ $force = 0 ] && [ -s $B/mirror/Packages ]; then say "$B/mirror has $(grep -c '^Package:' $B/mirror/Packages) entries (mirror-add-bd.sh adds more per build)"; return 0; fi
	mkdir -p $B/mirror
	say "build-deps of the base's sources into $B/mirror (long: about 2 GB)"
	local srcs; mapfile -t srcs < "$F/../manifests/all-sources.txt"
	"$F/mirror-add-bd.sh" "${srcs[@]}"
}

baked() {
	local out=$C/raspbian-trixie-armhf-baked.tar
	if ! have $out; then
		curl -fsS --max-time 5 http://127.0.0.1:8088/Packages >/dev/null || { say "the mirror is not served on 127.0.0.1:8088 (build-mirror.service)"; return 1; }
		[ -d $B/xgcc ] || xgcc
		mkdir -p $B/deps
		[ -s $B/deps/freq.txt ] || cp "$F/../manifests/freq.txt" $B/deps/freq.txt
		[ -s $B/all-sources.txt ] || cp "$F/../manifests/all-sources.txt" $B/all-sources.txt
		say "baking -> $out (log logs/baked.log)"
		"$F/mk-baked.sh"
		grep -q DONE $B/logs/baked.log
	fi
	mkdir -p $CACHE
	[ "$(readlink $CACHE/trixie-armhf.tar 2>/dev/null)" = "$out" ] || ln -sfn $out $CACHE/trixie-armhf.tar
}

debian() {
	local a=${1:?usage: mk-chroot.sh debian ARCH}; local out=$CACHE/trixie-$a.tar
	have $out && return 0
	mkdir -p $CACHE $B/tmp
	say "mmdebstrap Debian trixie $a -> $out"
	TMPDIR=$B/tmp mmdebstrap --variant=buildd --arch=$a --include=ca-certificates \
		trixie $CACHE/trixie-$a.new.tar http://deb.debian.org/debian
	mv $CACHE/trixie-$a.new.tar $out
}

case ${1:-} in
	raspbian|tools|xgcc|mirror|baked) $1 ;;
	debian) debian "${2:-}" ;;
	armhf) raspbian; tools; xgcc; mirror; baked ;;
	*) sed -n '3,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 2 ;;
esac
