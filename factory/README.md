# factory

The build factory, in WSL Debian on the PC: it builds Carbonian's packages and publishes the archive
(reprepro in `/srv/build/carbonian/repo`, rsynced to the NAS as deb.carbonian.org). The scripts are
symlinked into `/srv/build` from the factory's clone (`~/src/carbonian/factory`, kept on main by the
sync). The sync (`sync.sh`, every 10 min) is described at its top; the doctor (`doctor.sh`) and the
key backup (`key-backup.md`) have their own notes. The same scripts run on a native Debian 13 host
too, chosen by the host configuration (below, "Running on native Linux").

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
| `../branding/rust-deb.sh` | the Rust programs' packages, per port (below, "Rust") |
| `key-backup.sh`, `key-restore-drill.sh`, `key-backup.md` | backing up and restoring the signing keys and reprepro's state |
| `rebuild.sh`, `INVENTORY.md` | making the factory again (below) |
| `host.sh`, `host.conf.example` | what differs between hosts (WSL or native): read from `/etc/carbonian-factory.conf` (below) |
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

## Rust

Rust programs (docs/adr/0006) are built on the factory host with rustup, not in a chroot: cargo
cross-compiles each port's binary and links it with the port's cross gcc (ports.conf `cross`), so
no port needs a Rust toolchain from its archive, and the repository's `rust-toolchain.toml` pin is
what builds it (Debian trixie's rustc 1.85 is too old for them).

- **The toolchain**: rustup in `~/.cargo` (not on the PATH of the factory's shells; the scripts add
  `~/.cargo/bin`), and every toolchain a `rust-toolchain.toml` of the carbonian repository pins,
  with one target per port: `ports.sh`'s `rust_target` (amd64 `x86_64-unknown-linux-gnu`, armhf
  `armv7-unknown-linux-gnueabihf`, arm64 `aarch64-unknown-linux-gnu`, riscv64
  `riscv64gc-unknown-linux-gnu`) and `rust_flags` (armhf: `-C target-cpu=cortex-a7`, the Pi 2).
  `rebuild.sh` installs them (section "Rust") and `doctor.sh` checks them (check `rust`), so moving
  a pin forward is a commit plus `rebuild.sh` (or `rustup toolchain install <pin> -t ...`) before
  the sync builds with it. A new port's architecture needs a line in `rust_target`.
- **The packages**: a branding package with a file `rust` (`branding/carbonian-sixel/`: `source
  notebook/sixel`, `test python3 tests/differential.py {}`). `branding/rust-deb.sh <port> <package>`
  runs `cargo build --profile <release, or the rust file's profile> --locked --offline` for the port's target, runs the test (foreign
  binaries through `qemu-<arch> -L /usr/<cross>`; the package is published only when it passes),
  and makes an architecture-dependent .deb with dpkg-deb: the binary in `/usr/bin`, Depends from the
  binary itself (`libc6 (>= <newest GLIBC_ symbol>)`, `libgcc-s1`). The branding step of the sync
  calls it for every port (`branding/build.sh` for pi2, `publish-port.sh` for the others), so a
  new Version in the package's `DEBIAN/control` is built and published everywhere on the next
  sync; a change to the program without a new Version is not. The crates are pinned by the
  workspace's one `Cargo.lock` (the repository's root: every program a member, the same crate versions for
  all of them and on every port) and not kept in git: rust-deb.sh fetches them for the port's target (`cargo fetch --locked
  --target`, the only step that reaches the network) into the factory's one cargo cache (`~/.cargo/registry`,
  shared by every package: a version is there once), then builds offline; carbonian-sixel has none.
- **Programs from upstream** (`branding/skim/`, sk in place of fzf): the `rust` file says `fetch <url>
  <sha256>` (the release tarball) in place of `source`, and the package has its own
  `rust-toolchain.toml` (the pin, which replaces upstream's). rust-deb.sh downloads the tarball once,
  checks the sha256, unpacks it into `/srv/build/src-rust/<package>/<name>/` and runs `cargo vendor
  --locked` there: the only step that reaches the network; the builds of every port are offline and
  `--locked`. That tree is a cache (skim's crates take 560 MB, so they are not in git): a fresh factory
  makes it again from the pins, and a new release (new url and sha256) replaces it. `bin <name>` names
  the binary when it is not the cargo package's (sk), and `install <path> <dest> [<mode>]` lines put
  more of the source into the .deb (key bindings, completions, man pages: a dest ending in `.gz` is
  gzipped). To move skim forward: the new tag's url and sha256, a new Version in its control.
  Logs: `/srv/build/logs/rust-<package>-<port>.log`; the cargo target dirs: `/srv/build/work-rust/`.
  `RUST_DEB_OUT=<dir> sh branding/rust-deb.sh <port> <package>` builds and tests without publishing.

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

## Running on native Linux

The factory runs on WSL (the PC, today) or on a native Debian 13 machine with systemd, with the same
scripts: what differs is the host configuration, read by `host.sh` from `/etc/carbonian-factory.conf`
(or `~/.config/carbonian-factory.conf`; `CARBONIAN_FACTORY_CONF=<file>` for tests). Every value it
leaves out keeps the WSL default, so with no file the factory is the WSL one, as before.
`host.conf.example` lists them:

| Variable | WSL default | Native |
|---|---|---|
| `HOST_KIND` | `wsl` | `native` |
| `CONTROL_REPO` | `/mnt/d/dev/carbonian` | the control repo's clone, e.g. `~/carbonian-control` |
| `BUILD_ROOT` | `/srv/build` | `/srv/build`, or any other disk |
| `CARBONIAN_SRC` | `~/src` | `~/src` |
| `CARBONIAN_GIT` | `https://github.com/carbonian-org/%s.git` | the same, or an SSH URL (deploy keys) |
| `NAS_HOST`, `NAS_DIR` | `carbonian-nas`, `carbonian/www/carbonian` | the same (an `~/.ssh/config` alias) |
| `FACTORY_USER` | whoever runs rebuild.sh | the build user (`User=` of the units) |

