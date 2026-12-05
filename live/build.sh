#!/bin/sh
# Build the Carbonian live ISO here (root): fetch the archive key, then lb clean / config / build.
#   local.env     (untracked) CARBONIAN_ARCHIVE: where the build itself gets packages, e.g. the LAN
#   local.ssh.pub (untracked) a test image reachable at once: openssh-server and hyperv-daemons (a
#                 Hyper-V host sees the address) go in, and this public key is the live user's only
#                 way in over ssh (/etc/skel/.ssh/authorized_keys). Never for an image handed out.
# The image always points at https://deb.carbonian.org (public since 18/11/2026), so it upgrades from
# anywhere.
#
# The archive key: live-build wants it loose (config/archives/*.key.*, into trusted.gpg.d), for the build
# and for the image's source too: its installer stage runs apt on the image's sources inside a copy of
# the bare bootstrap, where carbonian-release (and its keyring) is not, so a signed-by source fails
# there (04/12: "Failed to parse keyring"). The live system fixes itself at every boot instead
# (config/includes.chroot/usr/lib/live/config/1200-carbonian-apt): signed-by, and the loose key gone.
set -e
cd "$(dirname "$0")"
[ -f local.env ] && . ./local.env
PUBLIC=https://deb.carbonian.org
URL=${CARBONIAN_ARCHIVE:-$PUBLIC}
curl -fsSL "$URL/carbonian.asc" -o config/archives/carbonian.key.chroot
cp config/archives/carbonian.key.chroot config/archives/carbonian.key.binary
echo "deb $URL carbonian-x86 main" > config/archives/carbonian.list.chroot
echo "deb $PUBLIC carbonian-x86 main" > config/archives/carbonian.list.binary
# what the private-archive days left behind: a login has no place in an image handed out
rm -f config/archives/carbonian.auth.chroot config/archives/carbonian.auth.binary \
	config/includes.chroot/etc/apt/auth.conf.d/carbonian.conf \
	config/includes.chroot_before_packages/etc/apt/auth.conf.d/carbonian.conf
# a test image reachable over ssh (local.ssh.pub): the packages and the key, or neither
L=config/package-lists/local-ssh.list.chroot; K=config/includes.chroot/etc/skel/.ssh
if [ -f local.ssh.pub ]; then
	printf 'openssh-server\nhyperv-daemons\n' > $L
	install -d -m700 $K; install -m600 local.ssh.pub $K/authorized_keys
else
	rm -f $L; rm -rf $K
fi
lb clean
lb config
lb build
iso=$(ls -t *.iso | head -1)
[ "$iso" = carbonian-live-amd64.iso ] || mv "$iso" carbonian-live-amd64.iso
# what goes out with it: the checksums (signed where the archive key lives, factory/publish), and
# the list of every package in the image with its version (live-build's manifest), the SBOM's base
cp carbonian-live-amd64.packages carbonian-live-amd64.manifest 2>/dev/null || true
sha256sum carbonian-live-amd64.iso carbonian-live-amd64.manifest > SHA256SUMS
ls -la carbonian-live-amd64.iso SHA256SUMS
