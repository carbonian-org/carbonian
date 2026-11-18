#!/bin/bash
# factory/sync.sh: the factory follows carbonian-org (pull model, nothing inbound).
#
# Every ~10 minutes (Windows task "Carbonian factory sync"): pull the five repositories in ~/src,
# then build and publish whatever is not in the archive yet, for every port of factory/ports.conf
# (pi2, x86, arm64, riscv64...; see README.md, "Ports"):
#   shell repo   carbonian-shell, -notify, -tray, -gears (and carbonian's devtools): the version in
#                debian/changelog, built with factory/build.sh <port> <dsc>
#   foot         carbonian-org/foot, Carbonian's fork of foot: a native source whose debian/ is at the
#                repository's root (1.21.0+carbonian<N>), built the same way
#   carbonian    branding (theme, splash, release, desktop..., and the Rust programs through
#                branding/rust-deb.sh: carbonian-sixel, skim), per port when the repository moved:
#                branding/build.sh for pi2 (it builds the arch-all packages), branding/publish-port.sh
#                <port> for the others; both skip what is published
#   packaging    patches/<source>/: <Debian version>+carbonian<REVISION>, patched by apply-patches.sh,
#                for the ports whose architecture patches/<source>/ARCHES names (default: armhf amd64)
#   monado       carbonian-org/monado at the commit packaging/build-monado.sh pins (its --source), for the
#                ports whose architecture packaging/monado/ARCHES names (amd64)
# Each phase builds port by port, in ports.conf order, so a slow emulated port comes after x86.
# A frozen port (ports.conf: frozen yes) is left alone: nothing compiled, no branding (its Rust
# programs would compile under qemu).
# A port being bootstrapped (factory/bootstrap-port.sh: $S/bootstrap-<port> exists), or whose suite
# is not made yet, is skipped whole, and a bootstrapping port's sbuilds do not hold the sync back.
# Before building, factory/doctor.sh checks the factory's health and raises an inbox entry for a
# check that keeps failing. A run with nothing new takes seconds. A failure is remembered with its
# version, per port, and not tried again until the version changes. Status: /srv/build/sync/status.txt,
# also published next to the archive (deb.carbonian.org/status.txt). Log: /srv/build/logs/sync.log
#
# SYNC_DRY_RUN=1 sync.sh: no pull, no lock, no doctor tracking, nothing built, staged, published or
# written under $S: it prints what this run would build, to stdout.
set -uo pipefail
F=$(dirname "$(readlink -f "$0")"); . "$F/host.sh"; . "$F/ports.sh"
C=$(dirname "$F")   # the carbonian repository these scripts come from ($CARBONIAN_SRC/carbonian when live)
B=$BUILD_ROOT; R=$B/carbonian/repo; S=$B/sync; mkdir -p $S
DRY=${SYNC_DRY_RUN:-0}
export GNUPGHOME=$B/carbonian/gnupg
if [ $DRY = 1 ]; then
	echo "=== dry run ($(date -Is)), ports from $PORTS_CONF"
else
	exec 9> $S/.lock; flock -n 9 || exit 0
	exec >> $B/logs/sync.log 2>&1
fi
mountpoint -q $B/chroots/tools/src || { [ $DRY = 1 ] || sudo mount --bind $B/src $B/chroots/tools/src; }
# the tools chroot resolves names with this host's resolver: its resolv.conf is a copy made by mk-chroot.sh on the
# host it was made on (the WSL's 10.255.255.254 stayed in it when the factory moved to PC Carbonian, 02/11)
cmp -s /etc/resolv.conf $B/chroots/tools/etc/resolv.conf || { [ $DRY = 1 ] || sudo cp -L /etc/resolv.conf $B/chroots/tools/etc/resolv.conf; }

# the ports
declare -A SUITE ARCH BUILD FROZEN BRANDING CHROOT
PORTS=()
while read -r n su a ch ba bu aa fr br cr pl; do
	PORTS+=($n); SUITE[$n]=$su; ARCH[$n]=$a; CHROOT[$n]=$ch; BUILD[$n]=$bu; FROZEN[$n]=$fr; BRANDING[$n]=$br
done < <(port_table)
# a port is skipped whole while it is bootstrapped, or before (its suite not made yet)
booting() { [ -e $S/bootstrap-$1 ] || ! grep -qx "Codename: ${SUITE[$1]}" $R/conf/distributions; }

# an sbuild running (another session?) holds the sync back, unless it is a bootstrapping port's
for pid in $(pgrep -x sbuild); do
	cl=" $(tr '\0' ' ' < /proc/$pid/cmdline 2>/dev/null) "; mine=0
	for p in "${PORTS[@]}"; do booting $p && case "$cl" in *" -c ${CHROOT[$p]%.tar} "*) mine=1 ;; esac; done
	[ $mine = 1 ] && continue
	if [ $DRY = 1 ]; then echo "(an sbuild is running: a real run would stop here)"
	else echo "$(date -Is) an sbuild is running (another session?): next time"; exit 0; fi
