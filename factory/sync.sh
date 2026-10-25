#!/bin/bash
# factory/sync.sh: the factory follows carbonian-org (pull model, nothing inbound).
#
# Every ~10 minutes (Windows task "Carbonian factory sync"): pull the four repositories in
# ~/src, then build and publish whatever is not in the archive yet, for both archives:
#   shell repo   carbonian-shell, -notify, -tray, -gears: the version in debian/changelog
#   carbonian    branding (theme, splash, release, desktop...): build.sh and build-x86.sh, which
#                skip what is published
#   packaging    patches/<source>/: <Debian version>+carbonian<REVISION>, patched by
#                apply-patches.sh, for the Pi (queue-one.sh) and x86 (build-amd64.sh)
# Frozen Pi: while $S/freeze-pi exists, nothing is compiled for armhf (the shell repository's
# sources, packaging patches); x86 goes on. The arch-all branding still enters carbonian-pi2, since
# build-x86.sh takes it from there; the Pi itself stops following (its carbonian-sync timer off).
# Before building, factory/doctor.sh checks the factory's health and raises an inbox entry for a
# check that keeps failing. A run with nothing new takes seconds. A failure is remembered with its version and not tried
# again until the version changes. Status: /srv/build/sync/status.txt, also published next to the
# archive (deb.carbonian.org/status.txt). Log: /srv/build/logs/sync.log
set -uo pipefail
B=/srv/build; R=$B/carbonian/repo; S=$B/sync; mkdir -p $S
export GNUPGHOME=$B/carbonian/gnupg
exec 9> $S/.lock; flock -n 9 || exit 0
exec >> $B/logs/sync.log 2>&1
mountpoint -q $B/chroots/tools/src || sudo mount --bind $B/src $B/chroots/tools/src
pgrep -x sbuild >/dev/null && { echo "$(date -Is) an sbuild is running (another session?): next time"; exit 0; }

st=$S/status.new; : > $st
PI_FROZEN=0; [ -e $S/freeze-pi ] && PI_FROZEN=1
say() { echo "$*"; echo "$*" >> $st; }
failed() { [ "$(cat $S/failed.$1 2>/dev/null)" = "$2" ]; }
fail() { echo "$2" > $S/failed.$1; say "FAIL $1 $2 ($3)"; }
listv() { reprepro -b $R --list-format '${version}\n' list "$1" "$2" | head -1; }
srcv() { reprepro -b $R --list-format '${version}\n' -T dsc list "$1" "$2" | head -1; }
did=0

for r in carbonian shell packaging website; do
	# the factory's clones are not edited by hand: the builds rewrite tracked files (palette/gen.py's
	# colors.sh, lb clean's live/.lock), and a modified tracked file blocks every pull after it
	git -C ~/src/$r checkout -q -- . 2>/dev/null || true
	git -C ~/src/$r pull -q --ff-only 2>/dev/null || say "WARN $r: pull failed"
done
heads="$(for r in carbonian shell packaging website; do printf '%s %s  ' $r "$(git -C ~/src/$r log --format=%h -1)"; done)"

# the doctor (factory/doctor.sh), right after the pull and before any build, so a clone that is
# still dirty or behind is one the sync could not fix. The NAS check runs once an hour. --track
# counts failures in a row in $S/doctor.state and, at the 3rd, appends one entry to the control
# repository's inbox/pc.md and pushes it. Its lines go to the log as "doctor: ...", never as
# "FAIL ..." (the doctor's synclog check reads those).
dskip=nas; [ -n "$(find $S/doctor.nas-stamp -mmin -60 2>/dev/null)" ] || { dskip=; touch $S/doctor.nas-stamp; }
DOCTOR_SKIP="$dskip" DOCTOR_NOFETCH=1 DOCTOR_STRICT_HEAD=1 timeout 300 "$(dirname "$(readlink -f "$0")")/doctor.sh" --track > $S/doctor.out 2>&1
echo "doctor: $(grep -c '^ok ' $S/doctor.out) ok, $(grep -c '^FAIL ' $S/doctor.out) failing"
grep -E '^(FAIL |doctor: )' $S/doctor.out | sed 's/^FAIL /doctor: FAIL /'

