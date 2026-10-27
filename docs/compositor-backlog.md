# Compositor backlog (carbonian-shell and what sits around it)

Started 26/10/2026 on the G15, from the day's findings. The rule of the list: refinements that do not change how the system is used
(nothing is taken away; the fluency the user is used to stays). Each item says its size and risk. Status: todo, doing, done (branch).
Philosophy it answers to (docs/vision.md): Wayland only, no telemetry, one build per architecture with features turned on by what the machine
has, the Pi 2 is the floor, one palette, the configuration convention (docs/configuration.md).

## Almost free (hours, low risk)

| # | Item | Status |
|---|---|---|
| 1 | Windows kept on the screen and min/max honoured for a lone floating window (centring clamps to the top-left; `toplevel_commit` ignores min/max unless the window counts as a dialog). The tests of `shell/tests/windows.sh` show it: `float_min`, `float_max`, `float_minmax`, `dialog_huge`, `float_bigmin`, `resize_big` | todo (branch popup-sizing) |
| 2 | `carbonian-ctl rules test TITLE [APP_ID]`: which rule would match and why | todo |
| 3 | Every conf reloads without leaving the session (`carbonian-ctl reload`), and each new conf has its man page and defaults in comments (tabs.conf, continuity.conf) | todo |
| 4 | `tests/run.sh windows` as a gate before the compositor is published (works anywhere, pixman, about 50 s) | todo (a PC step) |

## Small (a day, low risk)

| # | Item | Status |
|---|---|---|
| 5 | Bring a minimized popup back from the screen (a sign in the bar and a key for the last one); today only `wlrctl toplevel activate` | todo |
| 6 | Window rules `size`, `position`, `sticky` (the screen-share bar, Picture-in-Picture), without touching the existing ones | todo |
| 7 | Per-device input settings in one conf: touchpad on/off, tap, natural scroll, keyboard layout by device name or vendor/product (the touchpad had two nodes; ABNT2) | todo (the touchpad's sibling nodes: branch touchpad-siblings) |
| 8 | Idle cost measurement with a budget (wakeups per second, CPU of the parked compositor); the lesson of lan-mouse at 10% | doing: first pass 27/10 (below) |

## Medium (days, medium risk, with care)

| # | Item | Status |
|---|---|---|
| 9 | Privileged protocols with an AUDIT mode first: virtual pointer/keyboard, screencopy and data-control are offered to every client; log and notify who uses them, block nothing; then a list of trusted programs | todo |
| 10 | `continuity` security: pairing by fingerprint and encryption, then the clipboard; not merged before that (branch continuity, owned by the Dell) | doing |
| 11 | Window capture for screen sharing (the "Window" tab of the browser picker): ext-foreign-toplevel-image-capture-source plus a portal that takes it | todo |

## Hygiene

| # | Item | Status |
|---|---|---|
| 12 | docs/architecture.md and the ADRs for the new modules (popups, tabs, continuity); package requests to the PC: `pipewire-alsa` in carbonian-desktop, the screen-sharing files (portal config, chromium flags) | todo |
| 13 | Try and reload without leaving the session: (a) `carbonian-dev-try`, the new compositor as a nested window of the current one; (b) leaf modules (toasts, rules, hot zones, continuity, tabs) as reloadable libraries, `carbonian-ctl reload NAME`; (c) a faster restart that keeps the list of windows. The core (frames, panels, input) still needs a new login: Wayland keeps each client's state in the compositor, nothing can inherit it | todo |
| 14 | Tabs (tmux windows): rename by double click and Super+comma, `tabs.conf` naming policy (branch tab-rename, both repos) | done, waiting to be merged |

## Done today, waiting for the user (not merged)

branches of carbonian-org/shell: `toast-close` (x on toasts), `touchpad-siblings`, `popup-move` (drag and minimize popups, console rule on popups),
`window-tests` (winclient and `tests/run.sh windows`), `tab-rename`, `continuity` (Dell), `layer-shell` (Dell, not needed by continuity).

## Idle cost, first pass (27/10)

Measured on the G15 with a sampler of CPU, wakeups and forks per process (`/proc`), over 20 s. 1) 228 processes leaked by isolated test shells (tmux servers, cbonsai, widget
loops) cost 59 forks/s and 3.6% of the machine; killed by environment, not by name (the tests' harness must do it). 2) Two `cbonsai -l -i` (hot spot, widgets) wrote 75 times a second each
while their panels were hidden, which was most of the 182 wakeups/s of the session's tmux server (2.8% of a core): `pause-hidden PANEL COMMAND` (carbonian-theme, theme 113) stops a command with
SIGSTOP while panelstate says its panel is not on screen and lets it go on when it is shown (tested against a fake compositor socket: `devtools/pause-hidden/test.py`); with it the tmux server
went to 32 wakeups/s and 0.6%, the machine to 0.9% busy. The compositor itself only gets commits from the visible terminal. Left: the visible terminal's own animation (a spinner), the compositor's
~600 ioctl/s that follow its frames, and a per-palette/per-session budget with a `carbonian-idle-cost` command. A user's own widgets.conf/hotspot.conf keeps the unwrapped line until they copy the new one.
