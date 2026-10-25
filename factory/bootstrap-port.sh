#!/bin/bash
# factory/bootstrap-port.sh <port>: the first packages of a debian-based port (factory/ports.conf),
# in the order the x86 side needed (factory/x86/wlroots-0.20/README.md). Each step's packages go into
# the archive before the next step builds against it (127.0.0.1:8089). Run in WSL, in the background
# (emulated through qemu-user: hours). Log: /srv/build/logs/<port>-bootstrap.log. Re-running it
# skips what the suite already has.
#   1. the distribution carbonian-<port> (the arm64 stanza, same key) and the chroot tarball: the
#      port's chroot recipe, mmdebstrap --variant=buildd of Debian trixie for its architecture
#   2. from trixie-backports, as they are: libxkbcommon (every binary) and wayland-protocols
#   3. pixman, libdrm, wayland (the ~carbonian13+1 backports from sid in /srv/build/src and
#      src-arm64), then wlroots (the factory's newest ~carbonian13 source) and foot (+obsian1)
#   4. the native sources: carbonian-shell, -notify, -tray, -gears, -devtools
#   5. branding: branding/publish-port.sh <port>
# While it runs, $S/bootstrap-<port> tells sync.sh to leave the port alone; it is removed only when
# every step passed (a failure leaves it, with the step, and the sync keeps skipping the port).
# Builds go through factory/build.sh; every write to the archive takes the sync's lock.
set -uo pipefail
F=$(dirname "$(readlink -f "$0")"); . "$F/host.sh"; . "$F/ports.sh"
PORT=${1:?usage: bootstrap-port.sh <port>}
pv=$(port_vars $PORT) || { echo "no port $PORT in $PORTS_CONF" >&2; exit 2; }; eval "$pv"
[ "$P_BASE" = debian ] && [ "$P_BUILD" = sbuild ] || { echo "$PORT: only debian/sbuild ports bootstrap here" >&2; exit 2; }
B=$BUILD_ROOT; R=$B/carbonian/repo; S=$B/sync; export GNUPGHOME=$B/carbonian/gnupg
A=$P_ARCH; SU=$P_SUITE; W=$B/work-$PORT; SRC=$B/src-$PORT; mkdir -p $W $SRC
L=$B/logs/$PORT-bootstrap.log
say() { echo "$(date +%H:%M) $*" | tee -a $L; }
mark() { echo "$*" > $S/bootstrap-$PORT; }
die() { say "FAIL $*"; mark "failed: $*"; exit 1; }
locked() { flock $S/.lock "$@"; }   # waits for a running sync, which skips its run meanwhile
inc() { for d in "$@"; do locked reprepro -b $R includedeb $SU "$d" 2>&1 | grep -vE "Exporting|component guessed" || true; done; }
have() { [ -n "$(reprepro -b $R --list-format '${version}\n' list $SU "$1" 2>/dev/null | head -1)" ]; }
mark "running (pid $$, since $(date -Is))"
say "bootstrap of $PORT ($SU, $A)"

# 1
if ! grep -qx "Codename: $SU" $R/conf/distributions; then
	locked sh -c "cat >> $R/conf/distributions" <<E

Origin: Carbonian
Label: Carbonian
Codename: $SU
Suite: $SU
Version: 13
Architectures: $A source
Components: main
Description: Carbonian for $A - the Carbonian layer over Debian trixie $A
SignWith: $(awk '/^Codename: carbonian-arm64$/{f=1} f&&/^SignWith:/{print $2; exit}' $R/conf/distributions)
E
	locked reprepro -b $R export $SU && say "distribution $SU made" || die "reprepro export $SU"
fi
T=~/.cache/sbuild/$P_CHROOT
if [ ! -s $T ]; then
	say "chroot tarball (mmdebstrap, $A)"
	mmdebstrap --variant=buildd --arch=$A --include=ca-certificates trixie $T.new.tar http://deb.debian.org/debian >> $L 2>&1 \
		&& mv $T.new.tar $T || die "mmdebstrap"
fi

