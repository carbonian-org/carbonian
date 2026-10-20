# wlroots 0.20 for carbonian-x86 and carbonian-pi2

carbonian-shell 0.24 is built on wlroots 0.20.2 (Debian sid's source, `0.20.2-1`), rebuilt for
trixie as `0.20.2-1~carbonian13+1`:

- `rules` here replaces Debian's `debian/rules`: drm and libinput backends, GLES2 and Vulkan
  renderers, GBM, colour management on, no X11 (no Xwayland, no x11 backend, no xcb-errors), no
  examples (the `libwlroots-0.20-examples` package is taken out of `debian/control`).
- It needs newer libraries than trixie has. `../backports-for-wlroots-0.20.sh` builds them from sid
  the same way (`~carbonian13+1`): pixman 0.46.4, libdrm 2.4.134, wayland 1.26.0. Two come from
  trixie-backports as they are: wayland-protocols 1.47 (build only) and libxkbcommon 1.13.1. Every
  binary package of libxkbcommon's source goes into the archive together (libxkbcommon0,
  -x11-0, libxkbregistry0, -tools): a newer libxkbcommon0 next to trixie's libxkbcommon-x11-0
  makes apt remove whatever needs the x11 one (fcitx5, mesa-utils).

## The Pi 2 (armhf)

The same `rules` serves both: the renderers depend on the architecture. amd64 gets GLES2 and
Vulkan with colour management; everything else (armhf, for the Pi 2's vc4, which has no Vulkan)
gets GLES2 only with colour management off. The armhf source is `0.20.2-1~carbonian13+2`.

The armhf factory (`factory/`, WSL `/srv/build`) builds them in this order, each one's packages
going into the build mirror before the next:

1. libxkbcommon `1.13.1-1~bpo13+1` (trixie-backports' source);
2. pixman `0.46.4-1~carbonian13+1` and wayland `1.26.0-1~carbonian13+1` (`overrides/`: NOAPPEND,
   the version already says carbonian);
3. wlroots `0.20.2-1~carbonian13+2`;
4. carbonian-shell, carbonian-notify, carbonian-tray.

libdrm is not rebuilt: carbonian-pi2 already carries Raspberry Pi's 2.4.134 (`+rpt1`), which
meets wlroots' `>= 2.4.129`. wayland-protocols 1.47 is only needed to build and goes into the
build mirror, not the archive. Sources are made in the dev VM from the same Debian sources as x86
(`dpkg-source -x`, `dch`, `dpkg-source -b`).