stage_src() {   # stage_src <source> <dsc dir>: the new source in the factory, the old ones aside
	local d=$B/src/$1; mkdir -p $d/old
	mv $d/*.dsc $d/*.tar.* $d/*.diff.gz $d/*.debian.tar.* $d/old/ 2>/dev/null || true
	cp $2/$1_*.dsc $2/$1_*.tar.* $d/ 2>/dev/null; rmdir $B/locks/$1 2>/dev/null || true
}
build_both() {   # build_both <source> <version>: armhf (factory) and amd64 (WSL), then publish
	local s=$1 v=$2 dsc
	[ $PI_FROZEN = 1 ] && ONLY_PI=0
	dsc=$(ls $B/src/$s/*.dsc | head -1)
	if [ "${ONLY_PI:-1}" = 1 ] && [ "$(srcv carbonian-pi2 $s)" != "$v" ]; then
		$B/mirror-add-bd.sh "$dsc" >/dev/null 2>&1
		if $B/queue-one.sh $s; then
			$B/publish.sh
			# the rename: at the same Debian base +carbonian sorts below +obsian, and reprepro kept
			# the old binary; the new build takes its place (the Pi follows: pin 1001)
			for d in $(ls $B/work/*_"${v#*:}"*_armhf.deb 2>/dev/null | grep -v dbgsym); do
				pk=$(dpkg-deb -f $d Package)
				case "$(listv carbonian-pi2 $pk)" in *+obsian*) reprepro -b $R remove carbonian-pi2 $pk >/dev/null; reprepro -b $R includedeb carbonian-pi2 $d >/dev/null && say "replaced $pk's +obsian build" ;; esac
			done
			say "built $s $v for pi2"; did=1
		else fail $s-pi2 $v "armhf build: $B/logs/$s.log"; fi
	fi
	if [ "${ONLY_X86:-1}" = 1 ] && [ -z "$(reprepro -b $R --list-format '${version}\n' listfilter carbonian-x86 "\$Source (== $s), \$Version (% $v*)" | head -1)" ]; then
		dsc=$(ls $B/src/$s/*.dsc | head -1)
		if $B/build-amd64.sh "$dsc" >/dev/null; then
			for d in $(ls $B/work-x86/*_"${v#*:}"_amd64.deb 2>/dev/null | grep -v dbgsym); do reprepro -b $R includedeb carbonian-x86 "$d"; done
			say "built $s $v for x86"; did=1
		else fail $s-x86 $v "amd64 build: $B/logs/sbuild-x86/"; fi
	fi
}

# 1. native sources, one per directory: the shell repository's, and carbonian's devtools
for rd in shell/shell shell/notify shell/tray shell/gears carbonian/devtools; do
	repo=${rd%%/*}; dir=${rd#*/}
	c=~/src/$repo/$dir/debian/changelog; [ -f $c ] || continue
	s=$(dpkg-parsechangelog -l $c -S Source); v=$(dpkg-parsechangelog -l $c -S Version)
	failed $s $v && { say "skip $s $v (failed before)"; continue; }
	{ [ $PI_FROZEN = 1 ] || [ "$(srcv carbonian-pi2 $s)" = "$v" ]; } && [ "$(listv carbonian-x86 $s)" = "$v" ] && continue
	w=$(mktemp -d); git -C ~/src/$repo archive HEAD $dir | tar x -C $w
	if (cd $w/$dir && dpkg-source -b . >/dev/null 2>&1); then stage_src $s $w; build_both $s $v
	else fail $s $v "dpkg-source"; fi
	rm -rf $w
done

# 2. branding: when the carbonian repository moved
h=$(git -C ~/src/carbonian rev-parse HEAD)
if [ "$(cat $S/branding.head 2>/dev/null)" != "$h" ]; then
	if (cd ~/src/carbonian && sh branding/build.sh >/dev/null 2>&1 && sh branding/build-x86.sh >/dev/null 2>&1); then
		echo $h > $S/branding.head; say "branding at ${h:0:7}: built what was new"; did=1
	else say "FAIL branding at ${h:0:7}"; fi
fi

# 3. packaging: Debian sources with Carbonian's patches
for P in ~/src/packaging/patches/*/; do
	s=$(basename $P); [ -f $P/REVISION ] || continue
	case $s in *-0.18) continue ;; esac   # kept aside, not built
	rev=$(cat $P/REVISION); tag=+carbonian$rev
	arches=$(cat $P/ARCHES 2>/dev/null || echo "armhf amd64")
	has() { echo "$1" | grep -qE "\+(carbonian|obsian)$rev(\+|$)"; }   # +obsian<N>: before the rename
	need_pi=0; need_x86=0
	case " $arches " in *" armhf "*) has "$(reprepro -b $R --list-format '${version}\n' listfilter carbonian-pi2 "\$Source (== $s)" | head -1)" || need_pi=1 ;; esac
	case " $arches " in *" amd64 "*) has "$(reprepro -b $R --list-format '${version}\n' listfilter carbonian-x86 "\$Source (== $s)" | head -1)" || need_x86=1 ;; esac
	[ $PI_FROZEN = 1 ] && need_pi=0
	[ $need_pi = 0 ] && [ $need_x86 = 0 ] && continue
	failed $s $tag && { say "skip $s $tag (failed before)"; continue; }
	# the source: fetched and patched by the factory's own scripts (queue-one.sh does both for armhf)
	rmdir $B/locks/$s 2>/dev/null || true
	mkdir -p $B/src/$s
	ls $B/src/$s/*.dsc $B/src/$s/unpatched/*.dsc >/dev/null 2>&1 || sudo chroot $B/chroots/tools sh -c "cd /src/$s && apt-get source --only-source --download-only -q $s" >/dev/null 2>&1
	if ! $B/apply-patches.sh $s >/dev/null 2>&1; then fail $s $tag "apply-patches"; continue; fi
	v=$(awk '/^Version:/{print $2}' $(ls $B/src/$s/*$tag.dsc | head -1))
	ONLY_PI=$need_pi ONLY_X86=$need_x86 build_both $s $v
done

[ $PI_FROZEN = 1 ] && say "the Pi (armhf) is frozen: $S/freeze-pi"
[ -s $st ] || say "nothing new"
{ echo "Carbonian factory sync, $(date -Is)"; echo "repos: $heads"; echo; cat $st; grep '^FAIL ' $S/doctor.out | sed 's/^/doctor: /'; echo; echo "previous runs: /srv/build/logs/sync.log"; } > $S/status.txt
rm -f $st
[ $did = 1 ] || [ ! -f $S/published.status ] || cmp -s $S/status.txt $S/published.status || true
rsync -a $S/status.txt carbonian-nas:carbonian/www/carbonian/status.txt 2>/dev/null && cp $S/status.txt $S/published.status
[ $did = 1 ] && rsync -a --delete $R/dists $R/pool carbonian-nas:carbonian/www/carbonian/
echo "=== $(date -Is) sync done (did=$did)"
