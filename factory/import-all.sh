#!/bin/bash
# Import Architecture: all binary packages from Raspbian unchanged (nothing to rebuild for the
# CPU), with their source, into the Carbonian repo. Usage: import-all.sh <binary-package>...
set -e
. "$(dirname "$(readlink -f "$0")")/host.sh"
B=$BUILD_ROOT; T=$B/chroots/tools; R=$B/carbonian/repo
export GNUPGHOME=$B/carbonian/gnupg
[ $# -gt 0 ] || { echo "usage: $0 <binary-package>..."; exit 1; }
for p in "$@"; do
  arch=$(sudo chroot $T apt-cache show "$p" | awk '/^Architecture:/{print $2; exit}')
  [ "$arch" = all ] || { echo "$p: Architecture $arch, not all (build it instead)"; continue; }
  src=$(sudo chroot $T apt-cache show "$p" | awk '/^Source:/{print $2; exit}'); src=${src:-$p}
  sudo mkdir -p $T/tmp/import && sudo chroot $T sh -c "cd /tmp/import && apt-get download -q $p >/dev/null && apt-get source --only-source --download-only -q $src >/dev/null"
  for deb in $T/tmp/import/${p}_*_all.deb; do reprepro -b $R includedeb carbonian-pi2 "$deb"; done
  for dsc in $T/tmp/import/${src}_*.dsc; do reprepro -b $R includedsc carbonian-pi2 "$dsc" 2>/dev/null || true; done
  sudo rm -rf $T/tmp/import
  echo "$p: imported ($src)"
done
rsync -a --delete $R/dists $R/pool "$NAS_HOST:$NAS_DIR/"
