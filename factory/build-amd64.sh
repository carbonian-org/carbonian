#!/bin/bash
# build-amd64.sh <dsc>: an amd64 build of a source in the factory (sbuild, unshare, the trixie
# amd64 chroot), with Carbonian's archive (127.0.0.1:8089, carbonian-x86) and trixie-backports
# for build-deps. The .debs land in /srv/build/work-x86. The x86 side of what the VM used to build.
set -euo pipefail
dsc=$(readlink -f "$1"); out=/srv/build/work-x86; mkdir -p $out /srv/build/logs/sbuild-x86
log=/srv/build/logs/sbuild-x86/$(basename "$dsc" .dsc).log
cd $out
sbuild --no-run-lintian --nolog --arch=amd64 --host=amd64 --build=amd64 -d trixie -c trixie-amd64 \
	--build-dir=$out --no-arch-all --jobs="$(nproc)" \
	--extra-repository="deb [trusted=yes] http://127.0.0.1:8089 carbonian-x86 main" \
	--extra-repository="deb http://deb.debian.org/debian trixie-backports main" \
	--build-dep-resolver=aptitude "$dsc" > "$log" 2>&1 || { tail -25 "$log"; exit 1; }
grep -E "^Status:|^Version:" "$log" | head -2
ls -t $out/*_amd64.deb | head -8
