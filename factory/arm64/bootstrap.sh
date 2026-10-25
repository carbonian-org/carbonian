#!/bin/bash
# factory/arm64/bootstrap.sh: the first carbonian-arm64, by hand, in the order the x86 side needed
# (factory/x86/wlroots-0.20/README.md). Each step's packages go into the archive before the next
# step builds against it (127.0.0.1:8089). Run in WSL; long (emulated through qemu-user).
#   1. the distribution carbonian-arm64 and the trixie arm64 chroot tarball
#   2. from trixie-backports, as they are: libxkbcommon 1.13.1 (every binary) and wayland-protocols
#   3. pixman, libdrm, wayland (~carbonian13+1 backports from sid), then wlroots (the factory's source)
#   4. the native sources: carbonian-shell, -notify, -tray, -gears, -devtools
#   5. branding: the arch-all packages (as on x86), greet and splash compiled for arm64, the metapackage
set -uo pipefail
B=/srv/build; R=$B/carbonian/repo; export GNUPGHOME=$B/carbonian/gnupg
W=$B/work-arm64; mkdir -p $W $B/src-arm64; S=$B/src-arm64
L=$B/logs/arm64-bootstrap.log
say() { echo "$(date +%H:%M) $*" | tee -a $L; }
inc() { for d in "$@"; do reprepro -b $R includedeb carbonian-arm64 "$d" 2>&1 | grep -vE "Exporting|component guessed" || true; done; }
have() { [ -n "$(reprepro -b $R --list-format '${version}\n' list carbonian-arm64 "$1" | head -1)" ]; }

# 1
if ! grep -q "^Codename: carbonian-arm64" $R/conf/distributions; then
	cat >> $R/conf/distributions <<'E'

Origin: Carbonian
Label: Carbonian
Codename: carbonian-arm64
Suite: carbonian-arm64
Version: 13
Architectures: arm64 source
Components: main
Description: Carbonian for arm64 - the Carbonian layer over Debian trixie arm64 (ARM notebooks and mini PCs)
SignWith: A5119AE1523683EB51CD68DC5A07FDF09908A748
E
	reprepro -b $R export carbonian-arm64 && say "distribution carbonian-arm64 made"
fi
T=~/.cache/sbuild/trixie-arm64.tar
if [ ! -s $T ]; then
	say "chroot tarball (mmdebstrap, arm64)"
	mmdebstrap --variant=buildd --arch=arm64 --include=ca-certificates trixie $T http://deb.debian.org/debian >> $L 2>&1 || { say "FAIL mmdebstrap"; exit 1; }
fi

# 2
fetch_bin() {   # fetch_bin SUITE PACKAGE...: the arm64 (or all) .debs of a Debian suite's packages
	local suite=$1; shift; local idx=$S/Packages-$suite
	[ -s $idx ] || curl -fsSL http://deb.debian.org/debian/dists/$suite/main/binary-arm64/Packages.xz | xz -d > $idx
	for p in "$@"; do
		f=$(awk -v p="$p" '$1=="Package:"{x=($2==p)} x&&$1=="Filename:"{print $2; exit}' $idx)
		[ -n "$f" ] || { say "not in $suite: $p"; continue; }
		curl -fsSL -o $S/$(basename $f) http://deb.debian.org/debian/$f && echo $S/$(basename $f)
	done
}
if ! have libxkbcommon0; then
	say "trixie-backports: libxkbcommon 1.13.1 (all of it), wayland-protocols"
	inc $(fetch_bin trixie-backports libxkbcommon0 libxkbcommon-dev libxkbcommon-tools libxkbcommon-x11-0 libxkbcommon-x11-dev libxkbregistry0 libxkbregistry-dev wayland-protocols)
fi

