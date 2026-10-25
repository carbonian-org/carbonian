# Carbonian: architecture

This is the formal definition of how Carbonian is put together and how it is developed. It
complements two older documents and does not repeat them:

- [vision.md](vision.md): what Carbonian is for, and the eleven principles. Principles win over
  anything written here.
- [decisions.md](decisions.md): the log of what was chosen, why, and what broke. Dated, informal.

Here: the layers, the components and what each one owns, the contracts between them, the rules of
change, and the quality gates. New decisions are recorded as ADRs in [adr/](adr/), one file each.

Status of this document: first version (25/10/2026). It describes the system as built, marks what
is a target and not yet true, and says so each time ("Target").

## 1. System context

Carbonian is Debian 13 (trixie) with its own Wayland compositor, `carbonian-shell`, built around
tmux. It ships as two private archives, `carbonian-x86` (the Dell and other x86-64 machines) and
`carbonian-pi2` (armhf, rebuilt for Cortex-A7), from one set of sources.

The user lives in a terminal. Graphical programs are guests: the compositor docks each one into
the tmux pane it was started from, or gives it a space of its own.

Non-goals (see vision.md): a desktop environment, X11, telemetry, a different look per
application.

## 2. Layers

Each layer may depend only on the layers below it. A lower layer never names a higher one.

| # | Layer | What is in it | Owner package(s) |
|---|---|---|---|
| 0 | Hardware and kernel | the kernel built for the machine (`linux-image-carbonian`; Debian's on others), firmware, KMS | kernel, `factory/x86/kernel` |
| 1 | Base system | Debian 13: systemd, greetd, NetworkManager, logind, apt | Debian, rebuilt where a patch is needed |
| 2 | Compositor | `carbonian-shell`: session, login screen, lock, rescue, the panels' windows, gestures, overview, styles | `shell` repo |
| 3 | Terminal home | foot, tmux, the panels (drawer, widgets, quick settings, launcher, hot spot, monitor) as terminal programs | `carbonian-desktop`, `carbonian-theme` |
| 4 | Curation | zsh, Neovim, the palette generator, man pages, the apps themed to the palette, window rules | `carbonian-rice`, `-zsh`, `-nvim`, `-theme`, `-wallpapers` |
| 5 | Distribution | the factory (sbuild, branding builds, archive, sync), the ISO and the installer, hwcheck | `carbonian` repo (`factory`, `live`, `hwtest`), `packaging`, `control` |

Cross-cutting, not a layer: the palette (section 4.2), the configuration convention (4.3), the
control socket (4.1), the hooks (4.4).

## 3. Components and what each owns

"Owns" means: it is the only place that holds the state or makes the decision.

| Component | Owns | Never does |
|---|---|---|
| `carbonian-shell` (C, wlroots 0.20, GLES2) | windows and their placement, the keyboard focus, input devices, outputs, the screen's look (styles, filters, night light), the overview, the panels' windows, the login screen, the lock | contain code for one application (no `app_id` checks, vision principle 8); run a program's logic; draw a program's own content |
| tmux | the session, spaces (tmux windows), pane layout, the panels' sessions | draw anything graphical |
| foot | text rendering inside a pane | |
| `carbonian-ctl` | a command-line client of the control socket | hold state |
| `carbonian-palette` | the palette choice and every file generated from it | change a program's own settings (it runs hooks for that) |
| `carbonian-notify`, `-tray`, `-gears` | notifications, the tray, the demo client | decide window placement |
| the factory (WSL on the PC) | building both archives, the sync, the kernel follow | run on the Dell |
| `carbonian-sync` | installing archive updates on a machine | |

Machines have a role in development, not in the product: the Dell runs Carbonian and is the test
bed; the PC runs the factory; the Pi 2 is the floor (frozen at the moment).

## 4. Contracts

These are the interfaces other things are built against. Changing one is a decision (section 7).

### 4.1 The control socket

`$XDG_RUNTIME_DIR/carbonian-shell.sock`: line-based, one request and one reply per connection,
`VERB [ARG...]`. Everything that drives the compositor from outside goes through it:
`carbonian-ctl`, `carbonian-notify`, the panels, the palette. Verbs are documented in
`carbonian-ctl(1)`.

- A verb that exists is stable: removing or changing one needs an ADR.
- A new setting is a verb only when something outside must change it at run time; otherwise it is
  a configuration file (4.3).
- The socket is the user's, not a security boundary (any process of the user can use it). Do not
  put a decision that needs to be trustworthy behind it without the checks in section 6.

### 4.2 The palette

One palette is the source of every colour: `/usr/share/carbonian/palettes/*.toml`, chosen in
`/etc/carbonian/palette`, turned into files in `/var/lib/carbonian/palette` by
`carbonian-palette apply` (console, shell, foot, tmux, btop, vim, GTK, Chromium's policy, Firefox's
`userChrome.css`).

- The generator is the library's `carbonian.palette`, in python3-carbonian
  (`branding/python3-carbonian/usr/lib/python3/dist-packages/carbonian/palette.py`). Until R2 step 3
  carbonian-theme still ships a copy as `/usr/lib/carbonian/carbonianpalette.py`; `palette/gen.py`
  makes it, with the other generated files, in a staging copy at build time (`branding/stage.sh`),
  never in the repository. See [r2-python-library.md](r2-python-library.md).
- An ANSI role means the same everywhere (magenta is the accent in every palette).
- A program that cannot follow by itself is followed by a hook (4.4), not by code in the shell.

### 4.3 Configuration

The convention of [configuration.md](configuration.md), which is the authority: a system default
in `/etc/carbonian/<thing>.conf` with defaults written as comments, the user's file in
`~/.config/carbonian/` winning; one `key value` per line; units in the value; the order in the
file is when, what, how it looks. A setting without a documented file and a man page is not done.

### 4.4 Hooks and extension points

How a program outside the shell takes part, in order of preference:

1. **A declarative file** in the curation layer (window rules `rules.conf`, a theme, a preference
   file). No code.
2. **A palette hook**: an executable in `/etc/carbonian/palette.d` or `~/.config/carbonian/palette.d`,
   run as the session's user when the palette changes (`carbonian-palette(1)`).
3. **A user shader** in `shaders/NAME.frag` for the screen's look (`style.conf`).
4. **A patch** to the program, in `packaging/patches/<source>/` (never a repository per fork).

Code in the shell for a particular application is not an extension point. It is refused.

### 4.5 Wayland protocols

The shell implements standard protocols (xdg-shell and decoration, the wlr set, ext-session-lock,
ext-image-copy-capture, input-method, virtual keyboard and pointer, foreign-toplevel, system bell,
and others listed in `src/carbonian-shell.c`). A new protocol is added when a class of clients
needs it, never for one app.

`virtual-keyboard` and `virtual-pointer` mean any client of the user can inject input. Section 6
says what that rules out.

### 4.6 wlroots patches

`packaging/patches/wlroots-0.20/` (colour filter, CRT style). The shell finds the entry points
with `dlsym` and runs on a stock wlroots ("unavailable"). New entry points are added, existing
ones are not changed (ABI). The package rebuild is by hand today (`ARCHES none`).

## 5. The shell's internal structure

State: one `struct shell` holds everything, in `src/carbonian-shell.c` (about 7,900 lines of the
15,000 in the C code). Other files (`overview.c`, `frame.c`, `dock.c`, `panes.c`, `canvas.c`,
`text.c`, `greeter.c`, ...) are modules that the main file calls.

Rules that hold now:

- **S1.** A module owns its memory: whatever it allocates or locks, it releases, and says so in
  its header. A buffer, a listener or a timer has exactly one owner.
- **S2.** Every `wl_listener` added is removed in the teardown (wlroots 0.20 asserts it).
- **S3.** `wlr_buffer_lock` and `unlock` pair in one function or one documented owner pair; a
  second owner takes its own lock.
- **S4.** No work that can block in the compositor's thread (a read back from the GPU waits for
  it); slow work is a child process.
