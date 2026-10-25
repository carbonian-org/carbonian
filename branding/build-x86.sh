#!/bin/sh
# Publish the Carbonian layer for x86-64 (carbonian-x86) by hand: publish-port.sh x86 (see there),
# then the NAS rsync. The sync calls publish-port.sh itself. Kept for the manual release recipe.
# Usage: build-x86.sh [extra.deb ...]
set -e
D=$(cd "$(dirname "$0")" && pwd)
sh $D/publish-port.sh x86 "$@"
rsync -a --delete /srv/build/carbonian/repo/dists /srv/build/carbonian/repo/pool carbonian-nas:carbonian/www/carbonian/
