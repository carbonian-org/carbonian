# What the factory needs that is not in git (H5)

The factory is WSL Debian 13 on the PC, with its working disk at `/srv/build`. This is everything
it runs on, where each part comes from, and whether `factory/rebuild.sh` can make it again.
Taken from the live factory on 25/10/2026; `rebuild.sh --check` compares a factory with it.

Legend for "Remade by": **repo** = copied or linked from git; **recipe** = rebuilt by a script in
git; **backup** = only from a backup; **manual** = a step a person does (printed by rebuild.sh).

## Windows side

| Part | What it is | Remade by |
|---|---|---|
| `H:\wsl\build.vhdx` | the 200 GB ext4 disk (UUID `3558ef8d-...`), attached bare to WSL and mounted at `/srv/build` (fstab line in `host/fstab.srv-build`, `nofail`) | manual (New-VHD, mkfs.ext4, `rebuild.sh --disk DEV`) |
| `H:\wsl\mount-build.ps1` | attaches the VHDX and mounts it; log `H:\wsl\mount-build.log` | repo (`host/mount-build.ps1`, identical) |
| task **WSL build disk** | at logon +30 s, elevated: runs mount-build.ps1 | manual (`host/scheduled-tasks.ps1`) |
| task **Carbonian factory sync** | every 10 min: starts the disk task, then `wsl -d Debian -- bash -lc /srv/build/sync.sh` | manual (same file) |
| task **Carbonian kernel follow** | daily 04:30: `~/src/carbonian/factory/x86/kernel/follow.sh` | manual (same file) |
| WSL distro `Debian` | Debian 13.7; `/etc/wsl.conf`: `systemd=true`, boot command starts rsyslog, ssh and docker (docker is not the factory's) | manual (`wsl --install -d Debian`), then rebuild.sh |

## The distro

| Part | Notes | Remade by |
|---|---|---|
| packages | `host/packages.txt` (rewritten by H5 from what the scripts call; the old list had schroot, distcc, apt-cacher-ng...) | repo |
| sudo without password | `/etc/sudoers.d/90-orian-nopasswd`; the scripts sudo for chroots and mounts | manual (one line, printed) |
| subuid/subgid, group `sbuild` | sbuild's unshare mode | recipe |
| binfmt | `qemu-user-binfmt`: qemu-arm, -aarch64, -riscv64 | repo (package) |
| `/srv/build/src-rust/<package>/` | the upstream Rust programs (skim): the release tarball and its tree with the crates vendored, made by branding/rust-deb.sh from the `fetch` line (url, sha256) of `branding/<package>/rust`; a cache, made again when missing | recipe (rust-deb.sh) |
| rustup, `~/.cargo`, `~/.rustup` | rustup (from sh.rustup.rs, `--no-modify-path`); the toolchain each `rust-toolchain.toml` of the carbonian repo pins (1.99.1 on 30/10), with the targets of every port: x86_64-unknown-linux-gnu, armv7-unknown-linux-gnueabihf, aarch64-unknown-linux-gnu, riscv64gc-unknown-linux-gnu. branding/rust-deb.sh builds with them (README.md, "Rust"); the doctor checks them | recipe (rebuild.sh) |
| `~/.sbuildrc` | link to `factory/sbuildrc` (unshare, `/srv/build/work`, max_age -1) | repo (link) |
| `build-mirror.service` | `python3 -m http.server 8088` on `/srv/build/mirror` | repo (`host/build-mirror.service`) |
| `carbonian-repo-http.service` | `python3 -m http.server 8089` on the archive, for the amd64/arm64 builds and the doctor | repo (`host/carbonian-repo-http.service`, **new in git with H5**) |
| `apt-cacher-ng` | running, cache in `/srv/build/apt-cache` (36 MB, last written 13/10): nothing uses it now | not remade (left out on purpose) |
| bind mounts in the tools chroot | `chroots/tools/{src,mirror,carbonian-repo}`, made on demand by queue-one.sh, sync.sh, mirror-add-bd.sh, closure.sh | recipe (the scripts themselves) |

## The clones and access

| Part | Notes | Remade by |
|---|---|---|
| `~/src/{carbonian,shell,packaging,website,foot}` | https clones of carbonian-org, branch main (foot: the fork, built by the sync as a native source); the sync resets tracked files and pulls them | recipe (git clone) |
| git credentials | `credential.https://github.com.helper` in `~/.gitconfig` (a token; the repos are private; the doctor pushes the control repo with it) | manual |
| `/mnt/d/dev/carbonian` | the control repository: doctor.sh --track writes its inbox | manual (exists on the PC) |
| `~/.ssh/config` | `Host carbonian-nas` (192.168.15.113, user nas), `carbonian-pi`, `carbonian-dell`, plus `obsian-nas` (the same NAS) and `gh-*` aliases (unused: the clones are https); keys `id_ed25519` and `carbonian-org-*` deploy keys | manual (keys are the user's) |
| `~/.config/carbonian-{cloudflare,deb,r2}.env`, `~/.config/rclone` | mode 600: the Cloudflare token (docs/distribution.md), the archive login, R2. No factory script reads them | manual |
| `~/src/website/stats.sh` | publish.sh runs it for the site's numbers | repo (website) |
| `live/local.{env,auth,ssh.pub}` | untracked inputs of the live ISO build (`live/build.sh`): archive URL, apt login, a test key | manual |

## /srv/build

**Links into the repositories** (made by rebuild.sh): every script of `factory/` except the ones run
from the repo (`doctor.sh`, `key-*.sh`, `rebuild.sh`, `mk-chroot.sh`), plus `overrides` ->
`factory/overrides`, `patches` -> `~/src/packaging/patches`, `obsian` -> `carbonian` (reprepro's
`conf/options` still says `basedir /srv/build/obsian/repo`).

**Local files, not in git** (all Obsian era, referencing `/srv/build/obsian` and `~/src/obsian`,
which no longer exist; nothing calls them): `branding-publish.sh`, `pi-pipeline.sh`, `pub-x86.sh`,
`x86-publish.sh`, `x86-sources.sh`; `queue-sid.sh` (queue a Debian sid source for armhf: still a
handy recipe). Data of the first rebuild: `queue.txt` (= `manifests/queue.txt`), `queue2.txt`,
`queue-rev.txt`, `rpt-queue.txt`, `all-sources.txt` (278 lines; `manifests/all-sources.txt` has
374, the later list: they differ, and mk-baked.sh's 10% threshold counts the lines), `deps/` (`freq.txt` = manifests, `union.tsv`,
`baked-preinstall.txt`, `sim/`). None is needed again except all-sources.txt and freq.txt
(mk-baked.sh), which rebuild.sh takes from `manifests/`.

**Data** (made by the builds; not remade, not backed up unless said):

| Path | What | Size |
|---|---|---|
| `carbonian/repo` | the archive (reprepro): `conf/` (8 suites: obsian, obsian-x86, obsian-pi2, carbonian, carbonian-x86, carbonian-pi2, carbonian-arm64, carbonian-riscv64 (R5, 25/10); all signed by the Obsian key A511...A748), `db/`, `dists/`, `pool/` (3524 files, the same on the NAS), `carbonian.asc/.gpg`, `obsian.asc/.gpg` | 2.4 GB |
| `carbonian/gnupg` | the signing keys (Obsian A511...A748 in use, Carbonian 85D2...BBA6 not yet) | backup (key-backup.sh, waits for the user) |
| `carbonian/key-backup/` | mode 700, one file `carbonian-archive-secret.asc` (878 bytes, 18/10): an older armoured export of a secret key, made before key-backup.sh. Not read by H5 | see Surprises |
| `chroots/raspbian-trixie-armhf.tar` | plain Raspbian trixie armhf, 226 packages (13/10) | recipe (`mk-chroot.sh raspbian`) |
| `chroots/raspbian-trixie-armhf-baked.tar` | the armhf sbuild chroot (14/10) | recipe (`mk-chroot.sh baked` -> mk-baked.sh) |
| `chroots/tools` | the Raspbian tarball unpacked, plus deb-src (13/10); 6.5 GB with fetched sources' apt lists | recipe (`mk-chroot.sh tools`) |
| `chroots/dev` | devchroot.sh's chroot (attic); 1.3 GB | not remade; can be removed |
| `xgcc/` | the native x86-64 armhf gcc 14 bundle (mk-xgcc.sh), 180 MB | recipe (`mk-chroot.sh xgcc`) |
| `mirror/` | the local Raspbian build-dep mirror, 3103 .debs (1.9 GB): the closure of `manifests/union.tsv` plus what mirror-add-bd.sh added per build | recipe (`mk-chroot.sh mirror`: mirror-add-bd.sh over all sources; versions will be today's Raspbian, not 13/10's) |
| `src/`, `src-arm64/`, `src-raspbian/`, `srcpkg/` | fetched and staged sources | the sync fetches again |
| `work*/`, `logs/`, `locks/`, `sync/`, `tmp/` | build output, logs (times.tsv), locks, the sync's state (`freeze-pi*`, `failed.*`, `branding.head`, doctor state) | made by use |
| `kernel-x86/` | follow.sh's work and last kernel debs (4.9 GB) | made by use |
| `micro/` | Carbonian Micro's Buildroot tree (13 GB): carbonian-org/micro, not the factory | not remade |
| `import/`, `x86-debs/`, `x86-stage/` | Obsian-era staging of imported arch-all and x86 debs | history |
| `apt-cache/` | apt-cacher-ng's cache | unused |

**sbuild tarballs** (`~/.cache/sbuild`):

| File | How it was made | Remade by |
|---|---|---|
| `trixie-armhf.tar` | link to `chroots/raspbian-trixie-armhf-baked.tar` | recipe |
| `trixie-amd64.tar` | `mmdebstrap --variant=buildd --arch=amd64 --include=ca-certificates trixie ... http://deb.debian.org/debian` (19/10, 124 packages) | recipe (`mk-chroot.sh debian amd64`) |
| `trixie-arm64.tar` | the same for arm64 (arm64/bootstrap.sh, 25/10) | recipe (`mk-chroot.sh debian arm64`) |
| `trixie-riscv64.tar` | being made by R5 on 25/10 (the same command) | recipe (`mk-chroot.sh debian riscv64`) |

### How the armhf chroots were made (reconstructed)

- **Raspbian tarball**: mmdebstrap 1.5.7 (log `logs/old/mmdebstrap.log`, 390 s), buildd variant;
  the manually installed packages in the tarball are exactly `ca-certificates ccache devscripts
  distcc eatmydata fakeroot` on top of buildd. The Raspbian key was placed by hand in
  `/usr/share/keyrings/raspbian-archive-keyring.gpg` (no package): now `factory/keys/`.
  `SEQUOIA_CRYPTO_POLICY=factory/raspbian-sequoia.config` lets sqv accept its SHA-1 binding
  for that command only.
- **tools**: the same tarball unpacked (same 226 packages, same timestamps) plus
  `sources.list.d/src.list` with the deb-src line (13/10 18:17).
- **xgcc**: mk-xgcc.sh from the host's `gcc-14-arm-linux-gnueabihf` and friends (patchelf'd).
- **baked**: mk-baked.sh: the Raspbian tarball, the local mirror only, `force-unsafe-io`, the
  Cortex-A7 flags in `buildflags.conf`, every build-dep used by 10% of the base's sources
  (`deps/freq.txt` against `all-sources.txt`), and xgcc.

## Surprises

1. **A clear secret-key file on the build disk**: `/srv/build/carbonian/key-backup/carbonian-archive-secret.asc`
   (18/10, mode 600 in a 700 directory). Not opened here. If it is unencrypted it is a copy of a
   signing key outside the gpg home; once the user has made the real backup (key-backup.sh) it
   should be deleted or moved offline. The user decides.
2. **The root `bootstrap.sh` and `host/packages.txt` were stale**: they still installed schroot,
   distcc, apt-cacher-ng, linked `run-queue.sh`, and knew nothing of the x86/arm64 chroots, the
   archive server, the sync or the scheduled tasks. Replaced by `rebuild.sh` (bootstrap.sh is in
   factory/attic).
3. **`repo/conf/distributions` in git had 1 suite** (`carbonian`, armhf); the live one has 8
   (copied to git with H5, with riscv64 added by R5 the same day; a suite added on the factory must
   be added there too).
   `conf/options` still points at `/srv/build/obsian/repo` (works through the `obsian` link).
4. **The archive server unit was only on the disk** (`carbonian-repo-http.service`): now in `host/`.
5. **The Raspbian keyring came from nowhere**: no package owns the host's copy. Now `factory/keys/`.
6. **Six Obsian-era scripts live only in /srv/build** (above), pointing at paths that no longer exist.
7. **apt-cacher-ng still runs** with nothing using it; **`chroots/dev`** (1.3 GB) and
   **`micro/`** (13 GB, another project) sit on the build disk.
8. **The NAS has no key backup yet** (`carbonian/backup/` does not exist): H3's export is still pending.
9. CLAUDE.md's "scripts symlinked from WSL `~/src/obsian/factory`" is out of date: they link
   into `~/src/carbonian/factory` (there is no `~/src/obsian`).
