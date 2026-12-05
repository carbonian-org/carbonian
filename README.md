<p align="center"><img src="docs/carbonian-crystal.svg" width="110" alt="The Carbonian crystal"></p>

<p align="center"><img src="docs/carbonian.gif" width="860" alt="Carbonian's live image: the login screen, the desktop, and the palette changing from forest to ocean, wine, lilac and back"></p>

# Carbonian

**The terminal is the desktop.** Carbonian is a Debian-based distribution built around the
command line: a Wayland compositor made of tmux, one palette for everything, and every moment from
boot to shutdown designed. On a PC it is a layer over Debian 13 (trixie, amd64); on a Raspberry Pi 2
the same experience runs over a base rebuilt for the Cortex-A7.

This repository is the distribution itself. Its siblings:

| Repository | What |
|---|---|
| [shell](https://github.com/carbonian-org/shell) | carbonian-shell, the compositor, and carbonian-ctl, notify, tray, gears |
| [packaging](https://github.com/carbonian-org/packaging) | the Debian packages Carbonian changes (patches, neovim) |
| [website](https://github.com/carbonian-org/website) | carbonian.org |
| [micro](https://github.com/carbonian-org/micro) | Carbonian Micro, a Buildroot image for the Pi 2 |

## Layout

    branding/   the Carbonian packages without C: carbonian-release (os-release, issue, motd,
                fastfetch logo), -theme (palettes, terminals, tmux, GTK), -zsh, -rice, -nvim,
                -greet and -splash (small C programs), fonts-carbonian-symbols, carbonian-desktop
                (the metapackage, per platform); palette/ renders every colour file from a palette
    live/       the live ISO (live-build): boots straight in, persistence on the USB stick
    devtools/   carbonian-devtools: screen cast and recording for development
    docs/       decisions, the vision, the x86 VM, distribution plans
    factory/    the build pipeline: sbuild, chroot recipes, the sync, reprepro publishing;
                rebuild.sh makes the factory again on a fresh WSL Debian (factory/README.md)
    host/       the build and test machines: WSL factory, VirtualBox VMs
    kernel/     the Pi 2 kernel: configs, flags, pinned commit, installer
    pi/         the Pi 2 base: slimming, apt source and pin, sync timer, boot config
    manifests/  source lists, exclusions, package manifests, checksums
    repo/       reprepro config and the public signing key
    nas/        nginx config for the archive
    hwtest/     Pi hardware tests (GPIO, SPI, ADCs)

## Building

- **PC (amd64):** the compositor and the other C packages build with `dpkg-buildpackage` from
  the shell repository; `branding/publish-port.sh x86` publishes the layer to the `carbonian-x86` suite.
- **Ports:** every suite (pi2, x86, arm64, riscv64) is one line of `factory/ports.conf`; see
  `factory/README.md`, "Ports".
- **Raspberry Pi 2 (armhf):** `factory/` rebuilds the base and the Carbonian packages for the
  Cortex-A7 into `carbonian-pi2`; see `docs/decisions.md`.
- **Live ISO:** `cd live && sudo ./build.sh`.

## Licence

MIT, see `LICENSE`. Third-party parts keep their licences, noted where they are.
