#!/bin/bash
# factory/build.sh: the one build entry point for every port of factory/ports.conf.
#   build.sh <port> <dsc>             build the source for that port
#   build.sh --publish <port> <dsc>   put what that build made into the port's suite
# The backend comes from the port's "build" field:
#   sbuild     sbuild here (unshare; foreign architectures run through qemu-user) in the port's
#              chroot tarball, with Carbonian's archive for the port (127.0.0.1:8089, its suite)
#              and trixie-backports for build-deps; --arch-all when the port's archall is yes.
#              The .debs land in /srv/build/work-<port>, the log in /srv/build/logs/sbuild-<port>/.
#              --publish includes the <version>_<arch>.debs (no dbgsym) and, for archall ports, the
#              <version>_all.debs: the pool's file when the archive already has one of that name
#              (another port published it first), else the one just built.
#              A patched source can override the port's archall: packaging patches/<source>/ARCHALL
#              (yes|no). "no" for a source whose arch-all half only makes documentation (r-base's
#              TeX manuals, matplotlib's Sphinx) and that no binary needs at the same version.
#   queue-one  the Pi's armhf factory: the dsc must already be staged in /srv/build/src/<source>/
#              (sync.sh's stage_src); its build-deps go into the local mirror (mirror-add-bd.sh),
#              then queue-one.sh (patches, binNMU +carbonian, emulated fallback). Log:
#              /srv/build/logs/<source>.log. --publish runs publish.sh (every finished armhf build
#              goes in) and replaces a binary still at the pre-rename +obsian version.
# Exit status: 0 on success. --publish prints one line per binary it replaced ("replaced ...").
set -euo pipefail
F=$(dirname "$(readlink -f "$0")"); . "$F/host.sh"; . "$F/ports.sh"
B=$BUILD_ROOT; R=$B/carbonian/repo; export GNUPGHOME=$B/carbonian/gnupg
die() { echo "build.sh: $*" >&2; exit 2; }
pub=0; [ "${1:-}" = --publish ] && { pub=1; shift; }
[ $# = 2 ] || die "usage: build.sh [--publish] <port> <dsc>   (ports: $(ports | tr '\n' ' '))"
pv=$(port_vars "$1") || die "no port $1 in $PORTS_CONF"; eval "$pv"
dsc=$(readlink -f "$2"); [ -f "$dsc" ] || die "no such dsc: $2"
s=$(awk '/^Source:/{print $2; exit}' "$dsc"); v=$(awk '/^Version:/{print $2; exit}' "$dsc"); uv=${v#*:}
case $v in *+carbonian*)   # a patched source (apply-patches.sh): its ARCHALL wins over the port's
	aao=$(cat "$CARBONIAN_SRC/packaging/patches/$s/ARCHALL" 2>/dev/null || true)
	case $aao in yes|no) P_ARCHALL=$aao ;; esac ;;
esac
listv() { reprepro -b $R --list-format '${version}\n' list "$1" "$2" | head -1; }
# The source next to the binaries. Another port may have put a source of the same name in the pool
# (the pi2 sync, or a dpkg-source run whose tarball differs only in its compression bytes): that one
# is taken, since reprepro refuses a second file of the same name with other contents. A .dsc has
# no Priority (and often no Section), which reprepro needs, so both are given here.
include_source() {
	[ "$(reprepro -b $R --list-format '${version}\n' listfilter "$P_SUITE" "\$Source (== $s), \$Architecture (== source)" | head -1)" = "$v" ] && return 0
	local d pooled sect
	pooled=$(find $R/pool -name "$(basename "$dsc")" | head -1); d=${pooled:-$dsc}
	sect=$(awk '/^Section:/{print $2; exit}' "$d"); sect=${sect:-misc}
	reprepro -b $R -S "$sect" -P optional includedsc "$P_SUITE" "$d" || echo "build.sh: the source $s $v did not go into $P_SUITE" >&2
}

case $P_BUILD in
sbuild)
	out=$B/work-$P_NAME
	if [ $pub = 1 ]; then
		n=0
		for d in $(ls $out/*_"$uv"_$P_ARCH.deb 2>/dev/null | grep -v dbgsym); do
			reprepro -b $R includedeb $P_SUITE "$d"; n=$((n + 1))
		done
		if [ "$P_ARCHALL" = yes ]; then
			for d in $(ls $out/*_"$uv"_all.deb 2>/dev/null | grep -v dbgsym); do
				p=$(dpkg-deb -f "$d" Package)
				[ "$(listv $P_SUITE $p)" = "$v" ] && continue
				pooled=$(find $R/pool -name "$(basename "$d")" | head -1)
				reprepro -b $R includedeb $P_SUITE "${pooled:-$d}"; n=$((n + 1))
			done
		fi
		[ $n -gt 0 ] || die "nothing built for $s $v in $out"
		include_source
		exit 0
	fi
	mkdir -p $out $B/logs/sbuild-$P_NAME
	log=$B/logs/sbuild-$P_NAME/$(basename "$dsc" .dsc).log
	aa=--no-arch-all; [ "$P_ARCHALL" = yes ] && aa=--arch-all
	cd $out
	sbuild --no-run-lintian --nolog --arch=$P_ARCH --host=$P_ARCH --build=$P_ARCH -d trixie -c "${P_CHROOT%.tar}" \
		--build-dir=$out $aa --jobs="$(nproc)" \
		--extra-repository="deb [trusted=yes] http://127.0.0.1:8089 $P_SUITE main" \
		--extra-repository="deb http://deb.debian.org/debian trixie-backports main" \
		--build-dep-resolver=aptitude "$dsc" > "$log" 2>&1 || { tail -25 "$log"; exit 1; }
	grep -E "^Status:|^Version:" "$log" | head -2
	ls -t $out/*_$P_ARCH.deb 2>/dev/null | head -8 || true   # a listing only: ls may die of SIGPIPE when head stops (pipefail); not a failed build
	;;
queue-one)
	[ "$(dirname "$dsc")" = "$B/src/$s" ] || die "$P_NAME builds from $B/src/$s/: stage $dsc there first"
	if [ $pub = 1 ]; then
		# its last steps (website stats, the NAS rsync) may fail without the includes failing; the
		# sync rsyncs again at its end
		"$F/publish.sh" || echo "build.sh: publish.sh exited $? (logs/publish.log)" >&2
		# the rename: at the same Debian base +carbonian sorts below +obsian, and reprepro kept the
		# old binary; the new build takes its place (the Pi follows: pin 1001)
		for d in $(ls $B/work/*_"$uv"*_$P_ARCH.deb 2>/dev/null | grep -v dbgsym); do
			p=$(dpkg-deb -f "$d" Package)
			case "$(listv $P_SUITE $p)" in *+obsian*)
				reprepro -b $R remove $P_SUITE $p >/dev/null
				reprepro -b $R includedeb $P_SUITE "$d" >/dev/null && echo "replaced $p's +obsian build" ;;
			esac
		done
		exit 0
	fi
	"$F/mirror-add-bd.sh" "$dsc" >/dev/null 2>&1 || true
	"$F/queue-one.sh" "$s"
	;;
*) die "port $P_NAME: unknown build backend $P_BUILD" ;;
esac
