#!/bin/sh
# Build a Rust program into an architecture-dependent .deb for one port of factory/ports.conf and
# publish it into the port's suite (docs/adr/0006; factory/README.md, "Rust"). branding/build.sh (pi2)
# and branding/publish-port.sh (the other ports) call it for every branding package with a file "rust":
#   branding/<package>/DEBIAN/control   the control; Architecture, Depends and Installed-Size are set here
#   branding/<package>/rust             one "key value" per line:
#     source  <dir>        the cargo package, relative to the repository (e.g. notebook/sixel)
#     test    <command>    optional: run in <dir> with {} replaced by the port's binary; the package
#                          is published only when it passes
#   anything else under branding/<package>/ goes into the .deb as it is.
# The binary (the cargo package's name) is built with the toolchain its rust-toolchain.toml pins
# (rustup, installed by factory/rebuild.sh and checked by factory/doctor.sh), cargo build --release
# --locked --offline, for the port's Rust target (factory/ports.sh: rust_target, rust_flags), linked by
# the port's cross gcc (ports.conf: cross), and installed to /usr/bin, with the source's README.md in
# /usr/share/doc/<package>/. Depends: libc6 (>= the newest GLIBC_ version the binary asks for), and
# libgcc-s1 when it links libgcc_s; any other library stops the build (say it in the control first).
# A foreign binary's test runs through qemu-user with the cross libc (qemu-<arch> -L /usr/<cross>).
# A version already in the suite is left alone; bump the control's Version to publish a change.
# Log: $BUILD_ROOT/logs/rust-<package>-<port>.log. The .deb: $BUILD_ROOT/work-rust/<package>/.
# RUST_DEB_OUT=<dir>: build and test, the .deb in <dir>, nothing published (a dry run by hand).
# Usage: rust-deb.sh <port> <package>
set -e
D=$(cd "$(dirname "$0")" && pwd); F=$(dirname "$D")/factory
. "$F/host.sh"; . "$F/ports.sh"
die() { echo "rust-deb.sh: $*" >&2; exit 1; }
PORT=${1:?usage: rust-deb.sh <port> <package>}; P=${2:?usage: rust-deb.sh <port> <package>}
SUITE=$(port_get $PORT suite) || die "no port $PORT in $PORTS_CONF"
A=$(port_get $PORT arch); CROSS=$(port_get $PORT cross)
[ -f $D/$P/rust ] && [ -f $D/$P/DEBIAN/control ] || die "$P: no branding/$P/rust or DEBIAN/control"
REPO=$BUILD_ROOT/carbonian/repo
export GNUPGHOME=$BUILD_ROOT/carbonian/gnupg
conf() { sed -n "s/^$1[[:space:]]\{1,\}//p" $D/$P/rust | head -1; }
SRC=$(dirname "$D")/$(conf source); TEST=$(conf test)
[ -f "$SRC/Cargo.toml" ] && [ -f "$SRC/Cargo.lock" ] || die "$P: no Cargo.toml and Cargo.lock in $SRC"
V=$(awk '/^Version:/{print $2}' $D/$P/DEBIAN/control)
if [ -z "${RUST_DEB_OUT:-}" ] && [ "$(reprepro -b $REPO --list-format '${version}' list $SUITE $P | head -1)" = "$V" ]; then
	exit 0
fi

T=$(rust_target $A) || die "no Rust target for $A (factory/ports.sh: rust_target)"
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
command -v cargo >/dev/null || die "no cargo: factory/rebuild.sh installs rustup and the pinned toolchains"
TV=$(echo $T | tr 'a-z-' 'A-Z_')
[ "$CROSS" = - ] || eval "export CARGO_TARGET_${TV}_LINKER=$CROSS-gcc"
FLAGS=$(rust_flags $A); [ -z "$FLAGS" ] || eval "export CARGO_TARGET_${TV}_RUSTFLAGS=\"\$FLAGS\""
W=$BUILD_ROOT/work-rust/$P; mkdir -p $W $BUILD_ROOT/logs
LOG=$BUILD_ROOT/logs/rust-$P-$PORT.log
NAME=$(awk -F'"' '/^\[package\]/{f=1} f && /^name[[:space:]]*=/{print $2; exit}' $SRC/Cargo.toml)
BIN=$W/$T/release/$NAME
echo "== $(date -Is) $P $V for $PORT ($T $FLAGS)" > $LOG
# cd: rustup takes the toolchain from the source's rust-toolchain.toml
(cd $SRC && cargo build --release --locked --offline --target $T --target-dir $W) >> $LOG 2>&1 || die "$P: cargo build for $T failed ($LOG)"

if [ -n "$TEST" ]; then
	run=$BIN
	if [ "$A" != "$(dpkg --print-architecture)" ]; then
		case $A in armhf) q=arm ;; arm64) q=aarch64 ;; *) q=$A ;; esac
		run=$W/run-$T
		printf '#!/bin/sh\nexec qemu-%s -L /usr/%s %s "$@"\n' $q $CROSS $BIN > $run; chmod +x $run
	fi
	cmd=$(printf '%s\n' "$TEST" | sed "s|{}|$run|g")
	echo "== test: $cmd" >> $LOG
	(cd $SRC && eval "$cmd") >> $LOG 2>&1 || die "$P: the test failed for $PORT ($LOG)"
fi

# the runtime dependencies, from the binary itself
for l in $(readelf -d $BIN | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'); do
	case $l in libc.so.*|libm.so.*|libpthread.so.*|libdl.so.*|librt.so.*|ld-linux*|libgcc_s.so.*) ;;
	*) die "$P: $BIN needs $l: add its package to rust-deb.sh's dependencies" ;; esac
done
glibc=$(readelf -V $BIN | grep -o 'GLIBC_[0-9.]*[0-9]' | sed 's/GLIBC_//' | sort -uV | tail -1)
dep="libc6 (>= ${glibc:-2.34})"
readelf -d $BIN | grep -q 'NEEDED.*\[libgcc_s' && dep="$dep, libgcc-s1"

root=$(mktemp -d); chmod 755 $root
cp -a $D/$P/. $root/; rm -f $root/rust
install -D -m755 $BIN $root/usr/bin/$NAME
[ -f $SRC/README.md ] && install -D -m644 $SRC/README.md $root/usr/share/doc/$P/README.md
c=$root/DEBIAN/control
sed -i "/^Depends:/d; /^Installed-Size:/d; s/^Architecture: .*/Architecture: $A/" $c
sed -i "/^Architecture:/a Depends: $dep\nInstalled-Size: $(du -sk --exclude=DEBIAN $root | cut -f1)" $c
out=${RUST_DEB_OUT:-$W}; mkdir -p $out
deb=$out/${P}_${V}_$A.deb
dpkg-deb --root-owner-group --build $root $deb >/dev/null
rm -rf $root
echo "== $deb: Depends: $dep" >> $LOG
[ -n "${RUST_DEB_OUT:-}" ] && { echo $deb; exit 0; }
reprepro -b $REPO includedeb $SUITE $deb
