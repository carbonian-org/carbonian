#!/bin/sh
# Build the Carbonian live ISO here (root): fetch the archive key, then lb clean / config / build.
#   local.env  (untracked) CARBONIAN_ARCHIVE: where the build itself gets packages, e.g. the LAN
#   local.ssh.pub (untracked) a test image reachable at once: openssh-server and hyperv-daemons (a
#              Hyper-V host sees the address) go in, and this public key is the live user's only
#              way in over ssh (/etc/skel/.ssh/authorized_keys). Never for an image handed out.
#   local.auth (untracked) an apt auth.conf line for deb.carbonian.org while the archive is private;
#              it goes into the image as /etc/apt/auth.conf.d/carbonian.conf (root, 600)
# The image always points at https://deb.carbonian.org, so it upgrades from anywhere.
set -e
cd "$(dirname "$0")"
[ -f local.env ] && . ./local.env
PUBLIC=https://deb.carbonian.org
URL=${CARBONIAN_ARCHIVE:-$PUBLIC}
# the archive is private while it is: the key is fetched with the same login (local.auth is in netrc form)
if [ -f local.auth ]; then AUTH="--netrc-file local.auth"; else AUTH=; fi
curl -fsSL $AUTH "$URL/carbonian.asc" -o config/archives/carbonian.key.chroot
cp config/archives/carbonian.key.chroot config/archives/carbonian.key.binary
echo "deb $URL carbonian-x86 main" > config/archives/carbonian.list.chroot
echo "deb $PUBLIC carbonian-x86 main" > config/archives/carbonian.list.binary
# live-build's own apt auth (config/archives): *.auth.chroot while it builds, *.auth.binary in the
# image (/etc/apt/auth.conf.d/carbonian.conf, 600). Copied into the chroot by live-build itself at
# every archives step: carbonian-release adds the private source, and the installer stage runs
# apt update again on the binary sources (an includes.* copy was gone by then: 401).
for f in config/archives/carbonian.auth.chroot config/archives/carbonian.auth.binary; do
	if [ -f local.auth ]; then install -m600 -o root -g root local.auth "$f"; else rm -f "$f"; fi
done
rm -f config/includes.chroot/etc/apt/auth.conf.d/carbonian.conf config/includes.chroot_before_packages/etc/apt/auth.conf.d/carbonian.conf
lb clean / config / build.
#   local.env  (untracked) CARBONIAN_ARCHIVE: where the build itself gets packages, e.g. the LAN
#   local.auth (untracked) an apt auth.conf line for deb.carbonian.org while the archive is private;
#              it goes into the image as /etc/apt/auth.conf.d/carbonian.conf (root, 600)
# The image always points at https://deb.carbonian.org, so it upgrades from anywhere.
set -e
cd "$(dirname "$0")"
[ -f local.env ] && . ./local.env
PUBLIC=https://deb.carbonian.org
URL=${CARBONIAN_ARCHIVE:-$PUBLIC}
# the archive is private while it is: the key is fetched with the same login (local.auth is in netrc form)
if [ -f local.auth ]; then AUTH="--netrc-file local.auth"; else AUTH=; fi
curl -fsSL $AUTH "$URL/carbonian.asc" -o config/archives/carbonian.key.chroot
cp config/archives/carbonian.key.chroot config/archives/carbonian.key.binary
echo "deb $URL carbonian-x86 main" > config/archives/carbonian.list.chroot
echo "deb $PUBLIC carbonian-x86 main" > config/archives/carbonian.list.binary
# before the packages: carbonian-release adds the deb.carbonian.org source, and the apt update after
# it needs the login already (includes.chroot is copied only after the packages: 401)
A=config/includes.chroot_before_packages/etc/apt/auth.conf.d/carbonian.conf
sudo rm -f config/includes.chroot/etc/apt/auth.conf.d/carbonian.conf 2>/dev/null || true
if [ -f local.auth ]; then
	install -D -m600 -o root -g root local.auth "$A"
else
	rm -f "$A"
fi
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
