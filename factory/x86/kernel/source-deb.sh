#!/bin/bash
# shellcheck disable=SC2086  # paths from host.sh, without spaces (/srv/build)
# source-deb.sh IMAGE_DEB OUTDIR: the source of a Carbonian x86 kernel as packages, beside its image (the user, 02/11:
# the archive's kernel stays generic; optimised kernels are built on each machine, from this).
#   linux-source-<release>   (Architecture: all) /usr/src/linux-source-<release>.tar.xz, kernel.org's tarball exactly as
#                            follow.sh checked it against kernel.org's sha256sums, and /usr/src/linux-source-<release>/
#                            with the image's exact .config (from its /boot/config-<release>), config.carbonian and a
#                            README on building a kernel of one's own from it
#   linux-source-carbonian   the metapackage: always the newest
# Both at the image's version. follow.sh calls it after each build; by hand for a kernel already published:
#   source-deb.sh /srv/build/kernel-x86/linux-image-7.3.1-carbonian_7.3.1-1carbonian1_amd64.deb DIR
set -euo pipefail
HERE=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
# shellcheck source=../../host.sh
. "$HERE/../../host.sh"
img=${1:?usage: source-deb.sh IMAGE_DEB OUTDIR}; out=${2:?usage: source-deb.sh IMAGE_DEB OUTDIR}
pkg=$(dpkg-deb -f "$img" Package)           # linux-image-7.3.1-carbonian
rel=${pkg#linux-image-}                      # 7.3.1-carbonian
want=$(dpkg-deb -f "$img" Version)           # 7.3.1-1carbonian1
V=${rel%-carbonian}                          # 7.3.1
tarball=$BUILD_ROOT/kernel-x86/src/linux-$V.tar.xz
[ -f "$tarball" ] || { echo "source-deb.sh: no $tarball (follow.sh keeps kernel.org's tarballs there)" >&2; exit 1; }
mkdir -p "$out"
r=$(mktemp -d); trap 'rm -rf "$r"' EXIT
d=$r/usr/src/linux-source-$rel
mkdir -p "$d" "$r/DEBIAN" "$r/usr/share/doc/linux-source-$rel"
cp "$tarball" "$r/usr/src/linux-source-$rel.tar.xz"
dpkg-deb --fsys-tarfile "$img" | tar xO "./boot/config-$rel" > "$d/config"
[ -s "$d/config" ] || { echo "source-deb.sh: no /boot/config-$rel in $img" >&2; exit 1; }
cp "$HERE/config.carbonian" "$d/config.carbonian"
sha=$(sha256sum < "$tarball" | cut -d' ' -f1)
cat > "$d/README" <<EOF
Carbonian's x86-64 kernel $rel ($want): the source it was built from.

  /usr/src/linux-source-$rel.tar.xz   kernel.org's linux-$V.tar.xz, unchanged (sha256 $sha)
  config                              the exact .config of linux-image-$rel: Debian's own config of
                                      trixie's newest kernel, made new by olddefconfig, plus config.carbonian
  config.carbonian                    Carbonian's changes to it (the factory's factory/x86/kernel)

The archive's kernel is generic (every x86-64 CPU, every driver Debian builds). A kernel of one's own,
for this machine only, is built from the same source and config:

  sudo apt install build-essential bc bison flex libssl-dev libelf-dev libdw-dev dwarves rsync kmod cpio debhelper
  tar xf /usr/src/linux-source-$rel.tar.xz && cd linux-$V
  cp /usr/src/linux-source-$rel/config .config
  # optional, this machine only: the modules it has loaded (plug in what it uses first), and/or its CPU
  #   make localmodconfig
  #   scripts/config --enable X86_NATIVE_CPU      (-march=native: it may not boot on another CPU)
  scripts/config --set-str LOCALVERSION -carbonian-local
  make olddefconfig
  make -j\$(nproc) bindeb-pkg
  sudo apt install ../linux-image-$V-carbonian-local_*.deb ../linux-headers-$V-carbonian-local_*.deb

Its modules are signed with a key made for that build; on a Secure Boot machine the kernel image must also
be signed with a key the firmware or shim accepts (a MOK), as for any kernel of one's own.
EOF
cp "$d/README" "$r/usr/share/doc/linux-source-$rel/README"
cat > "$r/DEBIAN/control" <<EOF
Package: linux-source-$rel
Version: $want
Architecture: all
Maintainer: Carbonian Build <carbonian@localhost>
Section: kernel
Priority: optional
Depends: xz-utils
Suggests: build-essential, bc, bison, flex, libssl-dev, libelf-dev, libdw-dev, dwarves, debhelper
Installed-Size: $(du -sk --exclude=DEBIAN "$r" | cut -f1)
Description: source of Carbonian's x86-64 kernel $rel
 kernel.org's linux-$V tarball, unchanged, with the exact configuration of
 linux-image-$rel (Debian's config plus Carbonian's changes), to build a kernel
 of one's own for a machine (its modules only, its CPU) from what the archive's
 generic kernel is made of. /usr/src/linux-source-$rel/README says how.
EOF
dpkg-deb --root-owner-group -Zxz -z0 --build "$r" "$out/linux-source-${rel}_${want}_all.deb" >/dev/null
m=$r/meta; mkdir -p "$m/DEBIAN"
cat > "$m/DEBIAN/control" <<EOF
Package: linux-source-carbonian
Version: $want
Architecture: all
Maintainer: Carbonian Build <carbonian@localhost>
Depends: linux-source-$rel (= $want)
Section: kernel
Priority: optional
Description: source of Carbonian's x86-64 kernel (the newest)
 Always depends on the source package of the newest linux-image-carbonian.
EOF
dpkg-deb --root-owner-group --build "$m" "$out/linux-source-carbonian_${want}_all.deb" >/dev/null
echo "$out/linux-source-${rel}_${want}_all.deb"
echo "$out/linux-source-carbonian_${want}_all.deb"
