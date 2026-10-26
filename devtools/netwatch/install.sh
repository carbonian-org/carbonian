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

# Debian packages used: python3 only. python3-cryptography (optional) lets it read the server name of QUIC.
python3 -c 'import cryptography' 2>/dev/null || echo "note: python3-cryptography is not installed: QUIC (UDP 443) server names will be unknown"

$S install -d -m755 "$LIB"
$S install -m644 netwatchlib.py "$LIB/netwatchlib.py"
$S install -m755 carbonian-netwatchd "$LIB/carbonian-netwatchd"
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
