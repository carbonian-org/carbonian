#!/bin/bash
# Build /srv/build/xgcc: native x86-64 arm-linux-gnueabihf toolchain bundle + wrappers for the armhf chroot
. "$(dirname "$(readlink -f "$0")")/host.sh"
exec > $BUILD_ROOT/logs/xgcc-bundle.log 2>&1
set -e
X=$BUILD_ROOT/xgcc; R=$X/opt/xgcc; sudo rm -rf $X; mkdir -p $R/lib64
PKGS="cpp-14-arm-linux-gnueabihf gcc-14-arm-linux-gnueabihf g++-14-arm-linux-gnueabihf gcc-14-cross-base binutils-arm-linux-gnueabihf libgcc-14-dev-armhf-cross libstdc++-14-dev-armhf-cross libgcc-s1-armhf-cross libstdc++6-armhf-cross"
for p in $PKGS; do dpkg -L $p 2>/dev/null; done | sort -u | while read f; do [ -f "$f" -o -L "$f" ] && { mkdir -p "$R$(dirname "$f")"; cp -a "$f" "$R$f"; }; done
echo "arquivos copiados: $(find $R -type f | wc -l) | $(du -sh $R | cut -f1)"
find $R -type f -size +1k | while read f; do readelf -h "$f" 2>/dev/null | grep -q 'X86-64' && echo "$f" || true; done > $X/x86-elfs.txt
echo "ELFs x86: $(wc -l < $X/x86-elfs.txt)"
while read f; do ldd "$f" 2>/dev/null || true; done < $X/x86-elfs.txt | awk '/=> \//{print $3}' | sort -u > $X/x86-libs.txt
while read l; do cp -L "$l" $R/lib64/; done < $X/x86-libs.txt
while read f; do patchelf --set-rpath /opt/xgcc/lib64 "$f"; done < $X/x86-elfs.txt
cp -L /lib64/ld-linux-x86-64.so.2 $X/ld-linux-x86-64.so.2
echo "libs x86 ($(ls $R/lib64 | wc -l)): $(ls $R/lib64 | tr '\n' ' ')"
mkdir -p $X/usr/local/bin
for t in gcc g++ cpp; do
  for n in $t $t-14 arm-linux-gnueabihf-$t arm-linux-gnueabihf-$t-14; do
    printf '#!/bin/sh\n# native x86-64 cross %s (see /opt/xgcc)\nLD_LIBRARY_PATH=/opt/xgcc/lib64 exec /opt/xgcc/usr/bin/arm-linux-gnueabihf-%s-14 "$@"\n' "$t" "$t" > $X/usr/local/bin/$n
  done
done
ln -sf gcc $X/usr/local/bin/cc; ln -sf g++ $X/usr/local/bin/c++
chmod 755 $X/usr/local/bin/*
echo "wrappers: $(ls $X/usr/local/bin | tr '\n' ' ')"
echo DONE
