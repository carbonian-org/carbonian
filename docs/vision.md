# Carbonian: vision

**The most beautiful command-line distribution there is.**

Beautiful distributions put their effort into the desktop; terminal distributions put theirs
into being small. Carbonian takes the terminal itself as the product: every moment from power-on
to power-off is designed, and every program it ships is chosen for how it looks and feels in
a terminal, then rebuilt by the factory to fit.

## Principles

1. **The terminal is home; graphics are guests.** The user lives in text. A graphical program
   (a browser, mostly) may be called from the terminal and goes away when closed. There is no
   desktop to decorate.
2. **Every moment is signed.** Boot, login, the wrong password, logout, shutdown: each has its
   own motion, and they belong together (boot and shutdown load and unload the obsidian shards;
   logout dissolves the session and prints the login back).
3. **One palette, everywhere.** The Carbonian palette is the single source for the console,
   the prompt, `ls`, and every curated program's theme. Change it once, it changes everywhere.
4. **Beautiful in 16 colours first.** If it looks right on the Pi's Linux console (16 colours,
   bitmap font), it looks right anywhere; modern terminals over ssh or on a desktop only add.
5. **Curation over quantity.** One program per job, themed and tested on the console.
6. **Fast is part of beautiful.** Animations never hold the system back; the Pi 2 is the
   benchmark. If it is smooth on a Cortex-A7, it is smooth everywhere.
7. **Built, not configured.** The factory rebuilds what ships, so fixes and looks can go into
   the programs themselves (a colour scheme in htop, a logo in the kernel) when config is not
   enough.
8. **The shell speaks protocols; the real world lives in curation.** The compositor implements
   standard Wayland protocols (xdg-shell states, xdg-decoration and the KDE server-decoration
   GTK 3 uses, the geometry a client declares) and never contains code for a particular
   application: no `app_id` checks. When an app does not fit, it is fixed where the app is
   configured, as a declarative file in the curation layer (prefs, environment, theme), so the
   cost of each misfit stays visible in one place. Patching the program itself (7) is the last
   resort, and never for the essentials, which follow upstream (tmux, Neovim, the browser).
9. **Wayland only.** Every guest is a Wayland client. There is no X server, and XWayland is not
   installed or depended on. An X11-only program is not a guest until it has been weighed on its
   own and let in explicitly, with the reason written down (decisions.md, "Wayland only").
10. **Nothing is collected without you.** No telemetry, no background reports, no identifiers. A
    hardware report exists only when someone runs `carbonian-survey`, reads it and says yes, and a
    code deletes it later (survey.md).
11. **One build, every machine.** What a machine can do is found when the session starts, and
    features turn on or stay off accordingly. The Pi 2 is the floor, kept even when parts of
    the newest work cannot run on it (hardware/README.md).

## Where it stands: the shell flow (after v0.1.0-beta)

v0.1.0-beta was the console flow (fbcon, carbonian-greet). The shell flow replaces it on KMS
displays; the console one stays as the fallback.

| Moment | Package | What happens |
|---|---|---|
| Boot | kernel, carbonian-splash | the shards are born dim and light up with real boot progress, go out, and black rises to the Carbonian background |
| Login | carbonian-shell -g (greetd, via carbonian-greet) | drawn by the compositor on the GPU: banner and fields fade in, typing ahead while greetd prepares, the logo pulses while checking, ACCESS DENIED / GRANTED stamped |
| Session | carbonian-shell + foot + tmux | the terminal fades in from the background and opens in tmux (session `main`); a graphical guest (glgears) lives in the tmux pane it was started from: the compositor asks tmux where the panes are, puts the guest over its pane, follows splits, zoom, window switches and tmux 3.8 floating panes, and hands the keyboard to tmux for Alt+key and the prefix (the dock, `shell/src/dock.c`). Frame buttons: float/tile, zoom, close; Super+T, Super+F, Super+Q. A guest not started from a pane is centred. GL clients on the GPU (glgears, carbonian-glinfo) |
| Logout | carbonian-shell | the terminal goes, the login screen fades back in; nothing of the console shows in between |
| Shutdown / reboot | carbonian-shell, carbonian-splash | a curtain in the background colour (logind PrepareForShutdown, delay inhibitor), then the shards go out one by one |

Graphics stack on the Pi 2: the lean Carbonian Mesa (vc4 only, EGL + GLES2 + GBM, Wayland, no
LLVM or X), libglvnd, wlroots with GLES2, carbonian-shell. Development loop: the x86 VM
([x86-dev-vm.md](x86-dev-vm.md)), whose screendump checks transitions frame by frame.

