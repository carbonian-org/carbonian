# factory

The build factory, in WSL Debian on the PC: it builds Carbonian's packages and publishes the archive
(reprepro in `/srv/build/carbonian/repo`, rsynced to the NAS as deb.carbonian.org). The scripts are
symlinked into `/srv/build` from the factory's clone (`~/src/carbonian/factory`, kept on main by the
sync). The sync (`sync.sh`, every 10 min) is described at its top; the doctor (`doctor.sh`) and the
key backup (`key-backup.md`) have their own notes.

| File | Role |
|---|---|
| `sync.sh` | the sync (see its header) |
| `ports.conf`, `ports.sh`, `build.sh`, `bootstrap-port.sh` | the ports and the one build entry point (below) |
| `queue-one.sh`, `build-one.sh`, `build-one-emu.sh`, `emu-only.txt`, `apply-patches.sh`, `overrides/` | armhf builds of a source (the Pi), with packaging's patches and per-source overrides |
| `build-amd64.sh`, `build-arm64.sh`, `build-native.sh` | old entry points (thin wrappers; build-native.sh is unused) |
| `publish.sh`, `import-all.sh`, `closure.sh`, `mirror-add-bd.sh` | publishing, Raspbian arch-all imports, the Pi's dependency closure, the build-dep mirror |
| `mk-chroot.sh`, `mk-xgcc.sh`, `mk-baked.sh`, `raspbian-sequoia.config`, `keys/` | the chroot recipes |
| `sbuildrc` | `~/.sbuildrc` |
| `doctor.sh` | health checks; `--track` raises an inbox entry |
| `key-backup.sh`, `key-restore-drill.sh`, `key-backup.md` | backing up and restoring the signing keys and reprepro's state |
| `rebuild.sh`, `INVENTORY.md` | making the factory again (below) |
| `x86/`, `arm64/` | the x86 kernel, wlroots 0.20, the arm64 bootstrap |
| `attic/` | scripts no longer run, with the reason |

## Ports

Each port is one line of `ports.conf`: name, suite, Debian architecture, chroot tarball, base
(debian or raspbian), build backend, arch-all builds, frozen, branding publisher, cross toolchain for
the branding C programs, and the carbonian-desktop platform file. Today:

| Port | Suite | Arch | Base | Build | Branding |
|---|---|---|---|---|---|
| pi2 | carbonian-pi2 | armhf | Raspbian (baked chroot, Cortex-A7) | queue-one.sh / build-one.sh | branding/build.sh |
| x86 | carbonian-x86 | amd64 | Debian trixie | sbuild | branding/publish-port.sh |
| arm64 | carbonian-arm64 | arm64 | Debian trixie (qemu-user) | sbuild, --arch-all | branding/publish-port.sh |
| riscv64 | carbonian-riscv64 | riscv64 | Debian trixie (qemu-user) | sbuild, --arch-all | branding/publish-port.sh |

Who reads it (`ports.sh` is the reader):

- `build.sh <port> <dsc>`: the one build entry point. `sbuild` ports run sbuild here in the port's
  chroot (`~/.cache/sbuild/<chroot>`) with the port's suite and trixie-backports for build-deps;
  `queue-one` (the Pi) goes through the armhf factory. `build.sh --publish <port> <dsc>` puts the
  result into the suite. `build-amd64.sh` and `build-arm64.sh` are thin wrappers kept for old callers.
- `sync.sh`: native sources, packaging patches (a patch's `ARCHES` file names Debian architectures;
  the ports with those architectures build it, default `armhf amd64`) and branding, port by port in
  file order. `frozen yes`: nothing is compiled for the port, its branding is still published (this
  replaced `/srv/build/sync/freeze-pi`). `SYNC_DRY_RUN=1 ./sync.sh` prints what a run would build.
