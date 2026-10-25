#!/bin/sh
# Publish the Carbonian layer for arm64 (carbonian-arm64): publish-port.sh arm64 (see there).
# Kept for factory/arm64/bootstrap.sh and the manual way; the sync calls publish-port.sh itself.
exec sh "$(cd "$(dirname "$0")" && pwd)/publish-port.sh" arm64 "$@"
