#!/bin/sh
# Build a Rust program into an architecture-dependent .deb for one port of factory/ports.conf and
# publish it into the port's suite (docs/adr/0006; factory/README.md, "Rust"). branding/build.sh (pi2)
# and branding/publish-port.sh (the other ports) call it for every branding package with a file "rust":
#   branding/<package>/DEBIAN/control   the control; Architecture and Installed-Size are set here, and the
#                          binary's libc (and libgcc) put before the Depends the control names (the packages
#                          of what it opens at run time: libvulkan1, libwayland-client0...)
#   branding/<package>/rust             one "key value" per line:
#     source  <dir>        the cargo package, relative to the repository (e.g. notebook/sixel), a member of
#                          the repository's Cargo workspace (Cargo.toml at its root): the workspace's one
#                          Cargo.lock pins every crate, the same version for every program and every port;
#                          nothing is vendored in the repository. The crates come into the
#                          factory's one cargo cache (~/.cargo/registry, shared by every package: a version is
#                          there once) by `cargo fetch --locked --target <the port's>` (the only step that
#                          reaches the network; crates of other targets, windows-sys and the like, never come)
#     fetch   <url> <sha256>   in place of source: a program from upstream, its release tarball (checked
#                          against the sha256), unpacked once into $BUILD_ROOT/src-rust/<package>/<file>/
#                          with its crates vendored there (cargo vendor --locked: the only step that
#                          reaches the network; the build itself stays offline). The toolchain is the
#                          one branding/<package>/rust-toolchain.toml pins (it replaces upstream's).
#                          The vendored tree is a cache: a fresh factory makes it again from the pins.
#     bin     <name>       optional: the binary, when it is not the cargo package's name (skim: sk); several lines,
#                          several binaries of one package (carbonian-widget: a program each, not one multi-call
#                          binary), each built, tested ({} each in turn), checked and put in /usr/bin
#     profile <name>       optional: the cargo profile (default release; the workspace's Cargo.toml has them,
#                          e.g. release-unwind for a program that catches its panics)
#     install <path> <dest> [<mode>]   optional, any number: a file of the source into the .deb (dest
#                          relative to /; a dest ending in .gz is gzipped, as man pages are)
#     arches  <arch>...    optional: the only architectures it is built for (carbonian-scx: amd64; sched_ext and its BPF
#                          schedulers are for the PC); on another port the package is skipped, quietly
#     test    <command>    optional: run in <dir> with {} replaced by the port's binary; the package
#                          is published only when it passes
#   anything else under branding/<package>/ (but rust-toolchain.toml) goes into the .deb as it is.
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
ARCHES=$(conf arches)
if [ -n "$ARCHES" ]; then case " $ARCHES " in *" $A "*) ;; *) exit 0 ;; esac; fi
TEST=$(conf test); FETCH=$(conf fetch); PROF=$(conf profile); PROF=${PROF:-release}
V=$(awk '/^Version:/{print $2}' $D/$P/DEBIAN/control)
if [ -z "${RUST_DEB_OUT:-}" ] && [ "$(reprepro -b $REPO --list-format '${version}' list $SUITE $P | head -1)" = "$V" ]; then
	exit 0
fi
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
command -v cargo >/dev/null || die "no cargo: factory/rebuild.sh installs rustup and the pinned toolchains"