done

st=$S/status.new; [ $DRY = 1 ] && st=/dev/null; : > $st
say() { echo "$*"; echo "$*" >> $st; }
failed() { [ "$(cat $S/failed.$1 2>/dev/null)" = "$2" ]; }
fail() { [ $DRY = 1 ] || echo "$2" > $S/failed.$1; say "FAIL $1 $2 ($3)"; }
srcv() { reprepro -b $R --list-format '${version}\n' -T dsc list "$1" "$2" | head -1; }
did=0

if [ $DRY = 1 ]; then echo "(no pull: the clones as they are)"
else
	for r in carbonian shell packaging website foot; do
		# the factory's clones are not edited by hand: the builds rewrite tracked files (palette/gen.py's
		# colors.sh, lb clean's live/.lock), and a modified tracked file blocks every pull after it
		git -C "$CARBONIAN_SRC/$r" checkout -q -- . 2>/dev/null || true
		git -C "$CARBONIAN_SRC/$r" pull -q --ff-only 2>/dev/null || say "WARN $r: pull failed"
	done
fi
heads="$(for r in carbonian shell packaging website foot; do printf '%s %s  ' $r "$(git -C "$CARBONIAN_SRC/$r" log --format=%h -1)"; done)"

# the doctor (factory/doctor.sh), right after the pull and before any build, so a clone that is
# still dirty or behind is one the sync could not fix. The NAS check runs once an hour. --track
# counts failures in a row in $S/doctor.state and, at the 3rd, appends one entry to the control
# repository's inbox/pc.md and pushes it. Its lines go to the log as "doctor: ...", never as
# "FAIL ..." (the doctor's synclog check reads those).
if [ $DRY = 1 ]; then
	echo "doctor (not tracked): $(DOCTOR_SKIP=nas DOCTOR_NOFETCH=1 timeout 300 "$F/doctor.sh" | grep -E '^FAIL ' | tr '\n' ' ')"
	DOUT=/dev/null
else
	# the NAS and the X11 closure (x11-closure.sh, a minute of apt) once an hour
	dskip="nas x11"; [ -n "$(find $S/doctor.nas-stamp -mmin -60 2>/dev/null)" ] || { dskip=; touch $S/doctor.nas-stamp; }
	DOCTOR_SKIP="$dskip" DOCTOR_NOFETCH=1 DOCTOR_STRICT_HEAD=1 timeout 300 "$F/doctor.sh" --track > $S/doctor.out 2>&1
	echo "doctor: $(grep -c '^ok ' $S/doctor.out) ok, $(grep -c '^FAIL ' $S/doctor.out) failing"
	grep -E '^(FAIL |doctor: )' $S/doctor.out | sed 's/^FAIL /doctor: FAIL /'
	DOUT=$S/doctor.out
fi

for p in "${PORTS[@]}"; do
	if [ -e $S/bootstrap-$p ]; then say "port $p: bootstrap not finished ($S/bootstrap-$p: $(head -c 200 $S/bootstrap-$p)): skipped"
	elif booting $p; then say "port $p: no suite ${SUITE[$p]} yet (factory/bootstrap-port.sh $p): skipped"; fi
done

