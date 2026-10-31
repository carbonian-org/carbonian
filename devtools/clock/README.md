# carbonian-clock

A big-digit clock for a terminal pane: the "time" widget of Carbonian's widgets panel (`widgets.conf`).

- **The look.** A bitmap font drawn with the half-block characters (two pixels a cell, so a pixel is about square):
  5 rows tall, twice or three times that when the pane has room, a 3-row font in a small pane, plain text in a tiny
  one; centred, and drawn again at the pane's new size on SIGWINCH. The digits are in the terminal's ANSI magenta (the
  accent of every Carbonian palette), so `carbonian-palette set` recolours them with no redraw. A date line under them
  (`%a %-d %b`, the locale's names: "sáb 31 out") when it fits.
- **The cost.** It writes only when the text changes, woken by one timerfd on the wall clock at the next minute (or
  second, with seconds on). With `--panel widgets` it keeps the compositor's `watch` connection open
  (carbonian-ctl(1)): while the panel is hidden the timer is off and nothing wakes it; when the panel opens it draws the
  time at once. Without the socket it keeps the timer alone.
- **The settings.** `/etc/carbonian/clock.conf`, `~/.config/carbonian/clock.conf` (wins), then `--KEY VALUE` on the
  command line (wins over both), read again each time the panel opens: `format 24h|12h`, `seconds no|yes`,
  `date yes|no`, `date-format %a %-d %b`, `size auto|large|small|text`, `color accent|NAME|ansi N` (clock.conf(5)).
- `carbonian-clock --once` prints one frame for the terminal's size (COLUMNS and LINES when stdout is not a terminal);
  `CARBONIAN_CLOCK_NOW=<unix time>` fixes the time it shows, for tests.

No crates: libc's localtime_r, strftime, timerfd, signalfd and poll are declared in `src/main.rs`.
`cargo test` runs the unit tests (the glyphs, the layout, the time formats, the conf parser); `python3 test.py [BINARY]`
tests the binary (the factory's gate, under qemu for the foreign ports). Packaged by `branding/carbonian-clock`
(factory/README.md, "Rust").
