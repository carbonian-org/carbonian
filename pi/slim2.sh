#!/bin/bash
# Round 2: static IP via systemd-networkd (drop NetworkManager), zram-only swap, skip vfat fsck.
# Run as: sudo bash ~/slim2.sh
set -euo pipefail
[ "$(id -u)" -eq 0 ] || { echo "run with sudo"; exit 1; }

IP=${IP:-192.168.1.50/24}
GW=${GW:-192.168.1.1}
DNS=${DNS:-192.168.1.1}

TS=$(date +%Y%m%d-%H%M%S)
BK=$HOME/backup-slim2-$TS
mkdir -p "$BK/netplan"

echo "== backup -> $BK"
cp -a /etc/fstab "$BK/"
cp -a /etc/rpi/swap.conf "$BK/" 2>/dev/null || true
cp -aL /etc/resolv.conf "$BK/resolv.conf"
ls -l /etc/resolv.conf > "$BK/resolv.conf.ls"
cp -a /etc/netplan/. "$BK/netplan/"
cp -a /etc/NetworkManager "$BK/NetworkManager"
systemd-analyze > "$BK/analyze-before.txt"; systemd-analyze blame > "$BK/blame-before.txt"

cat > "$BK/restore.sh" <<R
#!/bin/bash
set -e
cp -a "$BK/fstab" /etc/fstab
[ -f "$BK/swap.conf" ] && cp -a "$BK/swap.conf" /etc/rpi/swap.conf
cp -a "$BK/netplan/." /etc/netplan/
rm -f /etc/systemd/network/10-eth0.network
systemctl disable systemd-networkd.service systemd-networkd.socket || true
systemctl unmask systemd-networkd-wait-online.service || true
systemctl enable NetworkManager.service NetworkManager-dispatcher.service
rm -f /etc/resolv.conf; cp -a "$BK/resolv.conf" /etc/resolv.conf
echo "restored; reboot to apply"
R
chmod +x "$BK/restore.sh"

echo "== systemd-networkd static $IP"
mkdir -p /etc/systemd/network
cat > /etc/systemd/network/10-eth0.network <<N
[Match]
Name=eth0

[Network]
Address=$IP
Gateway=$GW
DNS=$DNS
LinkLocalAddressing=no
IPv6AcceptRA=no
N

# netplan files are NM-rendered; move them out so nothing regenerates NM config
rm -f /etc/netplan/*.yaml   # originals already saved in $BK/netplan

# static resolv.conf (no resolved installed)
rm -f /etc/resolv.conf
printf 'nameserver %s\n' "$DNS" > /etc/resolv.conf

systemctl disable NetworkManager.service NetworkManager-dispatcher.service NetworkManager-wait-online.service 2>&1 | sed 's/^/  /'
systemctl enable systemd-networkd.service 2>&1 | sed 's/^/  /'
systemctl mask systemd-networkd-wait-online.service 2>&1 | sed 's/^/  /'

echo "== swap: zram only (no swap file / loop / resize)"
mkdir -p /etc/rpi
cat > /etc/rpi/swap.conf <<S
[Main]
Mechanism=zram
S

echo "== fstab: skip fsck on /boot/firmware"
sed -i -E 's#^(PARTUUID=[^ ]+-01\s+/boot/firmware\s+vfat\s+\S+\s+[0-9]+\s+)2#\10#' /etc/fstab
cat /etc/fstab

chown -R "${SUDO_USER:-root}:" "$BK"
echo
echo "OK. restore: sudo bash $BK/restore.sh"
echo "now: sudo reboot   (if SSH does not return: log in on HDMI tty1 and run restore)"