- **S5.** The Pi 2 is the benchmark: nothing that makes it worse is added without a flag that
  turns it off by what the machine has.

The split (done 25/10/2026, see [adr/0003](adr/0003-test-net-before-refactor.md)): the main file went
from 7,924 to about 4,000 lines. All shared types are in `src/shell.h`, with the prototypes of the
core functions the modules call at its end. Each module has a header that declares only what the rest
of the shell calls, and a comment at the top of its `.c` naming the owner of every timer, scene node,
buffer and listener it creates.

| Module | Owns |
|---|---|
| `toasts.c` | notifications on screen and do-not-disturb; `toasts_fini` removes its timer and cards at teardown |
| `style.c` | the screen's look: night light, colour filter, styles and CRT, the curve's pointer mapping, user post shaders, the dlsym hooks into wlroots |
| `rules.c` | `rules.conf`, matching a new window against it |
| `keyhints.c` | the Super key hints |
| `pens.c` | tablet pens |
| `bell.c` | the system bell's flash |
| `capture.c` | the Print key's area picker, screencopy, ext-image-copy-capture |
| `gestures.c` | touchpad swipes, pinch and hold |
| `sheets.c` | the panels (drawer, widgets, quick settings, launcher, hot spot, monitor) and the widgets' grip |
| `ctl.c` | the control socket and every verb of `carbonian-ctl` |
| `lock.c` | the session lock (ext-session-lock): the covering rects and the lock's listeners |
| `animations.c` | the animation speed and the easing curve |
| `hotcorner.c` | the hot spot's hot corner, its glow and `hotspot.conf` |
| `overview_glue.c` | opening and closing the overview, the live previews, going to a space |
| `thumbs.c` | pictures for the overview: the GPU downscale, a client's texture as an image, `space_picture` |
| `slide.c` | the slide between tmux windows |

