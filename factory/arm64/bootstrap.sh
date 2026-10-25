#!/bin/bash
# factory/arm64/bootstrap.sh: the arm64 port's bootstrap, now the generic factory/bootstrap-port.sh
# (the first carbonian-arm64 was made with this script's earlier version, 25/10; see git history).
exec "$(dirname "$(readlink -f "$0")")/../bootstrap-port.sh" arm64 "$@"
