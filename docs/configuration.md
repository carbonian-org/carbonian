# Configuration: one convention

Everything of the rice is meant to be edited by whoever uses it. So that a user who learned one file can
read all the others, they follow one convention. A new setting follows it too.

## The rules

1. **Where.** `/etc/carbonian/<thing>.conf` is the system's default; `~/.config/carbonian/<thing>.conf`
   is the user's, and wins. The name is the name of the thing it configures (`widgets.conf` configures
   the widgets). The package never writes in the user's directory except to seed a copy that is the
   user's from then on (`monitor/btop/btop.conf`).
2. **Syntax.** One setting per line, `key value`; `#` starts a comment, blank lines are ignored.
   `key=value` is also read (older files had it) but is not written any more.
3. **Units are in the value.** A share of the screen is `80%`; a time is `280ms` or `1.5s`; a size is
   written with its unit. A bare number means the unit the file's header says.
4. **Order inside a file is always the same: when, what, how it looks.** The trigger first (which
   corner, which key), then what it shows or runs, then its looks (size, glow, colours). Settings that
   do not apply come in the same order, so two files read alike.
5. **The program is `program`**, in every file where something runs (`program cbonsai -l`, and
   `program auto|btop|htop|top` in sysmon.conf). A line of a slot (`widgets.conf`, `drawer.conf`) is
   `name height command`.
6. **Defaults are written down, commented.** The shipped file shows every setting with its default as a
   comment (`#size 80%`), so the file is the documentation. A bad value is ignored, never fatal.
7. **A change takes effect without a restart when it can**: `carbonian-ctl <thing> reload`, or
   `tmux kill-session -t <session>` for what is a tmux session. The header says which.

## The files

| File | Configures | Keys, in order |
|---|---|---|
| `widgets.conf` | the widgets screen | `enabled yes|no` (no: the panel is off, never started; the user's line wins over the system's), then `column <width%>` and slots `name height% command` |
| `drawer.conf` | the drawer | slots `name height% command`, `width <%>` |
| `launcher.conf` | the commands the launcher leaves out (the user's lines add to the system's) | `hide NAME...` (read each time the launcher opens) |
| `hotspot.conf` | the hot spot | `corner`, `dwell`, `program`, `size`, `glow` (`carbonian-ctl hotspot reload`) |
| `corners.conf` | the hot zones: eight corners and edge middles, each with an action | `ZONE ACTION`, `dwell`, `glow` (`carbonian-ctl hotspot reload`) |
| `prompt.conf` | the zsh prompt | `duration`, `host`, `time`, `glyphs`, `symbol` (a new terminal picks it up) |
| `palette.d/*` | programs that do not follow the palette: executables run when it changes | `NAME-or-number` script, gets the palette name |
| `rules.conf` | what happens to an app's window when it opens | `rule PATTERN space|fullscreen|console|keys` (`carbonian-ctl rules reload`) |
| `animations.conf` | the curve of every animation | `curve ease-out|ease-in-out|snappy|soft|linear|bezier X1 Y1 X2 Y2` (read at start) |
| `filters.conf` | colour filters (grey, e-ink...), your own too | `filter NAME m11 .. m33 [s1 s2 s3]` (`carbonian-ctl filter reload`; docs/filters.md) |
| `screens.conf` | where a phone or tablet used as one more screen goes (virtual screens; docs/screen.md) | `screen NAME ID right-of OUTPUT scale S` (read by `carbonian-ctl screen add`) |
| `style.conf` | a look over the screens: scanlines, a tube's colour mask, darker corners (`carbonian-ctl style`) | `style crt  scan 35%  period 3  mask 25%  vignette 45%` |
| `terminal.conf` | the session terminal's own font size, the panels keep theirs | `font-size 12` (points) |
| `power.conf` | which apps run on a laptop's dedicated GPU | `dgpu auto|always|never` (the quick settings' GPU tile writes `~/.config/carbonian/dgpu`) |
| `sleep.conf` | what wakes the machine from a suspend (read as root before each suspend) | `wake-lid yes|no`, `wake-pointer yes|no` |
| `view.conf` | carbonian-view: images on the web | `remote ask|never|always`, `allow HOST`, `size-limit 10MB` |
| `layout.conf` | where the terminal and the docked apps sit | `margin-bottom 0px` (the bottom edge, under the status line), `panel-padding 16px` (the widgets and drawer keep their dividers off the sides), `guest-padding 0px` (a docked app inside its pane), `title-bar fixed|floating` (a fixed strip with the controls on apps without a bar of their own) |
| `wallpaper.conf` | the pattern behind the overview, coloured by the palette (carbonian-wallpapers) | `image hexes` (any file in `/usr/share/carbonian/wallpapers`, or `none`) |
| `cmatrix.conf` | the rain of cmatrix (the widget, the screensaver, any terminal); the command line wins | `speed 4`, `characters ascii|binary|hex|dna|katakana|braille|blocks|runes|greek|cyrillic|hebrew|arabic|devanagari|mix|custom`, `custom-characters`, `color accent|green|...|ansi N`, `bold off|some|all`, `lambda yes|no` (read when cmatrix starts; packaging/patches/cmatrix) |
| `clock.conf` | the widgets' big clock (carbonian-clock); `--key value` on its command line wins | `format 24h|12h`, `seconds no|yes`, `date yes|no`, `date-format %a %-d %b`, `size auto|large|small|text`, `color accent|NAME|ansi N` (read again each time the widgets open) |
| `eq.conf` | the equalizer's curves (carbonian-eq); the user's add to the system's, the same name wins | `curve NAME`, then its own lines: `label`, `about`, `reference NAME`, `preamp auto|-3dB`, `low-shelf 100Hz +3dB 0.7`, `peak HZ DB Q` (up to twelve), `high-shelf` (read when carbonian-eq starts; `carbonian-eq apply`) |
| `deck.conf` | the Stream Deck (carbonian-deck): a glyph and a label per key, a program run when it is pressed; the user's `key` lines are the whole deck | `idle 10min`, `key N label TEXT`, `key N program COMMAND`, `key N color NAME`, `key N none`, `brightness 70%`, `idle-brightness 10%`, `font`, `symbols`, `font-size 15px` (read again within a second of a change) |
| `keyboard.conf` | the RGB keyboard (carbonian-keyboard, a Corsair K68 RGB): its colour; the brightness and padlock keys' state is kept in ~/.local/state/carbonian/keyboard | `color accent`, `brightness 100%`, `lock-color color1` (read again within a second of a change) |
| `vr.conf` | VR (carbonian-vr): the XR runtime that takes the headset through the compositor's lease (the headset is never a screen of the session; docs/vr.md) | `start manual|plug`, `program monado-service` (read when the runtime starts); `desktop_rate 10Hz|full` (carbonian-shell, when a VR session starts) |
| `home.conf` | carbonian-home: the house's devices, each maker through its own API (LG ThinQ air conditioners, Samsung TVs through SmartThings); each token alone in its file, mode 600: `thinq-token`; Samsung's session from `carbonian-home login samsung` (OAuth, renewed by itself) | `refresh 60s`, `aircon NAME`, `country BR`, then the house's scenes, a line per kind of device: `scene NAME KIND WHICH SETTINGS` (`scene inverno aircon all heat 23°C fan low`; read when it starts) |
| `sysmon.conf` | btop/htop in the widgets and the monitor panel | `program` |
| `monitor/btop/btop.conf` | btop in the monitor panel | btop's own format (seeded from `/etc/carbonian/monitor/btop.conf`) |
| `monitor/htop/htoprc` | htop in the monitor panel | htop's own format (seeded from `/etc/carbonian/monitor/htoprc`; `color_scheme=7` is Carbonian's, from the palette) |
| `palettes/*.toml`, `palette` | the colours of everything | `carbonian-palette` |
| `tmux.conf` | the status line and tmux | tmux's own; `~/.tmux.conf` after it |
| `~/.taskrc`, `~/.vit/` | the TODO widget | Taskwarrior's and VIT's own |
| `~/.local/share/carbonian/notes.md` | the notes widget | a text file |