published() {   # published <port> <source> <version>: that source's build is in the port's suite
	case ${BUILD[$1]} in
		queue-one) [ "$(srcv ${SUITE[$1]} $2)" = "$3" ] ;;
		*) [ -n "$(reprepro -b $R --list-format '${version}\n' listfilter ${SUITE[$1]} "\$Source (== $2), \$Version (% $3*)" | head -1)" ] ;;
	esac
}
compiles() { [ "${FROZEN[$1]}" != yes ] && ! booting $1; }   # compiles <port>: the sync builds for it
stage_src() {   # stage_src <source> <dsc dir>: the new source in the factory, the old ones aside
	local d=$B/src/$1; mkdir -p $d/old
	mv $d/*.dsc $d/*.tar.* $d/*.diff.gz $d/*.debian.tar.* $d/old/ 2>/dev/null || true
	cp $2/$1_*.dsc $2/$1_*.tar.* $d/ 2>/dev/null; rmdir $B/locks/$1 2>/dev/null || true
}
build_port() {   # build_port <port> <source> <version> <dsc>: build, then publish
	local p=$1 s=$2 v=$3 dsc=$4 line
	failed $s-$p $v && { say "skip $s $v for $p (failed before)"; return; }
	if [ $DRY = 1 ]; then say "would build $s $v for $p"; return; fi
	if "$F/build.sh" $p "$dsc" >/dev/null; then
		while read -r line; do say "$line"; done < <("$F/build.sh" --publish $p "$dsc" 2>&1 | grep -E '^(replaced|build\.sh:)')
		# reprepro only warns when it skips a version below the one it has: then nothing was published, and without
		# this every sync built it again (Monado 3c127389b, 03/11: a version that sorted below the published one)
		if ! published $p $s $v; then fail $s-$p $v "built, but the archive kept another version (a version below it?)"; return; fi
		say "built $s $v for $p"; did=1
	else
		case ${BUILD[$p]} in queue-one) fail $s-$p $v "${ARCH[$p]} build: $B/logs/$s.log" ;;
		*) fail $s-$p $v "${ARCH[$p]} build: $B/logs/sbuild-$p/" ;; esac
	fi
}
build_todo() {   # build_todo: the todo list's builds, port by port in ports.conf order
	local p t s v
	for p in "${PORTS[@]}"; do
		for t in "${todo[@]}"; do
			set -- $t; s=$1; v=$2; shift 2
			case " $* " in *" $p "*) build_port $p $s $v "$(ls $B/src/$s/*_${v#*:}.dsc 2>/dev/null | head -1)" ;; esac
		done
	done
}

# 1. native sources, one per directory: the shell repository's, carbonian's devtools, and the foot
# fork (<repo>/. : the repository's root is the source). The sources first (dpkg-source, staged
# once), then the builds port by port.
todo=()   # "<source> <version> <port>..."
for rd in shell/shell shell/notify shell/tray shell/gears carbonian/devtools foot/.; do
	repo=${rd%%/*}; dir=${rd#*/}
	c=$CARBONIAN_SRC/$repo/$dir/debian/changelog; [ -f $c ] || continue
	s=$(dpkg-parsechangelog -l $c -S Source); v=$(dpkg-parsechangelog -l $c -S Version)
	failed $s $v && { say "skip $s $v (failed before)"; continue; }
	need=""; for p in "${PORTS[@]}"; do compiles $p && ! published $p $s $v && need="$need $p"; done
	[ -n "$need" ] || continue
	if [ $DRY = 1 ]; then todo+=("$s $v$need"); continue; fi
	# dpkg-source -b writes next to the source directory: a root source is unpacked into $w/<source>
	w=$(mktemp -d); d=$w/$dir
	if [ "$dir" = . ]; then d=$w/$s; mkdir $d; git -C "$CARBONIAN_SRC/$repo" archive HEAD | tar x -C $d
	else git -C "$CARBONIAN_SRC/$repo" archive HEAD $dir | tar x -C $w; fi
	if (cd $d && dpkg-source -b . >/dev/null 2>&1); then stage_src $s $w; todo+=("$s $v$need")
	else fail $s $v "dpkg-source"; fi
	rm -rf $w
done
build_todo

# 2. branding: for each port, when the carbonian repository moved since that port's last branding
h=$(git -C $C rev-parse HEAD)
for p in "${PORTS[@]}"; do
	booting $p && continue
	[ "${FROZEN[$p]}" = yes ] && continue
	[ "$(cat $S/branding.head.$p 2>/dev/null)" = "$h" ] && continue
	case ${BRANDING[$p]} in
		build.sh) cmd="sh branding/build.sh" ;;
		publish-port) cmd="sh branding/publish-port.sh $p" ;;
		*) say "FAIL branding $p: unknown publisher ${BRANDING[$p]}"; continue ;;
	esac
	if [ $DRY = 1 ]; then say "would run branding for $p at ${h:0:7} ($cmd; last at $(cut -c1-7 $S/branding.head.$p 2>/dev/null || echo never))"; continue; fi
	if (cd $C && $cmd >/dev/null 2>&1); then
		echo $h > $S/branding.head.$p; say "branding for $p at ${h:0:7}: built what was new"; did=1
	else say "FAIL branding $p at ${h:0:7}"; fi
done

