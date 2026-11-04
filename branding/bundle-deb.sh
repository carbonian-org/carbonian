#!/bin/sh
# bundle-deb.sh PORT PACKAGE: a branding package that carries files of Debian's own packages without
# installing those packages (carbonian-xcontainer: Xwayland for a container, on a system with no X server).
# branding/publish-port.sh calls it for every branding package with a file "bundle":
#   into    <dir>           where the files go in the .deb (a private root: <dir>/usr/bin/Xwayland...)
#   version <file>          optional: a file of the .deb that gets the package's version (a launcher reads it)
#   <package> <path>...     the paths (globs; @MA@ = the port's multiarch triplet) to take from <package>'s
#                           .deb, Debian's candidate for the port's architecture (apt-get download, with the
#                           local apt preferences set aside: carbonian-no-x11 pins the X server out on purpose)
# The first package names the version: the control's Version + <package><its version> (epoch dropped,
# "-" as "."): Debian's next security update of it is a newer carbonian-xcontainer. Each package's
# copyright goes to /usr/share/doc/<PACKAGE>/copyright.<package>. The ELF files are checked: every library
# they need is in the bundle or on the build machine (the control's Depends name those packages).
# Built only for the control's Architecture (other ports: skipped, quietly). Anything else under
# branding/<PACKAGE>/ goes into the .deb as it is.
# BUNDLE_DEB_OUT=<dir>: build and check, the .deb in <dir>, nothing published (a dry run by hand).
set -e
D=$(cd "$(dirname "$0")" && pwd); F=$(dirname "$D")/factory
. "$F/host.sh"; . "$F/ports.sh"
PORT=${1:?usage: bundle-deb.sh PORT PACKAGE}; P=${2:?usage: bundle-deb.sh PORT PACKAGE}
SUITE=$(port_get $PORT suite); A=$(port_get $PORT arch)
B=$D/$P/bundle; C=$D/$P/DEBIAN/control
[ "$(awk '/^Architecture:/{print $2}' $C)" = "$A" ] || exit 0
MA=$(dpkg-architecture -a$A -qDEB_HOST_MULTIARCH 2>/dev/null)
REPO=$BUILD_ROOT/carbonian/repo; export GNUPGHOME=$BUILD_ROOT/carbonian/gnupg
W=$BUILD_ROOT/work-$PORT/bundle-$P; rm -rf $W; mkdir -p $W/debs $W/x
into=$(awk '$1=="into"{print $2}' $B); vfile=$(awk '$1=="version"{print $2}' $B)
[ -n "$into" ] || { echo "bundle-deb.sh: $B has no 'into'" >&2; exit 1; }
pkgs=$(awk '!/^#/ && NF>1 && $1!="into" && $1!="version"{print $1}' $B)
# Debian's candidate, the local pins aside (but not the sources)
(cd $W/debs && for p in $pkgs; do
	apt-get download -q -o Dir::Etc::Preferences=/dev/null -o Dir::Etc::PreferencesParts=/dev/null "$p:$A" >/dev/null
done)
first=$(echo "$pkgs" | head -1)
fv=$(dpkg-deb -f $W/debs/${first}_*.deb Version | sed 's/^[0-9]*://; s/-/./g')
V=$(awk '/^Version:/{print $2}' $C)+$first$fv
if [ -z "$BUNDLE_DEB_OUT" ] && [ "$(reprepro -b $REPO --list-format '${version}' list $SUITE $P | head -1)" = "$V" ]; then
	exit 0
fi
root=$W/root; cp -a $D/$P/. $root; rm -f $root/bundle
mkdir -p $root/$into $root/usr/share/doc/$P
awk '!/^#/ && NF>1 && $1!="into" && $1!="version"' $B | while read -r p paths; do
	x=$W/x/$p; dpkg-deb -x $W/debs/${p}_*.deb $x
	for g in $paths; do
		g=$(echo "$g" | sed "s/@MA@/$MA/g")
		n=0; for f in $x/$g; do [ -e "$f" ] || [ -L "$f" ] || continue
			(cd $x && cp -a --parents "${f#$x/}" $root/$into/); n=$((n+1)); done
		[ $n -gt 0 ] || { echo "bundle-deb.sh: $p has no $g" >&2; exit 1; }
	done
	cp $x/usr/share/doc/$p/copyright $root/usr/share/doc/$P/copyright.$p
	echo "$p $(dpkg-deb -f $W/debs/${p}_*.deb Version)" >> $root/usr/share/doc/$P/bundled
done
[ -z "$vfile" ] || echo "$V" > $root/$vfile
# every library an ELF of the bundle needs: in the bundle, or on this machine
lib=$root/$into/usr/lib/$MA
find $root/$into -type f | while read -r f; do
	file -b "$f" | grep -q '^ELF' || continue
	miss=$(LD_LIBRARY_PATH=$lib ldd "$f" 2>/dev/null | awk '/not found/{print $1}')
	[ -z "$miss" ] || { echo "bundle-deb.sh: ${f#$root/} needs $miss" >&2; exit 1; }
done
[ ! -d $root/usr/share/man ] || find $root/usr/share/man -type f ! -name '*.gz' -exec gzip -9n {} +
chmod -R go-w $root   # as installed, whatever the umask of the checkout
sed -i "s/^Version: .*/Version: $V/; /^Installed-Size:/d" $root/DEBIAN/control
sed -i "/^Architecture:/a Installed-Size: $(du -sk --exclude=DEBIAN $root | cut -f1)" $root/DEBIAN/control
out=${BUNDLE_DEB_OUT:-$BUILD_ROOT/work-$PORT}; deb=$out/${P}_${V}_$A.deb
dpkg-deb --root-owner-group -Zxz --build $root $deb >/dev/null
echo $deb
[ -n "$BUNDLE_DEB_OUT" ] || reprepro -b $REPO includedeb $SUITE $deb
