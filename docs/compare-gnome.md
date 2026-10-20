# carbonian-shell next to GNOME (Mutter + gnome-shell 51)

State on 2026-10-19: carbonian-shell 0.24.0 (wlroots 0.20; the table was first made against 0.22.2) against GNOME 51 (16 Sep 2026).
GNOME's facts come from Mutter's source (`main`, 51.1) and from the NEWS files and release notes
for 48–51. The research notes, with sources, were kept outside the tree. Items marked "not
verified" could not be checked first-hand.

The two are not the same kind of thing. GNOME is a general desktop: one process, a compositor in
C (libmutter) and the whole UI in JavaScript. Carbonian is a terminal desktop: a small C compositor
whose layout *is* tmux. The comparison is for finding what a user would miss, not for copying
GNOME's shape.

## Wayland protocols

| Protocol | GNOME 51 | Carbonian 0.22 | What it is for |
|---|---|---|---|
| xdg-shell | v7 | yes | windows |
| xdg-decoration | **refused** (client-side only) | yes: the pane is the frame | server-side frames |
| KDE server-decoration | no | yes (GTK 3) | the same, for GTK 3 |
| viewporter, single-pixel-buffer, presentation-time, linux-dmabuf | yes | yes | basics |
| fractional-scale | yes (stable since 50) | yes (0.23) | sharp 125%/150% |
| linux-drm-syncobj (explicit sync) | yes (since 46.1) | where the renderer and display can (0.24; not on the Dell's GLES2) | NVIDIA 555+, Vulkan |
| color-management v2, HDR | yes (HDR since 48) | **no** (needs wlroots 0.19) | HDR, wide gamut |
| cursor-shape | v2 | v1 (0.23) | themed cursors chosen by apps |
| idle-inhibit | yes | yes (0.23) | video does not blank the screen |
| ext-idle-notify | no (D-Bus IdleMonitor) | yes (0.23) | lock on idle, "away" |
| session-lock | no (lock is inside the shell) | yes (0.23) | a lock that holds if the locker crashes |
| text-input-v3 | v2 (51) | v1 (0.23) | input methods (CJK, emoji) |
| input-method-v2 | no (IBus in the shell) | yes (0.23) | fcitx5 |
| pointer-constraints, relative-pointer | yes | yes (0.23) | games, Blender, VM clients |
| tablet-v2 | yes | yes (0.23) | pen pressure (Krita, GIMP) |
| pointer-gestures | v3 | yes | gestures forwarded to apps |
| xdg-activation | yes | yes | focus handover between apps |
| xdg-foreign v1+v2, xdg-dialog | yes | yes (0.23, 0.24) | portal dialogs over the right window |
| keyboard-shortcuts-inhibit | yes (asks the user) | yes, Super+Esc takes them back (0.24) | VMs and remote desktops take Super |
| xdg-system-bell, toplevel-drag, toplevel-tag | yes | bell and tag (0.24); toplevel-drag no | bell, tab dragging, window tags |
| xdg-session-management | yes (no session manager yet) | no | apps restored after login |
| drm-lease | yes | no | VR headsets |
| data-control | **refused** | yes | clipboard managers, `wl-copy` |
| wlr-screencopy | **refused** (PipeWire portal) | yes | grim, xdg-desktop-portal-wlr |
| wlr-output-management | **refused** (D-Bus DisplayConfig) | yes (since 0.22.1) | wlr-randr, kanshi |
| virtual-keyboard | no | yes | input tools |
| virtual-pointer, output-power, security-context, content-type, alpha-modifier | no (D-Bus, portals) | yes (0.24) | wayvnc, wlopm, Flatpak, players |
| ext-image-copy-capture, ext-data-control | no | yes (0.24) | the standard successors of screencopy and data-control |
| gamma-control | no (night light in gsd) | yes (0.24, and night light of its own) | wlsunset, gammastep |
| layer-shell | **refused** | no (panels are tmux sessions) | third-party bars, launchers |
| tearing-control | no (open since 2024) | yes (0.24) | games without vsync |

Each side refuses what its model makes unnecessary. GNOME keeps third-party tools out and does
everything inside the shell. Carbonian speaks the wlroots tool protocols (data-control,
screencopy, output-management) and leaves the rest to curation.

## Where Carbonian is ahead, or different by design

- **Footprint.** On the Dell, the whole session uses 0.85 GB of system RAM:
  - carbonian-shell at 145 MB RSS (with two GPUs mapped);
  - foot, tmux and the helpers, all counted, about 350 MB RSS.

  A GNOME session idles around 0.9–1.6 GB, with gnome-shell itself at 200–400 MB (anecdotal; not
  verified). The Pi 2 runs the same shell.
- **No JavaScript in the compositor.** GNOME's UI and extensions run in the compositor process,
  so a GC pause or a broken extension stalls or crashes the desktop. Carbonian's panels are
  ordinary programs in tmux sessions: a crashed panel is a crashed program.
- **Frames for everyone.** GNOME refuses server-side decorations for Wayland apps; a guest in
  Carbonian is framed by its pane, the same for every toolkit.
- **Login to session.** GDM's handoff is not flicker-free; GNOME calls the fix kernel plus Mutter
  work. Carbonian's boot, login, logout and shutdown were recorded frame by frame on the Dell and
  show no text and no black frames.
- **Sessions survive.** GNOME has no session restore in 51. A Carbonian session *is* a tmux
  session: it outlives logout, and the terminals come back as they were. Graphical guests do not
  yet.
- **Several screens.** Each screen beside the main one has spaces of its own, and they go home
  when the monitor comes back. GNOME's default makes secondary monitors "sticky" (workspaces only
  on the primary), and hotplug hangs were still being fixed in 51.
