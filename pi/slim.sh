#!/bin/bash
# Slim down Raspberry Pi 2 for headless SSH / build validation / kernel study.
# Run as: sudo bash ~/slim.sh
set -euo pipefail
[ "$(id -u)" -eq 0 ] || { echo "run with sudo"; exit 1; }

TS=$(date +%Y%m%d-%H%M%S)
BK=$HOME/backup-slim-$TS
mkdir -p "$BK"

echo "== backup -> $BK"
cp -a /boot/firmware/config.txt /boot/firmware/cmdline.txt "$BK/"
systemctl list-unit-files --no-legend > "$BK/unit-files.txt"
systemctl list-units --all --no-legend > "$BK/units.txt"
dpkg --get-selections > "$BK/dpkg-selections.txt"
systemd-analyze > "$BK/analyze-before.txt"; systemd-analyze blame > "$BK/blame-before.txt"

SERVICES="NetworkManager-wait-online.service bluetooth.service wpa_supplicant.service
rpi-eeprom-update.service avahi-daemon.service avahi-daemon.socket udisks2.service"
TIMERS="man-db.timer apt-daily-upgrade.timer apt-daily.timer"

# restore script
cat > "$BK/restore.sh" <<R
#!/bin/bash
set -e
cp -a "$BK/config.txt" "$BK/cmdline.txt" /boot/firmware/
rm -f /etc/cloud/cloud-init.disabled
systemctl enable $(echo $SERVICES $TIMERS) 2>/dev/null || true
apt-get install -y bluez bluez-firmware rpi-connect-lite || true
echo "restored; reboot to apply"
R
chmod +x "$BK/restore.sh"
chown -R "${SUDO_USER:-root}:" "$BK"

echo "== cloud-init off"
touch /etc/cloud/cloud-init.disabled

echo "== disable services/timers"
for u in $SERVICES $TIMERS; do systemctl disable --now "$u" 2>&1 | sed "s/^/  /" || true; done

echo "== purge unused packages"
DEBIAN_FRONTEND=noninteractive apt-get purge -y bluez bluez-firmware rpi-connect-lite

echo "== config.txt"
CFG=/boot/firmware/config.txt
sed -i 's/^disable_splash=0/disable_splash=1/' "$CFG"
grep -q '^boot_delay=' "$CFG" || sed -i '0,/^\[pi2\]/s//boot_delay=0\n[pi2]/' "$CFG"
grep -vE '^\s*(#|$)' "$CFG"

echo "== cmdline: keep HDMI console from blanking"
CMD=/boot/firmware/cmdline.txt
grep -q 'consoleblank=' "$CMD" || sed -i '1s/$/ consoleblank=0/' "$CMD"
cat "$CMD"

echo
echo "OK. backup + restore: $BK/restore.sh"
echo "now: sudo reboot"
