#!/bin/bash
# Backports from sid for wlroots 0.20 on trixie (amd64): pixman, libdrm, wayland; then wlroots.
# Each: fetch the .dsc, version X~carbonian13+1, build-deps, dpkg-buildpackage -b, install.
set -e
W=~/pkg/bpo; mkdir -p $W; cd $W
LOG=$W/bpo.log; : > $LOG
say() { echo "== $*" | tee -a $LOG; }
fetch() {   # fetch PKG VERSION
	local p=$1 v=$2 pool=$(echo $1 | cut -c1); [ "${p#lib}" != "$p" ] && pool=$(echo $p | cut -c1-4)
	local base=https://deb.debian.org/debian/pool/main/$pool/$p
	curl -fsSLO $base/${p}_$v.dsc
	for f in $(awk '/^Files:/{f=1;next} f&&/^ /{print $3} f&&!/^ /{f=0}' ${p}_$v.dsc); do curl -fsSLO $base/$f; done
	rm -rf $p-src; dpkg-source -x ${p}_$v.dsc $p-src >/dev/null
}
bp() {   # bp PKG VERSION
	local p=$1 v=$2
	say "$p $v"
	fetch $p $v
	cd $p-src
	DEBEMAIL=carbonian@localhost DEBFULLNAME="Carbonian Build" dch -b -v "$v~carbonian13+1" -D carbonian "Rebuilt for trixie (carbonian-x86): wlroots 0.20 needs it" >/dev/null 2>&1
	sudo DEBIAN_FRONTEND=noninteractive apt-get build-dep -y -qq ./ >>$LOG 2>&1 || { say "build-dep failed: $p"; tail -20 $LOG; exit 1; }
	DEB_BUILD_OPTIONS="nocheck parallel=8" dpkg-buildpackage -b -us -uc >>$LOG 2>&1 || { say "build failed: $p"; tail -30 $LOG; exit 1; }
	cd ..
	ls ${p%-src}*_$v~carbonian13+1_*.deb 2>/dev/null | head -20 >> $LOG
}
# official trixie-backports for two of them
if ! grep -rq trixie-backports /etc/apt/sources.list /etc/apt/sources.list.d/ 2>/dev/null; then
	echo "deb http://deb.debian.org/debian trixie-backports main" | sudo tee /etc/apt/sources.list.d/backports.list >/dev/null
	sudo apt-get update -qq
fi
say "trixie-backports: wayland-protocols, libxkbcommon"
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq -t trixie-backports wayland-protocols libxkbcommon-dev >>$LOG 2>&1

bp pixman 0.46.4-1
sudo dpkg -i libpixman-1-0_0.46.4-1~carbonian13+1_amd64.deb libpixman-1-dev_0.46.4-1~carbonian13+1_amd64.deb >>$LOG 2>&1
bp libdrm 2.4.134-3
sudo dpkg -i $(ls libdrm*_2.4.134-3~carbonian13+1_*.deb | grep -v dbgsym) >>$LOG 2>&1 || sudo apt-get -f install -y -qq >>$LOG 2>&1
bp wayland 1.26.0-1
sudo dpkg -i $(ls lib*wayland*_1.26.0-1~carbonian13+1_*.deb wayland-protocols* 2>/dev/null | grep -v dbgsym | grep -v "^wayland-protocols") >>$LOG 2>&1 || sudo apt-get -f install -y -qq >>$LOG 2>&1
say "installed:"; dpkg -l libpixman-1-dev libdrm-dev libwayland-dev wayland-protocols libxkbcommon-dev | awk '/^ii/{print $2,$3}' | tee -a $LOG
say DONE
