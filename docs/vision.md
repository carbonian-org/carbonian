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

## Next

1. **Phase 2, rest.** The shell takes the boot over from the splash (the shards continue in
   the compositor, the login screen comes up while they animate: no empty background between).
2. **Phase 3.** Workspaces, notifications, a lock screen; more guest programs.
3. **Curated programs.** A patched htop, yazi, lazygit + delta, glow, circumflex,
   asciiquarium; terminal browsers.
4. **Platforms.** Pi 5 (arm64) with a multi-arch factory (v3d in the lean Mesa); x86 as an
   overlay over Debian (below).
5. **Packages on demand.** `apt install` of something not in the archive queues it for the
   factory, with its build and runtime dependencies.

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
    sudo apt update && sudo apt install carbonian-desktop && sudo reboot

The Pi build rebuilds the whole archive because the reason exists there (Cortex-A7, NEON).
On x86 there is no such reason, so Carbonian there is a layer, not a distribution rebuilt from
scratch:

- **Base:** stock Debian trixie amd64 (kernel, Mesa with virgl/llvmpipe, systemd, everything).
- **Layer:** an `carbonian` apt repository pinned above Debian that carries only the curation:
  our own packages (carbonian-shell, the greeter, splash, theme, release, zsh, gears/glinfo,
  devtools) and Debian packages patched for the palette or for function (foot ligatures,
  the lean wlroots, later htop and others).
- **Install:** minimal Debian, add the Carbonian source, `apt install carbonian-desktop`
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
