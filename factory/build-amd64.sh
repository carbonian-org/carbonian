#!/bin/bash
# build-amd64.sh <dsc>: the x86 port's build, now factory/build.sh x86 <dsc> (see there).
exec "$(dirname "$(readlink -f "$0")")/build.sh" x86 "$@"
