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
  # the map lives in map/ (one source for the program, its data and its manual pages): the package is only its control file
  carbonian-map)
    M=$(dirname "$D")/map
    install -D -m755 "$M/carbonian-map" "$root/usr/bin/carbonian-map"
    mkdir -p "$root/usr/share/carbonian/map" "$root/etc/carbonian" "$root/usr/share/man/man1" "$root/usr/share/man/man5"
    cp "$M"/data/* "$root/usr/share/carbonian/map/"
    cp "$M/etc/carbonian/map.conf" "$root/etc/carbonian/map.conf"
    gzip -9n -c "$M/man/carbonian-map.1" > "$root/usr/share/man/man1/carbonian-map.1.gz"
    gzip -9n -c "$M/man/map.conf.5" > "$root/usr/share/man/man5/map.conf.5.gz"
    ;;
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
# every script it installs parses (sh -n, bash -n, Python's parser): carbonian-screen 13.0+carbonian2 shipped a `;;` lost in a
# comment and every command failed (03/11, the Dell). A package that does not parse is not built.
bad=
for f in $(find "$root/usr/bin" "$root/usr/sbin" "$root/usr/lib/carbonian" "$root/etc" "$root/DEBIAN" -type f 2>/dev/null); do
  case $(head -c 64 "$f" | head -1) in
    '#!/bin/sh'*|'#!/usr/bin/sh'*|'#!/usr/bin/env sh'*|'#!/bin/dash'*) err=$(sh -n "$f" 2>&1) || : ;;
    '#!/bin/bash'*|'#!/usr/bin/bash'*|'#!/usr/bin/env bash'*) err=$(bash -n "$f" 2>&1) || : ;;
    '#!/usr/bin/python3'*|'#!/usr/bin/env python3'*) err=$(python3 -I -c 'import ast,sys; ast.parse(open(sys.argv[1],"rb").read(), sys.argv[1])' "$f" 2>&1 | tail -1) ;;
    *) continue ;;
  esac
  [ -z "$err" ] || { echo "stage.sh: $P: ${f#"$root"/} does not parse: $err" >&2; bad=1; }
done
[ -z "$bad" ] || exit 1
true
