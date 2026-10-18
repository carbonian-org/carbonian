#!/bin/sh
# Build carbonian-desktop for one platform: its control plus the packages listed in
# carbonian-desktop/platform-<arch> (comments and blank lines ignored).
# Usage: desktop-deb.sh <arch> <out-dir>     prints the .deb's path
set -e
D=$(cd "$(dirname "$0")" && pwd); A=$1; OUT=$2
V=$(awk '/^Version:/{print $2}' $D/carbonian-desktop/DEBIAN/control)
extra=$(sed 's/#.*//' $D/carbonian-desktop/platform-$A | tr -s ' \n' ' ' | sed 's/^ //; s/ $//; s/ /, /g')
root=$(mktemp -d); cp -a $D/carbonian-desktop/. $root/; rm -f $root/platform-*
sed -i "s/^Architecture: .*/Architecture: $A/" $root/DEBIAN/control
[ -z "$extra" ] || sed -i "/^Depends:/,/^[A-Z]/ s/^\( .*libwlroots-0.18[^,]*\)$/\1, $extra/" $root/DEBIAN/control
deb=$OUT/carbonian-desktop_${V}_$A.deb
dpkg-deb --root-owner-group --build $root $deb >/dev/null
rm -rf $root
echo $deb
