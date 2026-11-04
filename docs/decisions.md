# Decisions and pitfalls

Each entry: what we chose, why, and what broke on the way.

## Target flags
`-mcpu=cortex-a7 -mfpu=neon-vfpv4 -mfloat-abi=hard`, injected through
`/etc/dpkg/buildflags.conf` in the baked chroot. Raspbian's gcc defaults to
`--with-arch=armv6+fp`; packages that ignore dpkg-buildflags still get ARMv6 unless built
with the native cross gcc, whose default is armv7-a+thumb2 (also fine on a Pi 2).
Verified per package with `readelf -A` (`Tag_CPU_name: "7-A"`, NEONv1 with FMA).

## sbuild `%` escapes
sbuild expands `%s` (and other `%` escapes) in `external_commands`. A `printf "%s\n"`
silently produced garbage and the first batch of builds came out ARMv6. Use one
`echo` per line, never `%`.

## Raspbian key has a SHA-1 binding
Debian trixie's apt (sqv) rejects it since 2026-02-01. Allowed only for chroot
bootstrap, scoped through `SEQUOIA_CRYPTO_POLICY=factory/raspbian-sequoia.config`;
never set globally. Carbonian's own key is ed25519.

## debootstrap vs mmdebstrap
debootstrap's resolver failed on virtual packages (`perl-openssl-abi-3`) and
alternatives with `--include`. mmdebstrap resolves with apt and produces the tarball
sbuild's unshare backend wants.

## Per-build ramp-up
sbuild re-ran apt update (15.9 MB index) and emulated dpkg installs for every package
(~2 min fixed cost). Fixed with: build-dep lockfile (`manifests/union.tsv`, 2150+ pkgs)
downloaded once into a local mirror (`http://127.0.0.1:8088`), a baked chroot with the
103 most common build-deps preinstalled, and `force-unsafe-io`.

## Native cross gcc inside the emulated chroot
Debian's x86-64 `arm-linux-gnueabihf-gcc-14` (same 14.2.0-19 as Raspbian) bundled in
`/opt/xgcc` with its x86 libs, wrappers in `/usr/local/bin`. ~12-13x faster compiles.
Pitfalls:
- `/lib64` must stay a symlink (`usr/lib64`): a real directory breaks merged-/usr and
  systemd's preinst refuses to install.
- libtool calls `ld` directly, bypassing the wrapper's `LD_LIBRARY_PATH`; the x86 ld
  failed to load, libtool decided "not GNU ld" and disabled shared libs. Fixed by
  `patchelf --set-rpath /opt/xgcc/lib64` on every x86 ELF.
- gcc-14 needs GNAT (Ada) to build itself: listed in `factory/emu-only.txt`.
- Any native failure is retried fully emulated (`queue-one.sh`).
- Wrappers (native and emulated) force `-mcpu=cortex-a7` and drop hardcoded `-march=armv4-6`
  (glibc, klibc, binutils ignore buildflags). Edit running scripts atomically (write + mv):
  bash reads scripts while running, an in-place rewrite broke a 5 h binutils build.

## sbuild alternatives
sbuild only considers the first alternative of a build-dep by default
(`rsync | meson`); `$resolve_alternatives = 1`.

## Where the time goes
After native gcc, CPU is dominated by emulated perl (debhelper), shell, sed/grep/make
and doc toolchains (TeX). Next steps: `nodoc`, native arch-independent tools validated
by reproducible-build comparison, Pi 5 builders.

## Kernel
`CONFIG_THUMB2_KERNEL=y` panics in `dwc_otg_driver_probe` (FIQ handler in ARM asm).
Never enable it on this tree. `-mtune=cortex-a7` is safe.

## Pi side
The Pi boots without initramfs (SD and ext4 built in); `update_initramfs=no`, otherwise
upgrades fail regenerating initrds for rpi-v8 under the custom kernel.

## Exit codes
`build-one*.sh` logged the result last and always exited 0, so the emulated fallback
never ran. Both now `exit $rc`. binutils (builds extra cross binutils, conflicts with the
native cross toolchain) joined `emu-only.txt`.

## Pi: masked services
`lm-sensors.service` (PC motherboard sensors; the Pi has none, temperature comes from
vcgencmd) was re-enabled by a package upgrade and added ~1.1 s to the boot critical
chain. Masked, so later upgrades cannot turn it back on.