Who reads it: every factory script (they source `factory/host.sh`), and `sbuildrc` through
`CARBONIAN_BUILD_ROOT`, which host.sh exports (sbuild run by hand, without it, uses `/srv/build`).
Paths inside the chroots (`/src`, `/mirror` and `/carbonian-repo` in the tools chroot, `/opt/xgcc`)
stay as they are.

What changes with `HOST_KIND=native`:

- **The disk** is an fstab line: `rebuild.sh --disk /dev/sdX` after `sudo mkfs.ext4 -L
  carbonian-build /dev/sdX` (any existing fstab line for `/srv/build` is accepted as this host's own
  disk). No VHDX, no `mount-build.ps1`. Or no disk of its own: a `BUILD_ROOT` directory on the root
  filesystem that holds the archive (`carbonian/repo`) is accepted as is (`build_root_ready` in host.sh;
  PC Carbonian since 02/11).
- **The schedule** is systemd instead of Windows tasks: `host/carbonian-factory-sync.timer` (every
  10 min, runs `/srv/build/sync.sh` as `FACTORY_USER` in a login shell) and
  `host/carbonian-kernel-follow.timer` (daily 04:30, `follow.sh`; `Persistent`, so a missed run
  happens at boot). `rebuild.sh` installs them into `/etc/systemd/system` (with `User=`,
  `/srv/build` and `~/src` set from the configuration) and enables them; `rebuild.sh --check`
  compares the live units and timers with `host/` and says what it would install. The services
  are not sandboxed, on purpose: the sync runs `sudo` (chroot, mount, apt-get), sbuild's unshare
  mode needs user namespaces and the setuid `newuidmap`, and its bind mounts must outlive the run;
  `NoNewPrivileges`, `PrivateUsers`, `ProtectSystem`, `PrivateTmp` and the seccomp options each
  break one of these. They run at `Nice=10`, the lowest best-effort I/O priority and half the default CPU/IO weight.
  Logs: `journalctl -u carbonian-factory-sync`, and `/srv/build/logs/sync.log` as on WSL.
- **The doctor** reports to `CONTROL_REPO/inbox/pc.md` and pushes it.

**Git credentials.** The carbonian-org repositories and the control repo are private: the factory
reads the four clones and pushes the control repo (the doctor's inbox; nothing pushes to
carbonian-org).

- WSL: `~/.gitconfig` has `credential.https://github.com.helper = !'/mnt/c/Program Files/GitHub
  CLI/gh.exe' auth git-credential`: Windows' `gh` login serves both.
- Native, https: `sudo apt install gh`, then as the build user `gh auth login` (a token that can
  read carbonian-org and push orianbsilva/carbonian-control) and `gh auth setup-git`.
- Native, SSH deploy keys: one key per repository (GitHub allows a deploy key on one repository
  only): read-only keys for the four carbonian-org repositories, a write key for the control repo;
  one `~/.ssh/config` alias per key (`Host gh-carbonian` with `HostName github.com`,
  `IdentityFile ~/.ssh/carbonian-org-carbonian`, ...), `CARBONIAN_GIT=git@gh-%s:carbonian-org/%s.git`,
  and the control repo's origin `git@gh-control:orianbsilva/carbonian-control.git`.

`rebuild.sh --check` reports, without printing any credential, whether each clone can be read
(`git ls-remote`) and whether a push to the control repo and to carbonian-org/carbonian would be
accepted (`git push --dry-run` to a branch name that does not exist: the remote checks write
access and nothing is sent; carbonian-org refused is only `info`).

**A new native factory**: Debian 13 with systemd, a user with passwordless sudo, the disk, then
as that user: write `/etc/carbonian-factory.conf` (`HOST_KIND=native`, `CONTROL_REPO=...`), the git
credentials above, `git clone` the carbonian repo into `~/src/carbonian` and the control repo into
`CONTROL_REPO`, the `~/.ssh/config` hosts (INVENTORY.md), then step 3 of "A new factory"
(`rebuild.sh --disk /dev/sdX --restore DIR`). There is no step 4: the timers are rebuild.sh's.
Do not run the native timers next to the WSL factory: two syncs would publish to the same NAS.
