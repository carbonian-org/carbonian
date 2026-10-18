#!/bin/bash
# Install a custom kernel tarball side by side with the stock one.
# Run as: sudo bash ~/install-kernel.sh ~/<name>.tgz
set -euo pipefail
[ "$(id -u)" -eq 0 ] || { echo "run with sudo"; exit 1; }
TGZ=${1:?usage: install-kernel.sh <tgz>}
CFG=/boot/firmware/config.txt
TMP=$(mktemp -d)
tar -C "$TMP" -xzf "$TGZ"
REL=$(ls "$TMP/lib/modules")
IMG=$(basename "$TMP"/boot/kernel7-*.img)
echo "== installing $REL"

cp -a "$CFG" "${BACKUP_DIR:-$HOME}/config.txt.before-$IMG-$(date +%Y%m%d-%H%M%S)"
install -m 755 "$TMP/boot/$IMG" "/boot/firmware/$IMG"
cp "$TMP/boot/config-$REL" "/boot/config-$REL"
rm -rf "/lib/modules/$REL"
cp -a "$TMP/lib/modules/$REL" /lib/modules/
depmod -a "$REL"
# stock DTB and overlays are kept (same source tree); study DTB saved for comparison
cp "$TMP/boot/bcm2709-rpi-2-b.dtb" "${BACKUP_DIR:-$HOME}/bcm2709-rpi-2-b.dtb.$REL"
rm -rf "$TMP"

# select kernel in the [all] section at the end of config.txt
sed -i '/^kernel=/d' "$CFG"
echo "kernel=$IMG" >> "$CFG"
tail -4 "$CFG"

echo
echo "OK. reboot to boot $REL"
echo "rollback: sudo sed -i '/^kernel=/d' $CFG && sudo reboot"
echo "if it does not boot: put the SD in a PC and delete the kernel= line from config.txt"