## I2C / SPI
`localmodconfig` dropped i2c/spi drivers (not loaded when lsmod was taken). Both the
Lite `-tuned` kernel and Micro merge `kernel/gpio.fragment` (gpiomem, I2C, SPI, PWM
built in). On the Lite, `dtparam=i2c_arm=on` / `spi=on` work with the stock firmware;
on Micro they were not applied, so Micro ships its own DT with i2c1/spi0 enabled.

## Cut-over (2026-10-14)
The Pi now uses **only** `carbonian.sources`; Raspbian and archive.raspberrypi.com are
disabled (`*.disabled`, backup in `~/apt-before-carbonian-*`). Before the switch every installed
package (706) had to exist in Carbonian with the exact installed version:
- 468 armhf rebuilt for Cortex-A7 (`+carbonian`), arch:all packages imported unchanged.
- gcc-14 imported unchanged (C/C++-only rebuild lacked libgfortran5; runtime libs were
  ARMv6 anyway). python3.13 rebuilt without PGO (`nopgo`).
- `apt-get source` must use `--only-source`: `libftdi1` resolved to the old `libftdi`
  source through a binary package of the same name.
New packages must go through the factory (import or build) before the Pi can install them.

## Console login (2026-10-16)

- tty1 runs greetd with carbonian-greet (C greeter); greetd does PAM and the session. getty@tty1
  returns if greetd fails or carbonian-greet is removed. Tested end to end with a throwaway user
  and keys injected through TIOCSTI (wrong password, right password, logout).
- On the Pi 2 the first session of a user waits ~2 s for systemd's user manager; `loginctl
  enable-linger orian` keeps it running (about 5 MB) so the fade goes straight to the shell.
- The ~4 s "checking" after a wrong password is the PAM fail delay; kept on purpose.
- fbcon does not recolour text already on screen when the palette changes: palette fades must
  repaint every step.

## Guests in tmux panes: protocols, not app code (2026-10-17)

Firefox docked in a pane came out about 20 px up and left of its frame. Its window geometry
was right (26,23 inside a 1405x775 buffer): it was still drawing its own title bar and shadow.
- Docked guests are now `tiled` on every edge (xdg-shell), and the shell offers server-side
  decoration both through xdg-decoration and through `org_kde_kwin_server_decoration`, the
  one GTK 3 actually asks for. Both are protocols; any client benefits.
- That alone was not enough: with its tabs in the title bar (the default) Firefox insists on
  client-side decoration. `pref("browser.tabs.inTitlebar", 0)` in
  `/etc/firefox-esr/carbonian.js` (shipped by carbonian-theme) lets GTK take the server-side path:
  geometry 0,0, buffer equal to the window, aligned with the frame.
- Rejected: a Firefox patch (breaks "essentials follow upstream") and an `app_id` special case
  in the compositor. See principle 8 in vision.md.
- Pitfall: the compositor positions the surface at `-geometry.x/y`; a debug log of geometry vs
  buffer size on each commit is what showed the client, not the shell, was off.

## Who draws the title bar (2026-10-17)

The shell's frame has buttons the apps do not know about (float, space, console) and two they
do (maximize, close). Which frame a guest gets is decided by the decoration protocol it
negotiates, never by which app it is (principle 8):

| The client negotiates | The shell draws |
|---|---|
| server-side (xdg-decoration or KDE server-decoration), or no decoration protocol at all | the full frame: title, console, float, space, zoom, close |
| client-side: it draws its own bar | a minimal frame: the thin border in the pane colour and a small handle with the shell's own buttons (console, float, space) and, since 0.24.22, also maximize and close |

With a minimal frame the app's own buttons are mapped through xdg-shell to the tmux model (and since
0.24.22 the pill also has maximize and close: the theme empties the button layout of GTK and Chromium, so the app
often has none of its own; it may then show both):
- **maximize** (`request_maximize`) zooms the pane (tmux zoom);
- **minimize** (`request_minimize`) goes back to the pane's console: the app hides and the
  terminal in its pane shows, the same toggle as the console button and Super+`;
- **close** closes the app as usual.