# 2
fetch_bin() {   # fetch_bin SUITE PACKAGE...: the $A (or all) .debs of a Debian suite's packages
	local suite=$1; shift; local idx=$SRC/Packages-$suite
	[ -s $idx ] || curl -fsSL http://deb.debian.org/debian/dists/$suite/main/binary-$A/Packages.xz | xz -d > $idx
	for p in "$@"; do
		f=$(awk -v p="$p" '$1=="Package:"{x=($2==p)} x&&$1=="Filename:"{print $2; exit}' $idx)
		[ -n "$f" ] || { say "not in $suite: $p"; continue; }
		curl -fsSL -o $SRC/$(basename $f) http://deb.debian.org/debian/$f && echo $SRC/$(basename $f)
	done
}
if ! have libxkbcommon0; then
	say "trixie-backports: libxkbcommon (all of it), wayland-protocols"
	inc $(fetch_bin trixie-backports libxkbcommon0 libxkbcommon-dev libxkbcommon-tools libxkbcommon-x11-0 libxkbcommon-x11-dev libxkbregistry0 libxkbregistry-dev wayland-protocols)
fi

build() {   # build DSC: the port's build, then into the archive (binaries and source)
	local dsc=$1 n=$(basename $1 .dsc)
	say "build $n ..."
	if "$F/build.sh" $PORT $dsc >> $L 2>&1; then
		locked "$F/build.sh" --publish $PORT $dsc >> $L 2>&1 || die "publish $n"
		locked reprepro -b $R includedsc $SU $dsc >/dev/null 2>&1 || true
		say "  OK $n"
	else die "build $n (logs/sbuild-$PORT/$n.log)"; fi
}
take() {   # take DIR GLOB...: copy a staged source's files into $SRC
	local d=$1; shift
	for g in "$@"; do cp $d/$g $SRC/ 2>/dev/null || cp $d/old/$g $SRC/ 2>/dev/null || true; done
}

# 3
have libpixman-1-0 || { take $B/src/pixman 'pixman_0.46.4-1~carbonian13+1.*' pixman_0.46.4.orig.tar.gz; build $SRC/pixman_0.46.4-1~carbonian13+1.dsc; }
# libdrm: the arm64 bootstrap's backport of sid's source (src-arm64); its libdrm-common (arch-all)
# is the pool's file, which build.sh --publish takes
have libdrm2 || { take $B/src-arm64 'libdrm_2.4.134-3~carbonian13+1.*' 'libdrm_2.4.134.orig.tar.xz*'; build $SRC/libdrm_2.4.134-3~carbonian13+1.dsc; }
have libwayland-client0 || { take $B/src/wayland 'wayland_1.26.0-1~carbonian13+1.*' 'wayland_1.26.0.orig.tar.xz*'; build $SRC/wayland_1.26.0-1~carbonian13+1.dsc; }
if ! have libwlroots-0.20; then
	w=$(ls $B/src/wlroots/wlroots_0.20.2-1~carbonian13+*.dsc | sort -V | tail -1)
	take $(dirname $w) "$(basename $w .dsc).*" wlroots_0.20.2.orig.tar.bz2
	build $SRC/$(basename $w)
fi
have foot || { take $B/src/foot 'foot_1.21.0-2+obsian1.*' foot_1.21.0.orig.tar.gz; build $SRC/foot_1.21.0-2+obsian1.dsc; }   # ligatures (packaging/patches/foot)

# 4
for rd in shell/shell shell/notify shell/tray shell/gears carbonian/devtools; do
	repo=${rd%%/*}; dir=${rd#*/}; c=$CARBONIAN_SRC/$repo/$dir/debian/changelog
	s=$(dpkg-parsechangelog -l $c -S Source); v=$(dpkg-parsechangelog -l $c -S Version)
	[ "$(reprepro -b $R --list-format '${version}\n' list $SU $s | head -1)" = "$v" ] && continue
	t=$(mktemp -d); git -C "$CARBONIAN_SRC/$repo" archive HEAD $dir | tar x -C $t
	(cd $t/$dir && dpkg-source -b . >/dev/null 2>&1) && cp $t/${s}_$v.dsc $t/${s}_$v.tar.* $SRC/ || die "dpkg-source $s"
	rm -rf $t
	build $SRC/${s}_$v.dsc
done

# 5
say "branding"
locked sh "$(dirname "$F")/branding/publish-port.sh" $PORT >> $L 2>&1 && say "  OK branding" || die "branding"
locked rsync -a --delete $R/dists $R/pool $R/carbonian.asc $R/carbonian.gpg "$NAS_HOST:$NAS_DIR/" && say "synced to the NAS"
say "packages in $SU: $(reprepro -b $R list $SU | grep -c .)"
rm -f $S/bootstrap-$PORT
say DONE