## Roadmap

What comes next, in order. Each stage is something a user can feel, and ends with a release to
the archive. The reasons and the comparison behind the order are in
[compare-gnome.md](compare-gnome.md) and the research of 2026-10-19 (other compositors and
distributions). Done items move to the milestones below.

### 1. Beta to the first users (private)

Already in place:
- the installer: `carbonian-install`, tested in QEMU (UEFI);
- the live ISO, which also boots in VirtualBox (UEFI).

To do:
- [ ] the installer on real machines, in BIOS mode, with Secure Boot on, and on VMware;
- [ ] the archive key move finished (one key, `SignWith`), and a signed `SHA256SUMS` for the ISO;
- [ ] a public ISO without the archive password; repositories split again (distribution.md);
- [ ] the open guest bugs: the GIMP welcome window's offset, and guests started from another
  screen's panes floating instead of docking.

### 2. Everyday basics

- [x] **idle-inhibit**: a playing video keeps the screen on (0.23).
- [x] **Idle and lock** (0.23; the lock is swaylock in the palette for now, the login-screen look is still to come):
  - ext-idle-notify, plus a policy (dim, lock, screen off);
  - a lock screen drawn like the login screen (shards, the same fields) on **session-lock**, so a
    crash keeps the screen locked;
  - locking on suspend and on lid close.
- [x] **fractional-scale**, with a scale picker in the Screens tile (only scales that give whole
  logical sizes).
- [x] **cursor-shape**, **xdg-foreign** (0.23), **xdg-dialog**, **xdg-system-bell** (0.24): portal dialogs over the
  right window, themed cursors, the bell as a flash of the status line.
- [x] **keyboard-shortcuts-inhibit** (0.24): VMs and remote desktops get Super; a toast says so, Super+Esc takes it back.
- [x] **Screenshots** (0.23.1): the Print key with grim and an area picker drawn by the shell.
- [x] **Sharing indicator** (0.23.1): while a screencast is active, the status line shows it.
- [x] **Night light** (0.23.1): the compositor sets the gamma tables itself (gamma-control for third-party tools, and a shader where the GPU has no gamma table, still to come).

### 3. Input and accessibility

- [x] **text-input-v3 + input-method-v2** (0.23): fcitx5 and IBus, with the candidate list drawn by the
  shell in the palette.
- [x] **pointer-constraints + relative-pointer** (0.23): games, Blender, VM clients.
- [x] **tablet-v2** (0.23): pen pressure for Krita, GIMP and Xournal++.
- [ ] **Accessibility**:
  - reduced motion published through the settings portal;
  - a high-contrast palette;
  - sticky and slow keys (xkb);
  - a zoom on the screen in use.
- [ ] **Gestures**: four fingers for the drawer and quick settings; settings for the touchpad in
  the quick panel.

### 4. Graphics

- [x] **wlroots 0.20** (carbonian-shell 0.24, x86; the Pi still on 0.18):
  - color-management (HDR later);
  - ext-image-copy-capture;
  - ext-workspace, for third-party tools that want spaces.
- [ ] **Explicit sync** (linux-drm-syncobj; wlroots 0.18's GLES2 renderer has no timeline support, so it waits for 0.19) and an NVIDIA driver 555+ (from NVIDIA's own repository
  or backports). Then the HDMI on the NVIDIA with its own driver, or the Vulkan renderer in the
  lean wlroots: CUDA and the external screen together.
- [ ] **Direct scanout** for full-screen guests; **tearing-control** for games (opt-in).
- [ ] **Animations on springs**: a swipe's release speed carried into the slide.

### 5. Continuity

- [ ] **No modeset between moments**: boot, login and session keep the mode, with a handoff file
  between them.
- [ ] **Guests restored**: graphical guests come back in their panes after login (tmux already
  restores the terminals). xdg-session-management when toolkits use it, a curated relaunch list
  until then.
- [ ] **Remote Carbonian**: `carbonian-shell --remote HOST`, a Carbonian rebuilt from another
  machine's tmux over SSH (the vision below).
- [ ] **Pi 5** (arm64) on the same factory.

### Testing on more machines, all along

- [x] `carbonian-ctl caps`: what the compositor found on the machine (0.24).
- [x] `carbonian-survey` and its server: an opt-in hardware report (survey.md), written; the server
  is not deployed yet.
- [x] A public page of the machines Carbonian has run on, with a call to test it (site/tested.html).
- [x] `carbonian-hwcheck`: the Dell's battery as a script and a report (survey.md).
- [ ] The test drive: a persistent live stick that tests the machine unattended and offers the result
  with the survey (survey.md).