if [ -n "$FETCH" ]; then
	set -- $FETCH; url=$1; sum=$2; file=$(basename "$url")
	[ -n "$sum" ] && [ -f $D/$P/rust-toolchain.toml ] || die "$P: fetch needs <url> <sha256> and branding/$P/rust-toolchain.toml"
	SRC=$BUILD_ROOT/src-rust/$P/${file%.tar.*}
	if [ ! -f $SRC/.vendored ] || ! cmp -s $D/$P/rust-toolchain.toml $SRC/rust-toolchain.toml; then
		mkdir -p $BUILD_ROOT/src-rust/$P; tmp=$(mktemp -d $BUILD_ROOT/src-rust/$P/.new.XXXXXX)
		[ -f $BUILD_ROOT/src-rust/$P/$file ] || curl -fsSL -o $tmp/$file "$url" || die "$P: cannot fetch $url"
		[ -f $tmp/$file ] && mv $tmp/$file $BUILD_ROOT/src-rust/$P/$file
		echo "$sum  $BUILD_ROOT/src-rust/$P/$file" | sha256sum -c --quiet || die "$P: $file does not match its sha256"
		tar -xf $BUILD_ROOT/src-rust/$P/$file -C $tmp --strip-components=1
		cp $D/$P/rust-toolchain.toml $tmp/rust-toolchain.toml
		mkdir -p $tmp/.cargo
		(cd $tmp && cargo vendor --locked --versioned-dirs vendor > .cargo/config.toml) 2>$tmp/.vendor.log ||
			die "$P: cargo vendor failed ($(tail -1 $tmp/.vendor.log))"
		touch $tmp/.vendored; rm -rf $SRC; mv $tmp $SRC
		# an older release's tree and tarball go (the vendored crates are large)
		for o in $BUILD_ROOT/src-rust/$P/*; do [ "$o" = $SRC ] || [ "$o" = $BUILD_ROOT/src-rust/$P/$file ] || rm -rf "$o"; done
	fi
else
	SRC=$(dirname "$D")/$(conf source)
	# the workspace's lock, at the repository's root (a member has none of its own)
	[ -f "$(dirname "$D")/Cargo.lock" ] || die "$P: no Cargo.lock at the repository's root (the workspace's)"
fi
[ -f "$SRC/Cargo.toml" ] || die "$P: no Cargo.toml in $SRC"
if [ -n "$FETCH" ]; then [ -f "$SRC/Cargo.lock" ] || die "$P: no Cargo.lock in $SRC (upstream's)"
else [ ! -f "$SRC/Cargo.lock" ] || die "$P: $SRC has a Cargo.lock of its own: the workspace's, at the root, pins its crates"; fi

T=$(rust_target $A) || die "no Rust target for $A (factory/ports.sh: rust_target)"
TV=$(echo $T | tr 'a-z-' 'A-Z_')
# the linker, and the C compiler of crates with C in them (cc-rs: mimalloc in skim)
[ "$CROSS" = - ] || eval "export CARGO_TARGET_${TV}_LINKER=$CROSS-gcc CC_$(echo $T | tr - _)=$CROSS-gcc"
FLAGS=$(rust_flags $A); [ -z "$FLAGS" ] || eval "export CARGO_TARGET_${TV}_RUSTFLAGS=\"\$FLAGS\""
# a crate that finds a C library through pkg-config (carbonian-link's libusb1-sys) looks in the port's multiarch directory when
# cross-compiling: the factory host carries the -dev packages of the ports' architectures (multiarch; host/packages.txt)
[ "$CROSS" = - ] || export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR=/usr/lib/$CROSS/pkgconfig:/usr/share/pkgconfig
W=$BUILD_ROOT/work-rust/$P; mkdir -p $W $BUILD_ROOT/logs
LOG=$BUILD_ROOT/logs/rust-$P-$PORT.log
NAMES=$(sed -n 's/^bin[[:space:]]\{1,\}//p' $D/$P/rust)
[ -n "$NAMES" ] || NAMES=$(awk -F'"' '/^\[package\]/{f=1} f && /^name[[:space:]]*=/{print $2; exit}' $SRC/Cargo.toml)
BINFLAGS=$(for n in $NAMES; do printf ' --bin %s' $n; done)
echo "== $(date -Is) $P $V for $PORT ($T $FLAGS)" > $LOG
# cd: rustup takes the toolchain from the source's rust-toolchain.toml
# the crates the lock pins, for this target only, into the factory's cargo cache (a fetched source: already vendored)
(cd $SRC && cargo fetch --locked --target $T) >> $LOG 2>&1 || die "$P: cargo fetch for $T failed ($LOG)"
(cd $SRC && cargo build --profile $PROF --locked --offline --target $T --target-dir $W $BINFLAGS) >> $LOG 2>&1 || die "$P: cargo build for $T failed ($LOG)"

for NAME in $NAMES; do
	BIN=$W/$T/$PROF/$NAME
	[ -n "$TEST" ] || break
	run=$BIN
	if [ "$A" != "$(dpkg --print-architecture)" ]; then
		case $A in armhf) q=arm ;; arm64) q=aarch64 ;; *) q=$A ;; esac
		run=$W/run-$T-$NAME
		printf '#!/bin/sh\nexec qemu-%s -L /usr/%s %s "$@"\n' $q $CROSS $BIN > $run; chmod +x $run
	fi
	cmd=$(printf '%s\n' "$TEST" | sed "s|{}|$run|g")
	echo "== test: $cmd" >> $LOG
	(cd $SRC && eval "$cmd") >> $LOG 2>&1 || die "$P: the test failed for $PORT ($LOG)"
done

# the runtime dependencies, from the binaries themselves (the newest glibc any of them asks for). A library beyond libc and
# libgcc is accepted when its package (dpkg -S on this host: the name is the same on every architecture) is one the control's
# Depends names (carbonian-link: libusb-1.0-0, libudev1); any other stops the build
named=" $(sed -n 's/^Depends:[[:space:]]*//p' $D/$P/DEBIAN/control | tr ',|' '\n\n' | sed 's/^[[:space:]]*//; s/[[:space:](].*//' | tr '\n' ' ') "
glibc=; gcc=
for NAME in $NAMES; do
	BIN=$W/$T/$PROF/$NAME
	for l in $(readelf -d $BIN | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'); do
		case $l in libc.so.*|libm.so.*|libpthread.so.*|libdl.so.*|librt.so.*|ld-linux*|libgcc_s.so.*) ;;
		*) lp=$(dpkg -S "*/$l" 2>/dev/null | head -1 | cut -d: -f1)
		   case $named in *" ${lp:-?} "*) ;; *) die "$P: $BIN needs $l (${lp:-no package on this host}): name its package in DEBIAN/control's Depends" ;; esac ;;
		esac
	done
	glibc=$( (echo $glibc; readelf -V $BIN | grep -o 'GLIBC_[0-9.]*[0-9]' | sed 's/GLIBC_//') | sort -uV | tail -1)
	readelf -d $BIN | grep -q 'NEEDED.*\[libgcc_s' && gcc=yes
