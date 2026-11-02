#!/bin/sh
# Installs carbonian-netwatch under /usr/local. Needs root (it uses sudo). It does NOT enable
# the service at boot and does not start it: that is the user's choice
# (sudo systemctl enable carbonian-netwatch; carbonian-netwatch start).
# Uninstall: sh install.sh --remove   (the log is kept)
set -eu
cd "$(dirname "$0")"
S=""; [ "$(id -u)" -eq 0 ] || S=sudo
LIB=/usr/local/lib/carbonian-netwatch

if [ "${1:-}" = "--remove" ]; then
    $S systemctl disable --now carbonian-netwatch.service 2>/dev/null || true
    $S rm -rf "$LIB" /usr/local/bin/carbonian-netwatch /etc/systemd/system/carbonian-netwatch.service \
        /usr/local/share/man/man1/carbonian-netwatch.1 /usr/local/share/man/man8/carbonian-netwatchd.8 \
        /usr/local/share/man/man5/netwatch.conf.5
    $S systemctl daemon-reload
    echo "removed (the log in /var/log/carbonian-netwatch and /etc/carbonian/netwatch.conf are kept)"
    exit 0
fi

# The daemon is Rust (netwatchd/): built here when the binary is missing or older than its sources.
# The command needs python3 only.
# It is a member of the repository's Cargo workspace: the root's Cargo.lock and target/; profile release-unwind
# (it catches a bad packet's panic and goes on).
BIN=../../target/release-unwind/carbonian-netwatchd
if [ ! -x "$BIN" ] || [ -n "$(find netwatchd/src netwatchd/Cargo.toml ../../Cargo.lock ../../Cargo.toml -newer "$BIN" 2>/dev/null | head -n1)" ]; then
    command -v cargo >/dev/null || { echo "cargo is missing: install Rust (README.md, \"The daemon in Rust\")" >&2; exit 1; }
    (cd netwatchd && cargo build --profile release-unwind --locked)
fi

$S install -d -m755 "$LIB"
$S install -m644 netwatchlib.py "$LIB/netwatchlib.py"
$S install -m755 "$BIN" "$LIB/carbonian-netwatchd"
$S install -m755 carbonian-netwatch /usr/local/bin/carbonian-netwatch
$S install -m644 carbonian-netwatch.service /etc/systemd/system/carbonian-netwatch.service
$S install -d -m755 /etc/carbonian
[ -e /etc/carbonian/netwatch.conf ] || $S install -m644 netwatch.conf /etc/carbonian/netwatch.conf
$S install -d -m755 /usr/local/share/man/man1 /usr/local/share/man/man5 /usr/local/share/man/man8
$S install -m644 man/carbonian-netwatch.1 /usr/local/share/man/man1/
$S install -m644 man/carbonian-netwatchd.8 /usr/local/share/man/man8/
$S install -m644 man/netwatch.conf.5 /usr/local/share/man/man5/
$S systemctl daemon-reload
echo "installed. Not enabled at boot, not started."
echo "  carbonian-netwatch start     # now"
echo "  sudo systemctl enable carbonian-netwatch   # at every boot (your choice)"
