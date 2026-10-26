#!/bin/bash
# Carbonian source patches, rebuilt as <version>+carbonian<N> so the source published in the archive
# is exactly what was built (N from packaging: patches/<source>/REVISION, default 1: bump it when
# the patches change after a publish). Called by queue-one.sh after the source is fetched.
#   packaging: patches/<source>/*.patch          upstream code: added as quilt patches
#   packaging: patches/<source>/*.debian.patch   packaging (debian/): applied with patch -p1
#                                             (quilt patches may not touch debian/)
# A directory with only REVISION (and ARCHES) rebuilds the Debian source unchanged as +carbonian<N>:
# what the Pi's archive needs of Debian packages it never had (taskwarrior, vit...).
# Usage: apply-patches.sh <source>
set -e
. "$(dirname "$(readlink -f "$0")")/host.sh"
p=$1; B=$BUILD_ROOT; D=$B/src/$p; P=$B/patches/$p
[ -d "$P" ] || exit 0
R=$(cat $P/REVISION 2>/dev/null || echo 1); tag=+carbonian$R
# TAG (optional, one line): the suffix instead of +carbonian<N>, for a source whose archive version from before
# the rename (+obsian<N>) sorts above +carbonian<N>: e.g. +obsian1+carbonian1, so apt upgrades to it. It must
# contain +carbonian (the unpatched/patched split below relies on it).
[ -s $P/TAG ] && tag=$(cat $P/TAG)
ls $D/*$tag.dsc >/dev/null 2>&1 && { echo "$p: already patched"; exit 0; }
# the newest unpatched source: apt-get source may have left trixie's older one next to the one we follow
# (tmux: 3.5a-3 beside 3.8-1, and head -1 took 3.5a, which the patch does not fit)
dsc=$(for f in $(ls $D/*.dsc $D/unpatched/*.dsc 2>/dev/null | grep -v '+carbonian'); do
	echo "$(awk '/^Version:/{print $2; exit}' "$f") $f"; done | sort -V -k1,1 | tail -1 | cut -d' ' -f2)
[ -n "$dsc" ] || { echo "$p: no source"; exit 1; }
case $dsc in */unpatched/*) mv "$dsc" $D/; dsc=$D/$(basename "$dsc") ;; esac   # next to its tarballs
ver=$(awk '/^Version:/{print $2}' "$dsc"); nver=${ver#*:}$tag

W=$(mktemp -d); trap 'rm -rf $W' EXIT
dpkg-source -x -q "$dsc" $W/src >/dev/null
cp $D/*.orig.tar.* $W/          # dpkg-source -b wants the upstream tarball next to the tree
cd $W/src
grep -q quilt debian/source/format || { echo "$p: not a 3.0 (quilt) source"; exit 1; }
shopt -s nullglob; patches=("$P"/*.patch); shopt -u nullglob   # none is fine: a rebuild
for f in "${patches[@]}"; do
  case $f in
    *.debian.patch) patch -p1 -s -E --no-backup-if-mismatch < "$f" ;;
    *) mkdir -p debian/patches; cp "$f" debian/patches/; echo "$(basename "$f")" >> debian/patches/series ;;
  esac
done
{
  echo "$p ($ver$tag) carbonian; urgency=medium"
  echo
  for f in "${patches[@]}"; do echo "  * $(basename "$f" .patch): $(awk '/^Description:/{sub(/^Description: */, ""); print; exit}' "$f")"; done
  [ ${#patches[@]} -gt 0 ] || echo "  * Rebuilt for the Carbonian archive, unchanged."
  echo
  echo " -- Carbonian Build <carbonian@localhost>  $(date -R)"
  echo
  cat debian/changelog
} > debian/changelog.new && mv debian/changelog.new debian/changelog
cd $W && dpkg-source -q -b src >/dev/null
mkdir -p $D/unpatched && mv $(ls $D/*.dsc | grep -v '+carbonian') $D/unpatched/ 2>/dev/null || true
rm -f $D/*+carbonian*.dsc $D/*+carbonian*.debian.tar.*   # an older patch revision
mv $W/*.dsc $W/*.debian.tar.* $D/
echo "$p: patched as $nver (${#patches[@]} patch(es))"