done
dep="libc6 (>= ${glibc:-2.34})"
[ -z "$gcc" ] || dep="$dep, libgcc-s1"

root=$(mktemp -d); chmod 755 $root
cp -a $D/$P/. $root/; rm -f $root/rust $root/rust-toolchain.toml
for NAME in $NAMES; do install -D -m755 $W/$T/$PROF/$NAME $root/usr/bin/$NAME; done
[ -f $SRC/README.md ] && install -D -m644 $SRC/README.md $root/usr/share/doc/$P/README.md
sed -n 's/^install[[:space:]]\{1,\}//p' $D/$P/rust | while read -r from to mode; do
	[ -f "$SRC/$from" ] || die "$P: install: no $from in the source"
	case $to in
	*.gz) mkdir -p $root/$(dirname $to); gzip -9nc "$SRC/$from" > $root/$to; chmod ${mode:-644} $root/$to ;;
	*) install -D -m${mode:-644} "$SRC/$from" $root/$to ;;
	esac
done
# as installed, whatever the checkout's umask (the PC's is 002: /etc and man pages came out rw-rw-r--,
# carbonian-keyboard 13.0+carbonian5 among them), and man pages gzipped as Debian's are
chmod -R go-w $root
[ ! -d $root/usr/share/man ] || find $root/usr/share/man -type f ! -name '*.gz' -exec gzip -9n {} +
c=$root/DEBIAN/control
named=$(sed -n 's/^Depends:[[:space:]]*//p' $c)
[ -z "$named" ] || dep="$dep, $named"
sed -i "/^Depends:/d; /^Installed-Size:/d; s/^Architecture: .*/Architecture: $A/" $c
sed -i "/^Architecture:/a Depends: $dep\nInstalled-Size: $(du -sk --exclude=DEBIAN $root | cut -f1)" $c
out=${RUST_DEB_OUT:-$W}; mkdir -p $out
deb=$out/${P}_${V}_$A.deb
dpkg-deb --root-owner-group --build $root $deb >/dev/null
rm -rf $root
echo "== $deb: Depends: $dep" >> $LOG
[ -n "${RUST_DEB_OUT:-}" ] && { echo $deb; exit 0; }
reprepro -b $REPO includedeb $SUITE $deb
