#!/bin/bash
# A persistent armhf chroot for quick builds of Carbonian's own C code (the shell, gears...) while
# working on the Pi: the baked factory chroot (native cross gcc behind the armhf one), the build
# dependencies installed once, then each build is a meson compile of the tree passed in. The
# packages that ship still come from build-native.sh (sbuild); this is only the edit loop.
#   devchroot.sh setup <source-dir>...     unpack the chroot, install the dirs' Build-Depends
#   devchroot.sh build <source-dir> [out]  compile it (meson, release), copy the binaries to out
set -e
B=/srv/build; C=$B/chroots/dev
case $1 in
setup)
	shift
	if [ ! -d $C/usr ]; then
		sudo mkdir -p $C && sudo tar -xf $B/chroots/raspbian-trixie-armhf-baked.tar -C $C
	fi
	mountpoint -q $C/proc || sudo mount -t proc proc $C/proc
	echo "deb [trusted=yes] http://127.0.0.1:8088/ ./" | sudo tee $C/etc/apt/sources.list >/dev/null
	sudo rm -f $C/etc/apt/sources.list.d/*
	sudo chroot $C apt-get update -q >/dev/null
	for d in "$@"; do
		deps=$(sed -n '/^Build-Depends:/,/^[A-Z]/p' "$d/debian/control" | sed '1s/^Build-Depends://; $d' |
			tr ',' '\n' | sed 's/([^)]*)//g; s/\[.*\]//g; s/|.*//' | tr -d ' \t' | grep -v '^$' | grep -v debhelper-compat)
		sudo chroot $C apt-get install -y -q --no-install-recommends $deps ninja-build >/dev/null
		echo "$d: $(echo $deps | wc -w) build dependencies in"
	done ;;
build)
	src=$(cd "$2" && pwd); name=$(basename "$src"); out=${3:-$B/work/dev}
	mountpoint -q $C/proc || sudo mount -t proc proc $C/proc
	sudo mkdir -p $C/build && sudo rsync -a --delete --exclude .git --exclude debian "$src/" $C/build/$name/
	sudo chroot $C sh -c "cd /build/$name && { [ -d out ] || meson setup out --buildtype=release >/dev/null; } && ninja -C out" | tail -1
	mkdir -p "$out"
	find $C/build/$name/out -maxdepth 1 -type f -executable -exec cp {} "$out/" \;
	ls "$out" ;;
*) echo "usage: $0 setup <dir>... | build <dir> [out]"; exit 1 ;;
esac
