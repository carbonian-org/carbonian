# factory

The build factory, in WSL Debian on the PC: it builds Carbonian's packages and publishes the archive
(reprepro in `/srv/build/carbonian/repo`, rsynced to the NAS as deb.carbonian.org). The scripts are
symlinked into `/srv/build` from the factory's clone (`~/src/carbonian/factory`, kept on main by the
sync). The sync (`sync.sh`, every 10 min) is described at its top; the doctor (`doctor.sh`) and the
key backup (`key-backup.md`) have their own notes.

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

A Raspbian-style port (its own baked chroot and toolchain) needs the armhf factory's path instead
(`queue-one` backend); there is only the Pi today.