The core (`carbonian-shell.c`) keeps what is tangled: outputs, screens, toplevels, the dock, spaces,
keyboard routing and the pointer. Older modules (`overview.c`, `frame.c`, `dock.c`, `panes.c`,
`canvas.c`, `text.c`, `greeter.c`, `ime.c`, `wallpaper.c`) are as before. What is left in the core
(about 4,000 lines) is screens, toplevels, outputs, spaces, the dock, keyboard routing, the pointer and
`main()`: they read and write the same state and call one another, so cutting them would be a change
of design and not a move. They are not planned.

## 6. Security model

Carbonian is a personal system, not a hardened one. What it protects and from whom:

- **A web page** can do only what the browser allows. Nothing in Carbonian widens that.
- **A program the user runs** has the user's full rights: it can use the control socket, inject
  input through the virtual-input protocols, read the user's files, and attach to the user's
  processes (`ptrace_scope` is 0, Debian's default). Carbonian does not defend against it.
- A feature that must resist that (approval of a signature, a secret) is built so that the
  decision is drawn by the compositor, ignores virtual input devices, checks who is on the other
  side of a socket (`SO_PEERCRED` and `/proc/PID/exe`), and keeps the secret in another user's
  account or sealed in the TPM. Anything weaker is documented as weaker, where it is built.
- Secrets: never in a repository, never in a log, never printed. Credentials only in files of
  mode 600. Nothing public without the user's say.

## 7. Making a change

| If you are adding | Do |
|---|---|
| a setting | a `/etc/carbonian/*.conf` line (commented default), the user's file wins, a man page entry, a row in configuration.md |
| a look for an app | a file in the curation layer, never code in the shell |
| a program following the palette | a palette hook, or an entry the palette generator makes |
| a compositor feature | a module with an owner for its memory (S1 to S3), a ctl verb only if run-time control is needed, a man page, a test case in the net |
| a patch to a Debian package | `packaging/patches/<source>/` with README, `REVISION`, `ARCHES` if not all |
| a new interface (a verb, a file, a hook) | an ADR first |
| anything that changes a rule here | an ADR that says which rule and why |

**ADRs.** One file in `docs/adr/NNNN-title.md` from the template, Status `proposed`, `accepted`,
`superseded by NNNN` or `rejected`. An accepted ADR is not edited except to change its status.

**Releases.** Release is a push: bump the version (`debian/changelog`, a branding `DEBIAN/control`
or a patch `REVISION`) and push; the factory builds both archives and `carbonian-sync` installs.
Commit messages are English and end with the Co-Authored-By line. One change, one commit; a
refactor is never mixed with a behaviour change.

**Definition of done** for a change to the shell: it builds without new warnings; the quick level
of the test net passes (section 8); a man page or `carbonian-ctl(1)` says what it does; the
changelog says what changed in one or two sentences; it was seen working on the Dell. Where the
change touches the Pi (a new dependency, a size), it is checked there or the Pi is left out
explicitly (ARCHES).

## 8. Quality gates

Layers of checking, cheapest first:

1. Compiler warnings and a build with the address and undefined-behaviour sanitizers.
2. The nested or headless smoke test: a second compositor driven through `carbonian-ctl`, opening
   and closing every panel and the overview many times, cycling styles and filters, asserting the
   process lives and the log is clean.
3. Reference screenshots of a few stable states, compared with a tolerance.
4. Unit tests of the pure parts once they are in modules (the `style.conf` and `rules.conf`
   parsers, the overview's layout, the tmux layout parser).
5. `carbonian-hwcheck` on real hardware (the Dell, the G15): the last gate before a release.

Levels 1 and 2 exist from the test net built on 25/10/2026 (`shell/shell/tests`, see its README
for the real status). The others are targets.

## 9. Environments

| Environment | Used for | Rule |
|---|---|---|
| Dell, the real session | the user's machine and the test bed | never run a test against its compositor socket; a test shell has its own `XDG_RUNTIME_DIR` |
| nested / headless shell | tests and experiments | its own run dir, `HOME` and tmux directory; short paths (unix sockets are 108 bytes) |
| the factory (PC, WSL) | builds | the Dell does not run it; a task that needs it is written in the inbox |
| the Pi 2 | the floor | frozen until the user says; changes must not break it |

## 10. Documents map

| Question | Read |
|---|---|
| What is it for | [vision.md](vision.md) |
| Why was it chosen | [decisions.md](decisions.md), [adr/](adr/) |
| How is it put together | this file |
| How do I configure it | [configuration.md](configuration.md), the man pages |
| How is it built and distributed | [distribution.md](distribution.md) |
| What does the hardware do | [hardware/](hardware/) |