build() {   # build DSC: arm64 build, then into the archive
	local dsc=$1 n=$(basename $1 .dsc)
	say "build $n ..."
	if $B/build-arm64.sh $dsc >> $L 2>&1; then
		v=$(awk '/^Version:/{print $2; exit}' $dsc)
		inc $(ls $W/*_${v#*:}_arm64.deb 2>/dev/null | grep -v dbgsym)
		reprepro -b $R includedsc carbonian-arm64 $dsc >/dev/null 2>&1 || true
		say "  OK $n"
	else say "  FAIL $n (logs/sbuild-arm64/$n.log)"; exit 1; fi
}
backport() {   # backport PKG VERSION: sid's source as VERSION~carbonian13+1
	local p=$1 v=$2 pool=$(echo $1 | cut -c1); [ "${p#lib}" != "$p" ] && pool=$(echo $p | cut -c1-4)
	local base=https://deb.debian.org/debian/pool/main/$pool/$p d=$S/bp-$p
	[ -s $S/${p}_$v~carbonian13+1.dsc ] && { echo $S/${p}_$v~carbonian13+1.dsc; return; }
	rm -rf $d; mkdir -p $d; cd $d
	curl -fsSLO $base/${p}_$v.dsc || return 1
	for f in $(awk '/^Files:/{f=1;next} f&&/^ /{print $3} f&&!/^ /{f=0}' ${p}_$v.dsc); do curl -fsSLO $base/$f; done
	dpkg-source -x -q ${p}_$v.dsc src </dev/null >/dev/null
	# the changelog entry by hand: devscripts (dch) is not in the factory
	cd src && { printf '%s (%s) carbonian; urgency=medium\n\n  * Rebuilt for trixie (carbonian-arm64): wlroots 0.20 needs it.\n\n -- Carbonian Build <carbonian@localhost>  %s\n\n' "$p" "$v~carbonian13+1" "$(date -R)"; cat debian/changelog; } > ../cl && mv ../cl debian/changelog
	cd .. && dpkg-source -b src </dev/null >/dev/null 2>&1
	cp ${p}_$v~carbonian13+1.dsc ${p}_$v~carbonian13+1.debian.tar.* ${p}_${v%-*}.orig.tar.* $S/ 2>/dev/null
	cp ${p}_$v~carbonian13+1.diff.gz $S/ 2>/dev/null || true
	cd $S; echo $S/${p}_$v~carbonian13+1.dsc
}

# 3
have libpixman-1-0 || { cp $B/src/pixman/pixman_0.46.4-1~carbonian13+1.* $B/src/pixman/pixman_0.46.4.orig.tar.gz $S/; build $S/pixman_0.46.4-1~carbonian13+1.dsc; }
have libdrm2 || build $(backport libdrm 2.4.134-3)
have libwayland-client0 || { cp $B/src/wayland/wayland_1.26.0-1~carbonian13+1.* $B/src/wayland/wayland_1.26.0.orig.tar.xz* $S/; build $S/wayland_1.26.0-1~carbonian13+1.dsc; }
if ! have libwlroots-0.20; then
	w=$(ls $B/src/wlroots/wlroots_0.20.2-1~carbonian13+*.dsc | sort -V | tail -1)
	cp $(dirname $w)/$(basename $w .dsc).* $S/; cp $B/src/wlroots/wlroots_0.20.2.orig.tar.bz2 $S/ 2>/dev/null || cp $B/src/wlroots/old/wlroots_0.20.2.orig.tar.bz2 $S/
	build $S/$(basename $w)
fi

have foot || { cp /srv/build/src/foot/foot_1.21.0-2+obsian1.* /srv/build/src/foot/foot_1.21.0.orig.tar.gz $S/; build $S/foot_1.21.0-2+obsian1.dsc; }   # ligatures (packaging/patches/foot)

# 4
for rd in shell/shell shell/notify shell/tray shell/gears carbonian/devtools; do
	repo=${rd%%/*}; dir=${rd#*/}; c=~/src/$repo/$dir/debian/changelog
	s=$(dpkg-parsechangelog -l $c -S Source); v=$(dpkg-parsechangelog -l $c -S Version)
	[ "$(reprepro -b $R --list-format '${version}\n' list carbonian-arm64 $s | head -1)" = "$v" ] && continue
	t=$(mktemp -d); git -C ~/src/$repo archive HEAD $dir | tar x -C $t
	(cd $t/$dir && dpkg-source -b . >/dev/null 2>&1) && cp $t/${s}_$v.dsc $t/${s}_$v.tar.* $S/ && build $S/${s}_$v.dsc
	rm -rf $t
done

# 5
say "branding"
sh ~/src/carbonian/branding/build-arm64.sh >> $L 2>&1 && say "  OK branding" || { say "  FAIL branding"; exit 1; }
rsync -a --delete $R/dists $R/pool $R/carbonian.asc $R/carbonian.gpg carbonian-nas:carbonian/www/carbonian/ && say "synced to the NAS"
reprepro -b $R list carbonian-arm64 | grep -c . | sed 's/^/packages in carbonian-arm64: /' | tee -a $L
say DONE