The widgets themselves are programs in `/usr/lib/carbonian/`: to change what one does, copy it, edit the
copy and point `widgets.conf` at it.

State the user changes from the quick settings (`key-hints`, `dnd`, `animations`, `filter`, ...) is not
configuration: one word in `~/.config/carbonian/<name>`, written by the shell.

## carbonian-tweaks

`carbonian-tweaks` shows the settings of these files in one screen. Each conf file that wants to be there has a
schema in `/usr/share/carbonian/tweaks/NN-name.json`: the file, a title, when a change takes effect (`applies`),
whether it is read as root (`system`), and per key its type (`choice` with `values`, or `number` with `unit`, `min`,
`max`, `step`), its `default` and a line of `desc`. A key added to the schema shows up in the screen. The change is
written by `/usr/lib/carbonian/tweaks-set`, which edits one line and keeps the comments; a value equal to the default
goes back to the commented default line. The `system` files are written to `/etc/carbonian` through pkexec.

## Manual pages

Every program and every conf file has a manual page: `man carbonian` is the overview (the pieces, the keys, this
convention, the debug probes), `man carbonian-ctl` lists every verb of the control socket, and `man style.conf`,
`man rules.conf`, `man widgets.conf` and the like describe each file (section 5), with `man carbonian-state` for the
one-word state files and `man carbonian-palettes` for the palette format. The pages are hand-written man(7) in
the package that ships the thing: the compositor's programs in `shell/shell/man` (installed by `install_man` in
`meson.build`; the notify, tray and gears packages have a `man/` of their own), the files and tools of the theme,
zsh, wallpapers and survey packages in `branding/<package>/usr/share/man/manN/` (plain, not compressed: the packages
are built with dpkg-deb from the directory), the dev tools in `devtools/man`, the map in `map/man`.

A new program or conf file needs its page in the same change, written to the same layout (NAME, SYNOPSIS or
DESCRIPTION, keys with their defaults, FILES, EXAMPLES, SEE ALSO; the footer `Carbonian` / `Carbonian Manual`), and a
line in the list of `carbonian(7)`. Check it with `groff -man -ww -z -t PAGE` (no output) and read it with
`man -l PAGE`. A new key goes in the file's page as well as in the shipped file and the tweaks schema.

## Not configurable yet

The quick settings' tiles, the key hints' list, the widgets' refresh rates, the keys of the compositor.
Each one that becomes a setting follows the rules above.
