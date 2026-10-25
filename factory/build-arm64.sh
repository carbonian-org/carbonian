#!/bin/bash
# build-arm64.sh <dsc>: the arm64 port's build, now factory/build.sh arm64 <dsc> (see there).
exec "$(dirname "$(readlink -f "$0")")/build.sh" arm64 "$@"