The keyboard is the same in both modes (Super+` console, Super+T float, Super+M space,
Super+F zoom, Super+Q close). The user always sees one close and one maximize, whoever draws
them, and the shell's own actions are always on the shell's frame or handle.

Firefox drawing its own bar (client-side) is about 20 px up and left inside the minimal frame.
A WAYLAND_DEBUG trace and the shell's own log agree that the shell follows the protocol: the
main surface is 966x1022, the content subsurface sits at 20,20 and the declared window geometry
is 20,20 926x982, all consistent. Firefox, though, paints the visible window into the main
buffer at 0,0, outside the geometry it declares. That is Firefox's to fix; per principle 8 the
compositor does not compensate. The default (carbonian.js, server-side) is aligned.

## Neovim kept current (2026-10-17)

trixie has 0.10.4; the ecosystem (lspconfig, gitsigns, copilot.lua) wants 0.11+. sid's 0.12.4
needs tree-sitter 0.26, utf8proc 2.10 and parser source packages trixie lacks, so instead of
backporting that chain `factory/x86/build-neovim.sh` builds upstream 0.12.4 as one `neovim`
package (runtime included; Provides/Replaces neovim-runtime) with Neovim's own cmake.deps
bundling only tree-sitter, its 7 parsers, utf8proc and luv, offline from tarballs pinned by
deps.txt. Everything else comes from trixie (LuaJIT, libuv, unibilium, lpeg). Version
`0.12.4-0carbonian1`, below a future Debian `-1`. Checked installed on the boot VM: nvim 0.12.4
loads c, lua, vim, vimdoc, query and markdown. The editor alternative stays nano (30 < 40).

## Per user: nothing to provision (2026-10-18)

The experience lives in the system (/etc/zsh, /etc/tmux.conf, /usr/share/carbonian/foot,
/etc/carbonian), never in home directories: ~/.config files only override. A user made with
adduser, or one that existed before Carbonian, gets all of it at the first login; the one app that
insists on its own file (calcurse) is seeded by its wrapper on first run. Tested with a fresh
`adduser` user: banner, status line, tray, drawer, and reboot from the seat session.
Two gaps it showed, both fixed: the banner keyed on pane %0 (tmux outlives a logout now, so the
first pane of a new session is not %0: carbonian-shell marks it with CARBONIAN_LOGIN_PANE instead),
and reboot/poweroff needed polkitd (carbonian-desktop depends on it; Debian's rule lets the active
seat session do it).

## When the graphics break (2026-10-18)

A GPU that stops answering takes the compositor with it, and Ctrl+Alt+Fn too (the compositor
is what switches consoles). Seen on the boot VM: carbonian-shell blocked in vmw_fence_wait, every
atomic commit EBUSY. The ways back, in shell/rescue.md: the consoles (tty2-6); carbonian-rescue, a
root service reading evdev directly (Ctrl+Alt+Backspace held or twice; VirtualBox's host key
only taps, hence "twice"), which stops the compositor, never tmux, leaves the time in
/run/carbonian-rescue/at so carbonian-session carries on in text instead of logging out, and switches
to tty2; the "Carbonian (text, no graphics: the GPU free for CUDA)" boot entry (nomodeset carbonian.text); SysRq.

## Panels are tmux sessions (2026-10-17)

The drawer, the widgets, quick settings and the launcher are each a foot terminal on a tmux
session of their own, built by a small script (carbonian-drawer, carbonian-widgets, carbonian-quick,
carbonian-launch) and slid in by carbonian-shell as a "sheet": from the right, from the top, as a
card over the bar's end, as a card in the middle. One shows at a time; a click outside closes
it; each stays running when closed. Their content is terminal programs (btop, calcurse, fzf,
qalc, a curses panel), so they look like the rest, work the same over SSH or on the console,
and are changed in plain text (widgets.conf). The compositor only places them.

## Full screen the way a Mac does it (2026-10-17)

An app asking for full screen moves, if docked, to a space of its own to the right (the tmux
window it gets is an ordinary one: it can be split, left and come back to) and takes the
whole screen there, status line included; Super+Left/Right and Alt+1..9 still reach the other
spaces. Leaving full screen takes it home next to the panes it left. A guest of its own has no
space and covers the screen until it comes back. SDL's own test suite (libsdl2-tests) found
this missing: its video suite passes since.

## Gestures (2026-10-17)

Three fingers are the shell's, the rest the apps' (pointer-gestures). Sideways: spaces, the
space following the fingers (an eighth of the screen, or a flick, commits; at the last space
it only gives a little). Up: the overview. Down: the widgets, pulled following the fingers.
A three-finger tap (libinput's middle button, from a touchpad): the drawer. libinput reports
no four-finger taps. Tested without hardware: a uinput touchpad (python3-evdev) that libinput
takes for a real one.

## One palette for everything, chosen on the system (2026-10-17)

Colours lived in many places: compiled into the compositor's files, in the GTK theme, in tmux,
in the console's vtrgb, in btop and vim themes made at build time. Now a palette is a TOML file
(branding/palette/palettes: carbonian, forest, ocean, wine, solarized, grey): the sixteen ANSI colours,
slot 5 the accent whatever its hue (programs that say "magenta" mean Carbonian's colour), and a few
tones. carbonianpalette.py renders every colour file from one. On the system carbonian-palette writes
the choice (/etc/carbonian/palette) and makes /var/lib/carbonian/palette, which every package reads:
the console and the boot splash (vtrgb), the compositor and the login screen (palette), foot,
tmux, btop, vim and neovim (links), the GTK theme (an @import). It is not all live by design:
it makes the files and refreshes what runs (setvtrgb, OSC 4/10/11 to each terminal, btop's
SIGUSR2, the compositor's SIGRTMIN+3); a GTK app takes it at its next start. From the seat it
runs as carbonian-palette@NAME.service, which a polkit rule allows; quick settings has a tile.
The boot was reviewed frame by frame (VirtualBox screenshots) in three palettes: the splash's
shards are lit in the accent (hue turned, light kept), the background rises to the palette's,
the login screen, the session and the logout keep it. Left: right after a change, the next boot
can show the previous palette for a tenth of a second (the console's last picture). The Pi's
kernel logo is compiled into its kernel and stays lilac.

## The Pi 2 again: the same Carbonian, measured there (2026-10-18)

Everything the x86 VM got (palettes, panels, overview, gestures) went to the Pi 2 through the
factory, with the curation per platform: carbonian-rice is the terminal programs every Carbonian gets;
the hardware's packages are carbonian-desktop's, built per architecture from
branding/carbonian-desktop/platform-<arch>. The Pi 2's list is empty on purpose: wired Ethernet
under networkd, HDMI sound without a mixer, no radios, backlight or battery, 1 GB; the quick
settings leave out the tiles whose backend is missing.

Measured on the Pi with a frame probe (/tmp/carbonian-debug-frames), strace and per-process CPU,
in a script driving the session (tools in the session's scratchpad: a uinput keyboard and
pointer without python3-evdev). What cost, and what was done:
- Reading a 1920x1080 texture back, or uploading one, costs the Pi tens of ms (vc4 tiles on
  the CPU). The slide's picture holds the terminal's buffer instead of copying it; the
  overview's pictures are drawn small on the GPU and only that is read; the overview's
  tiles are their own small canvases (wlroots 0.18 uploads a whole buffer whenever one is
  set, damage or not). The still status row keeps copying its band: holding the live buffer
  makes each new terminal frame a new texture, a full upload.
- A full-screen terminal redraw is ~30 ms of upload whatever the compositor does (foot is
  wl_shm only): a new space and a pane resize pay it. A border drag asks one resize at a time
  and lights the border where the pointer is, so it keeps up at the speed the Pi has.
- At rest the session took ~60% of the CPU: a panel program failing at once (the calendar
  without calcurse) respawned in a loop, and tmux, built with systemd, starts every pane in a
  scope over D-Bus. Respawns now pause when a program dies young. Freezing the
  closed panels (the cgroup freezer) took the rest (~6%) away, but a frozen program does not
  act on a logout's SIGTERM: the user's manager waited 90 s on them. Taken out again; the panels
  run while hidden.
- neovim 0.12's bundled dependencies were downloaded at build time on x86 (cmake.deps takes
  no outside download directory): offline now, as the factory needs (0.12.4-0carbonian2).

## A control socket instead of signals (2026-10-18)

The panels, the overview and the palette were asked for with signals (SIGUSR1/2, SIGRTMIN+n):
no arguments, no answer, a pid to find (pkill read all of /proc: ~100 ms on a Pi 2 at each
click on the status line), one signal per action, and dash's kill took no RTMIN+n names (two
glyphs stopped working). Now carbonian-shell listens on $XDG_RUNTIME_DIR/carbonian-shell.sock, as
sway, Hyprland and niri do: carbonian-ctl sends one line and prints the answer. The socket is the
session's (the login screen has its own), owner only. The signals stay for one version.

Measuring there (see "The Pi 2 again") also showed: carbonian-cast's screencopy of every frame took
~65% of a Pi 2 (disabled at boot; started only to record), and reading a GPU picture back stalls
the compositor (the overview's pictures now stay on the GPU).

## Responsiveness, measured (2026-10-18)

Found and fixed with the frame probe, strace, perf (in the VM) and per-process CPU, the VM first
and then the Pi 2:
- Reading a GPU picture back stalls the compositor until the GPU is done (closing the widgets:
  1.2-1.5 s in the VM, 1.4 s to 28 ms now): the overview's pictures stay on the GPU.
- The overview drew a full-screen canvas on the CPU and sent it again at each hover and each key
  of its search (8 MB): now a scene rectangle, small canvases per tile and for the search.
- After the overview or a panel went, a click with the pointer unmoved went nowhere.
- tmux's status script started seven programs every 3 s (46 ms a call on the Pi): two now.
- Status line glyphs: pkill read all of /proc (~100 ms on the Pi) before the panel moved; with
  the control socket, carbonian-ctl answers in 14-41 ms there, a process start included.
On the Pi, from a key or a click to the first frame of a panel: 5-60 ms. At rest the compositor
uses ~4 ms of CPU a second; the hidden panels' programs (btop, cbonsai, the quick settings'
polling) ~50 ms a second together.

## 2026-10-18: Obsian is now Carbonian; Oliva is the default palette

The name Obsian collided with a live Brazilian software product (obsian.com.br). The distribution,
its packages (`carbonian-*`), commands, paths (`/etc/carbonian`, `/usr/share/carbonian`, ...), apt
suites and the site were renamed Carbonian. See distribution.md, "The name". The default palette
moved from the lilac one (kept, as `lilac`) to `oliva`, carbonado green. Machines installed before
the rename are moved over once by hand (packages purged and installed again, `/etc/obsian` carried
to `/etc/carbonian`); there are no transitional packages, since nothing was published.

Open after the rename: version suffixes. Every package the factory rebuilt carries `+obsian` in
its version (`+obsian+b1` on the Pi, `-0obsian2` / `+obsian1` for neovim, tmux, foot, grub and
wlroots on x86), and `c` sorts before `o`: the same upstream version rebuilt as `+carbonian+b1`
would be older than what is installed, and apt would not take it. Until a rebuild meets a new
upstream version, the factory needs a suffix that sorts after `+obsian` (or the next revision).

## 2026-10-18: Secure Boot over a quiet GRUB

carbonian-x86 no longer carries a rebuilt grub2 (`--enable-quiet-boot`): Debian's signed shim and
GRUB only match Debian's grub2, and the live ISO did not boot with Secure Boot on. The boot is
still quiet (hidden menu, no "Loading" lines); see factory/x86/grub2.md.

## 2026-10-18: a Carbonian archive key

The archive was signed by "Obsian Archive Signing Key <obsian@localhost>". The new key is
`85D28FA9931C36649E7DEF0AF9947024C67ABBA6`, "Carbonian Archive Signing Key <archive@carbonian.org>"
(ed25519, until 2029-10-17). During the move the archive is signed by both, and carbonian-release
(13.0+carbonian32) installs /usr/share/keyrings/carbonian-archive-keyring.gpg with both; once every
machine has that release, the old key leaves the keyring and SignWith.

## 2026-10-19: Wayland only

Carbonian is a pure Wayland experience. carbonian-shell has no XWayland support, the `xwayland`
package is not installed, and no Carbonian package depends on it. This is how things already
stood; this entry makes it the rule.

Why:
- **The guests already speak Wayland.** On 2026-10-19, Chromium 155, VS Code 1.142 (Electron)
  and GIMP 3.0 all ran natively, with no flags, once the session exported
  `XDG_SESSION_TYPE=wayland` and `XDG_CURRENT_DESKTOP=carbonian`.
- **One kind of window.** X11 windows bring their own ideas of focus, placement, stacking and
  decorations. Fitting them into "a guest docked in its pane" would mean a second code path in the
  compositor, against principle 8.
- **Isolation.** Under X11 every client can read every other client's input and screen. Under
  Wayland they cannot.
- **Cost.** An X server is memory, startup time and attack surface, and the Pi 2 is the yardstick.

How an X11-only program can be let in, one at a time:
1. **The test.** All of these must hold:
   - it matters to the people Carbonian is for;
   - it has no native Wayland build, and none is coming;
   - no flag or environment variable fixes it (Ozone, `GDK_BACKEND`, `QT_QPA_PLATFORM`,
     `SDL_VIDEODRIVER`, Wine's Wayland driver);
   - no curated alternative does the job.
2. **The record.** Each program let in gets an entry here: the program, the reason, and the
   date to look at it again (a native port often follows within a year).
3. **The mechanics, built only for the first program let in:**
   - XWayland started on demand, when that program asks for a display, and never by default;
   - X11 windows treated as ordinary guests (dock, float, full screen), with no
     per-application code;
   - the program launched through a curated entry that sets `DISPLAY`, so other programs never
     see an X server and quietly choose X11.

Where this is expected to hurt (to weigh when it comes up): games through Steam and
Wine/Proton, until Wine's Wayland driver matures; old Java (Swing/AWT) applications; Electron
apps too old for Ozone; proprietary tools shipped as X11-only builds.

## 2026-10-19: wlroots 0.20 on x86

carbonian-shell 0.24 is built on wlroots 0.20.2 (was 0.18.2). It is Debian sid's package rebuilt
for trixie (factory/x86/wlroots-0.20), and needs newer libraries than trixie has:

- **From sid, rebuilt as `~carbonian13+1`:** wayland 1.26, libdrm 2.4.134, pixman 0.46.4.
- **From trixie-backports, as they are:** libxkbcommon 1.13.1. Every binary package of
  libxkbcommon goes into the archive together (libxkbcommon0, -x11-0, libxkbregistry0, -tools). A
  newer libxkbcommon0 next to trixie's libxkbcommon-x11-0 makes apt remove what needs the x11 one,
  such as fcitx5 and mesa-utils; that happened on the Dell before the set was complete.

Why now rather than adding protocols to 0.18 first:

- The protocols that were still missing barely change between versions.
- 0.19 and 0.20 bring the ones 0.18 cannot have:
  - explicit sync in the renderers;
  - xdg-dialog, xdg-system-bell, xdg-toplevel-icon and -tag;
  - ext-image-copy-capture and ext-data-control (0.20 deprecates wlr-screencopy and
    wlr-data-control, which stay for now);
  - ext-workspace and colour management.
- The Vulkan renderer is built in (x86 only).

What the API change touched in the shell:

- presentation-time v2;
- `wlr_surface_get_extents`, and the xdg surface's `geometry` field;
- `wlr_swapchain_acquire` without the age;
- the tablet and text-input signal names.

Night light is no longer its own commit. The colour table goes into the screen's gamma LUT with
the frame's commit, because the separate commit raced the page flips (EBUSY). The GLES2 renderer
ignores a colour transform given to the scene; only Vulkan applies one.

The NVIDIA's own driver (550) still cannot show the HDMI port with either renderer:

- GLES2: "Failed to create FBO";
- Vulkan: `getMemoryFdPropertiesKHR` fails importing the Intel's buffers.

The limit is the driver. 580, the last branch for Pascal, is the next thing to try.

Not yet:
- fifo and commit-timing, which are not in 0.20;
- colour management, which needs the Vulkan renderer as default;
- ext-workspace;
- the Pi (armhf).

## 2026-10-19: no telemetry; an opt-in hardware report

Carbonian never reports anything on its own. `carbonian-survey` shows a short report of the
machine and what works on it, and sends it only on a yes. It never includes identifiers, addresses,
serials or files. The server keeps neither IPs nor exact times, and a code deletes a report.
docs/survey.md has the fields, the server, and the planned test drive.

## 2026-10-19: features by what the machine has, not by build

One build per architecture; the session finds out what the machine has (`carbonian-ctl caps`) and
turns features on or leaves them off. Vulkan is built in on x86 but GLES2 stays the default. The Pi
2 stays a target on GLES2 and pixman, with what cannot work there marked rather than removed
(docs/hardware/README.md).
