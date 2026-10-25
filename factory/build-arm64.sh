#!/bin/bash
# build-arm64.sh <dsc>: an arm64 build of a source in the factory (sbuild, unshare, the trixie
# arm64 chroot run through qemu-user), with Carbonian's archive (127.0.0.1:8089, carbonian-arm64)
# and trixie-backports for build-deps. Arch-all packages too: a backported source's -common package
# (libdrm-common) must match its version, and no other archive has it for this port. The .debs land in /srv/build/work-arm64. The arm64 twin of
# build-amd64.sh: plain Debian arm64 underneath (ARM notebooks and mini PCs with UEFI), not Raspbian.
set -euo pipefail
dsc=$(readlink -f "$1"); out=/srv/build/work-arm64; mkdir -p $out /srv/build/logs/sbuild-arm64
log=/srv/build/logs/sbuild-arm64/$(basename "$dsc" .dsc).log
cd $out
sbuild --no-run-lintian --nolog --arch=arm64 --host=arm64 --build=arm64 -d trixie -c trixie-arm64 \
	--build-dir=$out --arch-all --jobs="$(nproc)" \
	--extra-repository="deb [trusted=yes] http://127.0.0.1:8089 carbonian-arm64 main" \
	--extra-repository="deb http://deb.debian.org/debian trixie-backports main" \
	--build-dep-resolver=aptitude "$dsc" > "$log" 2>&1 || { tail -25 "$log"; exit 1; }
grep -E "^Status:|^Version:" "$log" | head -2
ls -t $out/*_arm64.deb | head -8
