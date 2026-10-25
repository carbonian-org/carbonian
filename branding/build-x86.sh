#!/bin/sh
# Publish the Carbonian layer for x86-64 (carbonian-x86) by hand: publish-port.sh x86 (see there),
# then the NAS rsync. The sync calls publish-port.sh itself. Kept for the manual release recipe.
# Usage: build-x86.sh [extra.deb ...]
set -e
D=$(cd "$(dirname "$0")" && pwd)
. "$D/../factory/host.sh"
sh $D/publish-port.sh x86 "$@"
rsync -a --delete $BUILD_ROOT/carbonian/repo/dists $BUILD_ROOT/carbonian/repo/pool "$NAS_HOST:$NAS_DIR/"