- [ ] The machines at hand: the Dell (done), an RTX 3050 notebook, an Intel Core Ultra notebook.
  Wanted from others: AMD and ARM.

### Curation, all along

- The 50 most used desktop programs on Linux (Debian popcon, Arch pkgstats, Flathub's counts),
  each marked: native Wayland or not, which protocols it needs, its curated settings. That list
  decides what each stage above must make work.
- X11-only programs only through the test in decisions.md ("Wayland only").

## Beyond the Pi: x86 as an overlay

The archive has one distribution per target: **carbonian-pi2** (armhf, the full rebuild for the
Pi 2's Cortex-A7), **carbonian-x86** (amd64, the layer over Debian), and later **carbonian-pi5**
(arm64). The old name **carbonian** is the pi2 one frozen on 17/10/2026, kept for a while.

To put Carbonian on a Debian trixie amd64 install (with the standard kernel, which has KMS):

    curl -fsSL https://deb.carbonian.org/carbonian.gpg | sudo tee /usr/share/keyrings/carbonian-archive-keyring.gpg >/dev/null
    printf 'Types: deb
URIs: https://deb.carbonian.org
Suites: carbonian-x86
Components: main
Signed-By: /usr/share/keyrings/carbonian-archive-keyring.gpg
' | sudo tee /etc/apt/sources.list.d/carbonian.sources
    sudo apt update && sudo apt install --no-install-recommends carbonian-desktop && sudo reboot

`--no-install-recommends` matters on this first install only: Carbonian's apt settings (99carbonian, in
carbonian-desktop) are not there yet, and stock apt would add everything the packages merely recommend
(R's compilers, Java, TeX: 1.8 GB instead of about 600 MB). After it, apt is lean by itself.

The Pi build rebuilds the whole archive because the reason exists there (Cortex-A7, NEON).
On x86 there is no such reason, so Carbonian there is a layer, not a distribution rebuilt from
scratch:

- **Base:** stock Debian trixie amd64 (kernel, Mesa with virgl/llvmpipe, systemd, everything).
- **Layer:** an `carbonian` apt repository pinned above Debian that carries only the curation:
  our own packages (carbonian-shell, the greeter, splash, theme, release, zsh, gears/glinfo,
  devtools) and Debian packages patched for the palette or for function (foot ligatures,
  the lean wlroots, later htop and others).
- **Install:** minimal Debian, add the Carbonian source, `apt install --no-install-recommends carbonian-desktop`
  (a metapackage that pulls the experience in).
- **Factory:** the same recipe (factory/patches, native packages) with a second, small
  target: amd64 over Debian, a few dozen packages instead of thousands.

First use: a QEMU VM (virtio-gpu, virgl when the host allows) as the development loop for
the portable code (drawing, the compositor, windows), so it is tested without waiting on
the Pi. The lean Mesa stays a Pi thing; x86 uses Debian's.

## Tools

- `tools/fbrec`: records the console framebuffer (30 fps on a Pi 2) and turns captures into
  MP4, for QA and for showing Carbonian.

## Vision: one compositor into another (not planned yet)

A direction to keep in mind, not a commitment. The desktop is tmux, and carbonian-shell already
builds it from what tmux says on control mode, a text stream. Text crosses SSH. So a Carbonian on
one machine could connect, one to one, to the Carbonian of another, over SSH (Tailscale, a tunnel)
and rebuild there everything it shows here: the panes, the spaces, the overview, the panels, live,
as they are on the remote screen. You open a laptop and you are on your desktop at home, nothing
carried, the work running where it always runs.

- What crosses: tmux control mode for the layout, the pane contents for the terminals; graphical
  programs, which run on the remote side, would need a Wayland forwarder (waypipe) to come along.
- Local or remote: the laptop's Wi-Fi, volume, brightness and battery stay local; the widgets, the
  drawer and the sessions are the remote machine's. A panel says which machine it belongs to.
- Reconnecting: the link drops, the compositor says so and attaches again; tmux on the other side
  never notices. (mosh does not fit: control mode needs a continuous stream.)
- A first step: `carbonian-shell --remote HOST`, or a "remote session" at the login screen, where
  every `tmux` the compositor starts becomes `ssh HOST tmux`.

## Vision: the shell beyond one screen and one GPU (not planned yet)

Directions to keep, next to the remote one above. None is scheduled; each is written down so
that what we build now does not close the door on it.

### Several screens

Built in carbonian-shell 0.21 (19/10/2026, the Dell 7567 with a Dell P2219H on its HDMI):

| Mode | What it means |
|---|---|
| Extended | each screen shows a space of its own: the main screen the session's tmux, every other screen a terminal on a tmux session grouped with it (`<session>-<screen>`): the same spaces, a current space of its own |
| Mirrored | the same picture on both (a projector) |
| Laptop only | the laptop's panel; the others off |
| External only | the monitors alone (a laptop closed on a desk) |

- Super+P takes the next mode (and says which); `carbonian-ctl display [mode|next|primary NAME|auto]`;
  a Screens tile in the quick settings.
- The main screen (the terminal, the panels) is chosen, else the laptop's panel. The mode and the main
  screen are remembered per set of monitors, each known by make, model and serial: plug the same
  monitor in again and both come back.
- The screen in use (the window with the keyboard) decides: guests open, maximize and go full screen
  there, panels open there, Super+Left/Right and the swipe change that screen's space.
- Leaving extended folds the other screen's tabs into the one left: the space it showed comes along
  when it was in use; nothing is lost, the spaces were the main session's all along.

**The same space on several screens.** Because the screens are clients of one grouped tmux session,
two screens can show the same space at once, live: the same panes on both, typing on either. Nothing
to glance across for: what is on one screen can be on the other. With screens of different sizes
tmux sizes a shared space to the smaller (`window-size` can follow the last one typed on instead).
It is the same mechanism as the remote vision above, with the other screen on another machine.

Still to do:
- Guests started from a pane on a screen beside the main one float on that screen instead of docking
  in their pane (the compositor follows the main session's panes only).
- The standard protocol for screen configuration (wlr-output-management), so `wlr-randr` and kanshi
  work as well.
- The boot, the login screen and the shutdown on every lit screen; today they are on the main one.

### GPUs

`/etc/carbonian/display.conf` already chooses which GPUs the compositor drives (carbonian-shell
0.20.4):

| Setting | Meaning |
|---|---|
| `gpu boot` (default) | the GPU that shows the boot only: a laptop's dedicated GPU sleeps |
| `gpu all` | every GPU, for screens wired to the dedicated one |
| `gpu other` | everything drawn on the dedicated GPU: for testing it |

Programs choose their GPU on their own (`DRI_PRIME=1`), which is enough for OpenGL and Vulkan.
What it is not enough for:

- **Compute (CUDA: TensorFlow, PyTorch).** That needs NVIDIA's own driver, not nouveau. It is a
  backend of its own: the driver from Debian's non-free, its kernel module built by DKMS, and,
  with Secure Boot on, that module signed by a key of ours that the machine trusts (MOK
  enrolment at the first boot). Working on the Dell since 19/10/2026 (CUDA 12.4, PRIME offload
  through `carbonian-dgpu`), at a price: with driver 550 the compositor cannot draw a screen wired
  to the NVIDIA, so `carbonian-gpu-driver` picks one or the other per boot.
- **Switching on the fly.** Moving the session between GPUs without logging out stays out of
  scope; a choice per login is enough for now.

### One compositor from the login to the session

Today the login screen (carbonian-shell as `_greetd`) and the session (carbonian-shell as the
user) are two processes. Between them, for 0.9 s, the screen shows the console in the very same
background colour, so nothing can be seen, but the two cannot share an animation. One compositor
could start as root, authenticate through PAM, register the session with logind, and give up root
while keeping the display, as `login` does on a console, so the login screen would dissolve into the
session itself. The price is a compositor that runs as root before the login, which is the very
thing Wayland moved away from. Worth it only for transitions that cross the login.

## Milestones

| Date | Milestone |
|---|---|
| 19/10/2026 | First install on real hardware: the Dell Inspiron 15 7567, on its NVMe ([hardware/dell-inspiron-7567.md](hardware/dell-inspiron-7567.md)). |
| 19/10/2026 | The session drawn on both of a laptop's GPUs: Intel HD 630 (i915) and NVIDIA GTX 1050 Ti (nouveau), with `gpu boot` and `gpu other`; GL clients on either one at 60 FPS. |
| 19/10/2026 | CUDA on Carbonian: NVIDIA's driver 550 and CUDA 12.4 on the Dell's GTX 1050 Ti; Chromium, VS Code and GIMP as guests, on Wayland, with no flags. |
| 19/10/2026 | Boot to shutdown recorded on real hardware and clean: no kernel text, the shards held until the login screen, the login with a wrong and then the right password, logout, and reboot. The recorder (carbonian-rec) captures what the GPU scans out from before systemd starts. |
