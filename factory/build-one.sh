#!/bin/bash
# usage: build-one.sh <srcpkg> <jobs>
. "$(dirname "$(readlink -f "$0")")/host.sh"
p=$1; j=${2:-4}; B=$BUILD_ROOT
dsc=$(ls $B/src/$p/*.dsc | head -1)
log=$B/logs/$p.log
EXTRA_ARGS=""; JOBS=""; DBO=""; NOAPPEND=""; SKIP=""; REASON=""
[ -f $B/overrides/$p ] && . $B/overrides/$p
if [ -n "$SKIP" ]; then echo -e "$p	SKIP	0s	$(date -Is)	$REASON" >> $B/logs/times.tsv; exit 0; fi
[ -n "$JOBS" ] && j=$JOBS
export CARBONIAN_DBO="${DBO:-nocheck noautodbgsym}"
APPEND="--append-to-version=+carbonian"; [ -n "$NOAPPEND" ] && APPEND=""
case $dsc in *+carbonian*) APPEND="" ;; esac   # a source patched by Carbonian already says so
s=$(date +%s); echo -e "$p\tstart\t$(date -Is)" >> $B/logs/times.tsv
cd $B/work && sbuild --no-run-lintian --jobs=$j --nolog -d trixie --arch=armhf --binNMU=1 $APPEND $EXTRA_ARGS --make-binNMU="Rebuild for Carbonian: armv7-a / Cortex-A7 / NEON-VFPv4." "$dsc" > $log 2>&1; rc=$?
e=$(date +%s); echo -e "$p\t$([ $rc = 0 ] && echo OK || echo FAIL)\t$((e-s))s\t$(date -Is)" >> $B/logs/times.tsv
exit $rc