- `branding/publish-port.sh <port>`: the branding publisher shared by every port but the Pi: the
  arch-all packages from the pool (the versions in the arch-all port's suite, carbonian-pi2), greet
  and splash compiled natively (cross `-`) or with `<cross>-gcc`, and carbonian-desktop from
  `branding/carbonian-desktop/platform-<platform>`. The Pi keeps `branding/build.sh`: it builds the
  arch-all packages the other ports reuse, and compiles its C with the Cortex-A7 flags.
  `branding/build-x86.sh` and `build-arm64.sh` are thin wrappers (the manual release recipe).
- `doctor.sh`: checks every port's chroot tarball.
- `bootstrap-port.sh <port>`: the first packages of a debian port (below).

### Adding a port (debian base)

1. One line in `ports.conf` (copy arm64's; the name gives `carbonian-<name>` and `work-<name>`).
2. `branding/carbonian-desktop/platform-<platform>` (start from platform-arm64).
3. Commit and push: the sync skips the port while it has no suite.
4. In WSL, in the background: `factory/bootstrap-port.sh <port>` (log
   `/srv/build/logs/<port>-bootstrap.log`). It makes the suite (the arm64 stanza, the same signing
   key), the chroot tarball (the chroot recipe: `mmdebstrap --variant=buildd --arch=<arch>
   --include=ca-certificates trixie ~/.cache/sbuild/<chroot> http://deb.debian.org/debian`), then
   libxkbcommon and wayland-protocols from trixie-backports, pixman, libdrm, wayland, wlroots, foot,
   the native sources and the branding. While it runs (and after a failure) `/srv/build/sync/bootstrap-<port>`
   makes the sync leave the port alone, and the port's sbuilds do not hold the sync back; archive
   writes take the sync's lock. When it ends with DONE, the sync takes the port over.
5. Copy the new suite's stanza from `/srv/build/carbonian/repo/conf/distributions` into
   `repo/conf/distributions` (`rebuild.sh --check` reports the difference until then).

A Raspbian-style port (its own baked chroot and toolchain) needs the armhf factory's path instead
(`queue-one` backend); there is only the Pi today.

## Rebuilding the factory

`INVENTORY.md` lists everything the factory runs on that is not in git, and how each part was made.
`rebuild.sh` makes all of it that a script can make, and leaves what exists alone.

**Check a factory** (safe on the live one: it changes nothing):

    ~/src/carbonian/factory/rebuild.sh --check

One line per part: `ok`, `DIFF`, `MISSING`, `MANUAL` (a step only a person can do) or `info`.
It exits 1 when anything is not as expected. Run it after changing the factory by hand, and add
what it reports to the repository (a unit to `host/`, a suite to `repo/conf/distributions`).

**A new factory** (a new PC, a lost WSL or a lost disk):

1. Windows: install WSL Debian (`wsl --install -d Debian`). For a new disk: `New-VHD
   H:\wsl\build.vhdx -SizeBytes 200GB -Dynamic` (or diskpart), copy `host\mount-build.ps1` to
   `H:\wsl\`, and attach it once: `wsl --mount --vhd H:\wsl\build.vhdx --bare`.
2. WSL: the sudoers line and a git credential for github.com (`rebuild.sh` prints both), then
   `git clone https://github.com/carbonian-org/carbonian ~/src/carbonian`. A new disk: `lsblk`,
   `sudo mkfs.ext4 -L carbonian-build /dev/sdX`.
3. `~/src/carbonian/factory/rebuild.sh [--disk /dev/sdX] --restore /mnt/e/carbonian-keys`
   (the key backup's directory; gpg asks its passphrase). In order: packages, users and binfmt,
   the fstab line, the other clones, `/srv/build` and its links, `~/.sbuildrc`, the two http
   units, the chroots (`mk-chroot.sh armhf`, then `mk-chroot.sh debian <arch>` for each debian port
   of `ports.conf`: hours, mostly the mirror and the baked chroot; `--no-chroots` leaves them for
   later), the archive (keys, `conf/` and `db/` from the backup, `pool/` and `dists/` from the NAS,
   `reprepro check` and `export`), and finally `doctor.sh`.
4. Windows, elevated: `powershell -ExecutionPolicy Bypass -File host\scheduled-tasks.ps1` registers
   the disk, sync and kernel tasks (rebuild.sh never registers them).
5. `rebuild.sh --check` until only real differences are left, then let the sync run.

Without a key backup the archive cannot be restored: the machines trust its key. Anything published
after the backup's date is rebuilt by the sync, since the db does not know those versions.