- **X11.** Both are Wayland-only now (GNOME removed its X11 session in 50). GNOME still starts
  Xwayland on demand for X11 apps; Carbonian has none (principle 9).

## Where GNOME is ahead (what a user would miss)

1. **Everyday protocols:**
   - **idle-inhibit:** the screen blanks during a video;
   - **fractional scaling:** 2K and HiDPI screens;
   - **cursor-shape**;
   - **xdg-foreign and xdg-dialog:** portal dialogs over the right window;
   - **keyboard-shortcuts-inhibit.**
2. **Lock screen and idle.** GNOME locks on idle and on suspend, with media controls. Carbonian has
   neither a lock screen nor an idle policy.
3. **Input:**
   - IME through IBus with its own candidate popup;
   - an on-screen keyboard;
   - pointer constraints, relative pointer and tablets;
   - libinput settings in a UI (Carbonian has a config file).
4. **Accessibility:**
   - Orca works on Wayland through Mutter's a11y D-Bus;
   - magnifier, sticky/slow/bounce keys, high contrast, colour filters;
   - reduced motion as a setting since 50, which apps follow.

   Carbonian has the reduced setting (0.22.2) and nothing else.
5. **Graphics:**
   - explicit sync, so NVIDIA 555+ works properly;
   - dynamic triple buffering;
   - a KMS thread with deadline commits;
   - direct scanout for full-screen apps;
   - HDR, ICC profiles and night light;
   - cross-GPU scanout (51), where Carbonian's HDMI on the NVIDIA's own driver stays dark.
6. **Screen sharing and remote:**
   - screen-sharing UI and indicator;
   - a built-in screenshot/screencast UI;
   - gnome-remote-desktop (RDP, headless, remote login through GDM);
   - portals for GlobalShortcuts, InputCapture and RemoteDesktop.

   Carbonian has screencopy (grim and xdg-desktop-portal-wlr) and no UI around it.
7. **Settings and integration:**
   - quick settings with Bluetooth, power profiles and night light;
   - search providers;
   - per-monitor brightness and auto-rotate;
   - parental controls.

## What to take from it (and what not)

**Take:** the everyday protocols; a real lock screen, with Carbonian's own look, on session-lock so
that a crash keeps the lock; idle policy; fractional scaling; IME through text-input-v3 and
input-method-v2 (so fcitx5 works too, which GNOME does not do well); explicit sync; the reduced
motion setting published to apps; night light; a screenshot key; a sharing indicator.

**Leave:**
- JavaScript in the compositor and extensions that patch it;
- refusing server-side frames;
- refusing the wlroots tool protocols;
- a UI toolkit inside the compositor (Carbonian's UI stays in the terminal).

The roadmap in vision.md orders the "take" list.
