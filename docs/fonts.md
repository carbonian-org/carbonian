# Fonts for the terminal

State of a first round (24/10/2026, on the Dell). Nothing was changed in the system's defaults: foot still
uses `JetBrains Mono:size=12,Symbols Nerd Font Mono:size=12,Carbonian Logo:size=12` (`foot.ini`, made by
`branding/palette/gen.py`). The user is going to curate this more carefully; this is what was found.

## What a font has to carry

A terminal grid (every glyph one cell wide, so proportional fonts such as Roboto are out; Debian has no Roboto
Mono), the Portuguese accents, box drawing and blocks (tmux, the map, the bar), and for `carbonian-map` the
Braille block (U+2800..28FF). Icons come from the second font of the list, Symbols Nerd Font Mono; the
Carbonian logo from the third. When a glyph is missing foot falls back through fontconfig (for Braille, to
DejaVu Sans, which is not monospaced).

## Packages tried (Debian 13 trixie, all installed on the Dell)

fonts-cascadia-code 2407.24, fonts-firacode 6.2, fonts-hack 3.003, fonts-inconsolata 001.010,
fonts-mononoki 1.6, fonts-spleen 2.1.0, fonts-terminus 1.2.0, fonts-noto-mono 20201225;
fonts-jetbrains-mono (the one in use) and fonts-dejavu are already there.

## Coverage (fc-query on the file; counts of the glyphs asked for)

| Font | Braille (256) | Box (128) | Blocks (32) | pt accents (22) | Powerline |
|---|---|---|---|---|---|
| Cascadia Mono / Code | 256 | 128 | 32 | 22 | no (the Nerd Font covers it) |
| Spleen (bitmap) | 256 | 128 | 32 | 22 | yes |
| JetBrains Mono | 0 | 128 | 32 | 22 | yes |
| Fira Code, Hack, mononoki | 0 | 128 | 32 | 22 | yes |
| Noto Mono | 0 | 0 | 0 | 22 | no (discarded) |

Inconsolata and Terminus were looked at in the picture only.

## In the real foot (14 pt, the Forest palette): `docs/fonts/foot-fonts.png`

- All nine show the accents, boxes, blocks, icons and the Braille map correctly.
- Ligatures (`=>`, `!=`, `->` drawn as arrows) are ON in JetBrains Mono (the current one), Cascadia Code and Fira
  Code; OFF in Cascadia Mono, Hack, mononoki, Inconsolata, Spleen and Terminus.
- Spleen and Terminus (bitmap look, fit the CRT styles): the map's pin dot is tiny and the em dash touches the next
  word. Inconsolata is narrow and looks smaller at the same point size.
- Hack and mononoki are close to JetBrains Mono.
- Leading candidate: **Cascadia Mono** (native Braille, no ligatures, clean); second, Hack. Not decided.

## Redo the look

`docs/fonts/run.py [names]` (needs a running Carbonian session, and `carbonian-map`, grim, tmux in PATH):
a nested shell per font, with `docs/fonts/specimen.sh` typed in. The font only enters the system through the
`font=` line of `branding/palette/gen.py`; the size of the session terminal alone is `font-size` in
`terminal.conf` (docs/configuration.md).

## The media-control shapes (27/10)

Claude Code's "auto mode" mark is two U+23F5 (BLACK MEDIUM RIGHT-POINTING TRIANGLE), and the terminal showed two empty boxes: none of the installed fonts has it (`fc-list ':charset=23f5'`
was empty; DejaVu and Symbols Nerd Font Mono do not have the block U+23F4-23FA either). `Carbonian Logo`, the last face of foot's font list, now has U+23F4 to U+23FA (left, right, up and
down triangles, pause, stop, record), one JetBrains Mono cell wide (600 of 1000 units), drawn by `branding/palette/mk-logo-font.py` as plain polygons (no third-party glyphs, nothing to license).
A running foot reads its fonts at its start: open a new terminal. carbonian-theme 13.0+carbonian114.
