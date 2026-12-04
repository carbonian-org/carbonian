#!/bin/sh
# Build the Carbonian live ISO here (root): fetch the archive key, then lb clean / config / build.
#   local.env     (untracked) CARBONIAN_ARCHIVE: where the build itself gets packages, e.g. the LAN
#   local.ssh.pub (untracked) a test image reachable at once: openssh-server and hyperv-daemons (a
#                 Hyper-V host sees the address) go in, and this public key is the live user's only
#                 way in over ssh (/etc/skel/.ssh/authorized_keys). Never for an image handed out.
# The image always points at https://deb.carbonian.org (public since 18/11/2026), so it upgrades from
# anywhere.
#
# The archive key: the build needs it loose (config/archives/*.key.chroot, in trusted.gpg.d while the
# chroot is made: carbonian-release, which ships the keyring, is not there yet). The image does not:
# its source names the keyring carbonian-release installs (signed-by), and no *.key.binary is written,
# so no key in the image is trusted for every source.
set -e
cd "$(dirname "$0")"
[ -f local.env ] && . ./local.env
PUBLIC=https://deb.carbonian.org
URL=${CARBONIAN_ARCHIVE:-$PUBLIC}
KR=/usr/share/keyrings/carbonian-archive-keyring.gpg
curl -fsSL "$URL/carbonian.asc" -o config/archives/carbonian.key.chroot
rm -f config/archives/carbonian.key.binary
echo "deb $URL carbonian-x86 main" > config/archives/carbonian.list.chroot
echo "deb [signed-by=$KR] $PUBLIC carbonian-x86 main" > config/archives/carbonian.list.binary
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
