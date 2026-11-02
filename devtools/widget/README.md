# carbonian-widget

Carbonian's widgets (the widgets area: `/etc/carbonian/widgets.conf`) and quick settings, in Rust: a small binary each
(not one multi-call binary, busybox's way: each is updated, named in ps and pgrep, and fails on its own), the code
they share in the library (src/lib.rs, src/common.rs):

    carbonian-widget-about|-calendar|-glance|-nowplaying|-todo|-weather [--once]
    carbonian-quick-settings [--once]      the quick settings panel (carbonian-quick, Super+A)

They were Python scripts in carbonian-theme (`/usr/lib/carbonian/widget-*`, which now start these): always running,
about 15 MB each; these take about 2 MB. They draw the same frames (checked with `--once` against the Python ones),
call the same programs (calcurse, task, busctl, nmcli, apt-get, dpkg-query, curl for wttr.in) and sleep the same way:
while the widgets panel is hidden, on the compositor's `watch` socket, with no timer (python3-carbonian's panelstate,
here in `src/common.rs`). `--once` draws one frame for the terminal's size (COLUMNS and LINES when not a terminal).

The quick settings were Python with curses (`/usr/lib/carbonian/quick-settings`, now a shim to `carbonian-quick-settings`):
the same tiles, sliders and actions, the same programs asked (nmcli, rfkill, bluetoothctl, wpctl, brightnessctl,
powerprofilesctl, tmux, carbonian-palette, the compositor's control socket), drawn as a grid of cells with curses'
colour pairs, the mouse in SGR mode. About 18 MB in Python, about 3 MB here.
