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
| 8 | Idle cost measurement with a budget (wakeups per second, CPU of the parked compositor); the lesson of lan-mouse at 10% | todo |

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
