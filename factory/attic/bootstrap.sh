#!/bin/bash
# Recreate the Carbonian factory on a fresh WSL2 Debian trixie. Idempotent where possible.
# Prereqs (Windows, elevated): create and attach H:\wsl\build.vhdx (see host/mount-build.ps1).
set -e
R=$(cd "$(dirname "$0")" && pwd)
B=/srv/build
sudo apt-get install -y $(cat $R/host/packages.txt)
# build disk
sudo mkdir -p $B; grep -q /srv/build /etc/fstab || sudo tee -a /etc/fstab < $R/host/fstab.srv-build
sudo mount $B || true; sudo chown "$USER": $B
mkdir -p $B/{tmp,work,logs/sbuild,src,locks,mirror,deps,chroots,carbonian}
# scripts are symlinks into this repo: what runs is what is versioned
for f in $R/factory/*.sh $R/factory/*.py; do ln -sf "$f" $B/; done
ln -sf $R/factory/emu-only.txt $R/factory/raspbian-sequoia.config $B/
ln -sf $R/manifests/all-sources.txt $B/all-sources.txt
ln -sf $R/factory/sbuildrc ~/.sbuildrc
# local build-dep mirror service
sudo cp $R/host/build-mirror.service /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable --now build-mirror
# repo config (signing key must be restored separately into $B/carbonian/gnupg)
mkdir -p $B/carbonian/repo && cp -r $R/repo/conf $B/carbonian/repo/
echo "Next: restore $B/carbonian/gnupg, bootstrap the chroot (mmdebstrap, see docs), run mk-xgcc.sh, mk-baked.sh, run-queue.sh"