# 3. packaging: Debian sources with Carbonian's patches
todo=()
for P in "$CARBONIAN_SRC"/packaging/patches/*/; do
	s=$(basename $P); [ -f $P/REVISION ] || continue
	case $s in *-0.18) continue ;; esac   # kept aside, not built
	rev=$(cat $P/REVISION); tag=+carbonian$rev
	arches=$(cat $P/ARCHES 2>/dev/null || echo "armhf amd64")
	has() { echo "$1" | grep -qE "\+(carbonian|obsian)$rev(\+|$)"; }   # +obsian<N>: before the rename
	if [ -s $P/TAG ]; then tag=$(cat $P/TAG); has() { case "$1" in *"$tag"*) return 0 ;; *) return 1 ;; esac; }; fi   # apply-patches.sh: TAG
	need=""
	for p in "${PORTS[@]}"; do
		compiles $p || continue
		case " $arches " in *" ${ARCH[$p]} "*) ;; *) continue ;; esac
		# every version of the source's binaries in the suite, not the first: an Architecture: all binary the
		# rebuild leaves to Debian (matplotlib's python-matplotlib-data) may be listed first, and head -1 then
		# asked for the same pi2 rebuild on every sync (31/10: matplotlib three times in a row)
		has "$(reprepro -b $R --list-format '${version}\n' listfilter ${SUITE[$p]} "\$Source (== $s)" | sort -u)" || need="$need $p"
	done
	[ -n "$need" ] || continue
	failed $s $tag && { say "skip $s $tag (failed before)"; continue; }
	if [ $DRY = 1 ]; then todo+=("$s ?$tag$need"); continue; fi
	# the source: fetched and patched by the factory's own scripts (queue-one.sh does both for armhf)
	rmdir $B/locks/$s 2>/dev/null || true
	mkdir -p $B/src/$s
	ls $B/src/$s/*.dsc $B/src/$s/unpatched/*.dsc >/dev/null 2>&1 || sudo chroot $B/chroots/tools sh -c "cd /src/$s && apt-get source --only-source --download-only -q $s" >/dev/null 2>&1
	if ! "$F/apply-patches.sh" $s >/dev/null 2>&1; then fail $s $tag "apply-patches"; continue; fi
	v=$(awk '/^Version:/{print $2}' $(ls $B/src/$s/*$tag.dsc | head -1))
	todo+=("$s $v$need")
done
build_todo

# 4. Monado: carbonian-org/monado (private; read with the factory's key) at the commit packaging's build-monado.sh pins,
# with Carbonian's packaging (no X11, SDL2 or OpenCV; the Rift CV1 driver), for the ports whose architecture
# packaging/monado/ARCHES names. A new pin or REVISION there is a new version, built and published here.
M=$CARBONIAN_SRC/packaging/build-monado.sh
if [ -f $M ]; then
	todo=()
	mv=$(sh $M --version 2>>$B/logs/monado-source.log) || { say "FAIL monado (build-monado.sh --version: $B/logs/monado-source.log)"; mv=; }
	if [ -n "$mv" ] && ! failed monado $mv; then
		marches=$(cat $CARBONIAN_SRC/packaging/monado/ARCHES 2>/dev/null || echo amd64)
		need=""
		for p in "${PORTS[@]}"; do
			compiles $p || continue
			case " $(echo $marches) " in *" ${ARCH[$p]} "*) ;; *) continue ;; esac
			published $p monado $mv || need="$need $p"
		done
		if [ -n "$need" ]; then
			if [ $DRY = 1 ]; then todo+=("monado $mv$need")
			elif ls $B/src/monado/monado_$mv.dsc >/dev/null 2>&1 || { w=$(mktemp -d) && sh $M --source $w >/dev/null 2>>$B/logs/monado-source.log && stage_src monado $w; }; then
				todo+=("monado $mv$need")
			else fail monado $mv "source: $B/logs/monado-source.log"; fi
			rm -rf "${w:-}"; w=
		fi
	fi
	build_todo
fi

for p in "${PORTS[@]}"; do [ "${FROZEN[$p]}" = yes ] && say "port $p is frozen (factory/ports.conf): nothing built for it"; done
if [ $DRY = 1 ]; then echo "=== dry run done"; exit 0; fi
[ -s $st ] || say "nothing new"
{ echo "Carbonian factory sync, $(date -Is)"; echo "repos: $heads"; echo; cat $st; grep '^FAIL ' $DOUT | sed 's/^/doctor: /'; echo; echo "previous runs: $B/logs/sync.log"; } > $S/status.txt
rm -f $st
rsync -a $S/status.txt "$NAS_HOST:$NAS_DIR/status.txt" 2>/dev/null && cp $S/status.txt $S/published.status
[ $did = 1 ] && rsync -a --delete $R/dists $R/pool "$NAS_HOST:$NAS_DIR/"
# the public copy, R2 (deb.carbonian.org): whenever the indexes changed since the last upload, whoever published them
# (this sync, publish-port.sh, a hand publish); factory/r2-publish.sh, log in logs/r2.log
if [ ! -f $S/r2.stamp ] || [ -n "$(find $R/dists -newer $S/r2.stamp -print -quit)" ]; then
	touch $S/r2.stamp.new
	if sh $C/factory/r2-publish.sh $R >> $B/logs/r2.log 2>&1; then mv $S/r2.stamp.new $S/r2.stamp
	else echo "FAIL r2-publish (logs/r2.log)"; rm -f $S/r2.stamp.new; fi
fi
echo "=== $(date -Is) sync done (did=$did)"
