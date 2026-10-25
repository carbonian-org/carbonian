#!/bin/bash
# build-port.sh <arch> <dsc>: a build for one of the ports (arm64, riscv64) in the factory: sbuild,
# unshare, the plain Debian trixie chroot of that architecture run through qemu-user, with
# Carbonian's archive for it (127.0.0.1:8089, carbonian-<arch>) and trixie-backports for build-deps.
# The .debs land in /srv/build/work-<arch>. The twin of build-amd64.sh; the Pi 2 (armhf, Raspbian)
# has its own path (queue-one.sh).
set -euo pipefail
A=$1; dsc=$(readlink -f "$2"); out=/srv/build/work-$A; mkdir -p $out /srv/build/logs/sbuild-$A
log=/srv/build/logs/sbuild-$A/$(basename "$dsc" .dsc).log
cd $out
sbuild --no-run-lintian --nolog --arch=$A --host=$A --build=$A -d trixie -c trixie-$A \
	--build-dir=$out --arch-all --jobs="$(nproc)" \
	--extra-repository="deb [trusted=yes] http://127.0.0.1:8089 carbonian-$A main" \
	--extra-repository="deb http://deb.debian.org/debian trixie-backports main" \
	--build-dep-resolver=aptitude "$dsc" > "$log" 2>&1 || { tail -25 "$log"; exit 1; }
grep -E "^Status:|^Version:" "$log" | head -2
ls -t $out/*_$A.deb | head -8
