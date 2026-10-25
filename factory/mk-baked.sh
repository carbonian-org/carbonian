#!/bin/bash
# Build the baked sbuild chroot tarball: local mirror only, common build-deps preinstalled,
# unsafe-io dpkg, Cortex-A7 buildflags, native x86-64 cross gcc wrappers.
. "$(dirname "$(readlink -f "$0")")/host.sh"
exec > $BUILD_ROOT/logs/baked.log 2>&1
set -ex
B=$BUILD_ROOT; C=$B/tmp/baked; OUT=$B/chroots/raspbian-trixie-armhf-baked.tar
sudo rm -rf $C; mkdir -p $C
sudo tar -C $C -xf $B/chroots/raspbian-trixie-armhf.tar
echo 'deb [trusted=yes] http://127.0.0.1:8088 ./' | sudo tee $C/etc/apt/sources.list >/dev/null
sudo rm -f $C/etc/apt/sources.list.d/*
echo 'force-unsafe-io' | sudo tee $C/etc/dpkg/dpkg.cfg.d/02unsafe-io >/dev/null
printf 'Acquire::Languages "none";\nAPT::Install-Recommends "false";\n' | sudo tee $C/etc/apt/apt.conf.d/90build >/dev/null
for v in CFLAGS CXXFLAGS OBJCFLAGS OBJCXXFLAGS FFLAGS FCFLAGS; do echo "APPEND $v -mcpu=cortex-a7 -mfpu=neon-vfpv4 -mfloat-abi=hard"; done | sudo tee -a $C/etc/dpkg/buildflags.conf >/dev/null
sudo chroot $C apt-get update -q
n=$(wc -l < $B/all-sources.txt)
awk -v n=$n '$1>=n*0.10{print $2}' $B/deps/freq.txt > $B/deps/baked-preinstall.txt
sudo chroot $C apt-get install -y -q $(cat $B/deps/baked-preinstall.txt)
sudo chroot $C apt-get clean
# native cross toolchain
sudo cp -a $B/xgcc/opt $C/
sudo cp -a $B/xgcc/usr/local/bin/. $C/usr/local/bin/
sudo mkdir -p $C/lib64 && sudo cp $B/xgcc/ld-linux-x86-64.so.2 $C/lib64/
sudo chroot $C sh -c 'command -v gcc; gcc --version | head -1; dpkg-buildflags --get CFLAGS; dpkg -l | grep -c ^ii'
sudo tar -C $C -cf $OUT .
sudo chown "$(id -un):" $OUT; sudo rm -rf $C
ls -lh $OUT
echo DONE
