# carbonian-widget

Carbonian's widgets (the widgets area: `/etc/carbonian/widgets.conf`), one small binary in Rust, a subcommand each:

    carbonian-widget about|calendar|glance|nowplaying|todo|weather [--once]

They were Python scripts in carbonian-theme (`/usr/lib/carbonian/widget-*`, which now start these): always running,
about 15 MB each; these take about 2 MB. They draw the same frames (checked with `--once` against the Python ones),
call the same programs (calcurse, task, busctl, nmcli, apt-get, dpkg-query, curl for wttr.in) and sleep the same way:
while the widgets panel is hidden, on the compositor's `watch` socket, with no timer (python3-carbonian's panelstate,
here in `src/common.rs`). `--once` draws one frame for the terminal's size (COLUMNS and LINES when not a terminal).
