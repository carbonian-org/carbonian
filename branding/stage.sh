#!/bin/sh
# Stage a branding package's tree for dpkg-deb: a copy of branding/<package> plus what a build adds
# to it (carbonian-theme: the palette's generated files, from palette/gen.py), so that no build
# writes into the repository. src/ (C sources: the caller compiles them) and __pycache__ are left out.
# Usage: stage.sh <package> <dir>    (<dir> is created if missing; give an empty one)
set -e
D=$(cd "$(dirname "$0")" && pwd)
P=$1 root=$2
if [ -z "$P" ] || [ -z "$root" ] || [ ! -f "$D/$P/DEBIAN/control" ]; then
  echo "usage: stage.sh <package> <dir>" >&2; exit 2
fi
mkdir -p "$root"; chmod 755 "$root"
cp -a "$D/$P/." "$root/"
rm -rf "$root/src"
find "$root" -name __pycache__ -type d -prune -exec rm -rf {} +
case $P in
  carbonian-theme) python3 "$D/palette/gen.py" --theme-root "$root" >/dev/null ;;
esac
# a package with a file "android" carries an Android app: its APK is built into the tree (apk-build.sh; the marker itself stays out)
if [ -f "$D/$P/android" ]; then
  sh "$D/apk-build.sh" "$P" "$root"
  rm -f "$root/android"
fi
# what is a command or a maintainer script is executable, whatever mode git kept (carbonian-hwcheck came
# out 0644 in carbonian-survey 5: "permission denied" on the Dell, 02/11)
for d in usr/bin usr/sbin; do [ -d "$root/$d" ] && find "$root/$d" -type f -exec chmod 755 {} +; done
for s in preinst postinst prerm postrm config; do [ -f "$root/DEBIAN/$s" ] && chmod 755 "$root/DEBIAN/$s"; done
true
