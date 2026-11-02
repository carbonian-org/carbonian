# carbonian-deck

Carbonian's Stream Deck: each key shows a Nerd Font glyph and a label in the palette's colours and runs a program when
pressed (`deck.conf`).

- **The device.** Driven through `/dev/hidraw` alone, the second-generation protocol: feature reports for reset and
  brightness, 1024-byte output reports carrying each key's JPEG (turned upside down and mirrored, as the deck scans
  it), input reports with a byte per key. No hidapi, no libusb, no X: the binary links libc and nothing else
  (`fontdue` draws the labels, `jpeg-encoder` makes the images, both pure Rust). Models: the XL (0x006c,
  0x008f: 32 keys, 96 px; tried on the 0x008f), the Original v2 and the MK.2 (15 keys, 72 px; not tried).
- **The look.** A key is the palette's `surface_2` with the label in `foreground` and the glyph in `accent` (or the
  key's `color`); held down, it turns `accent`. A label that starts with a Private Use Area glyph and a space shows the
  glyph large with the words under it; the text shrinks to fit. Fonts by fontconfig name (`fc-match`): JetBrains Mono
  bold for text, Symbols Nerd Font Mono for the glyphs the text font lacks.
- **The life.** `70-carbonian-deck.rules` gives the hidraw node to the user at the seat (uaccess) and starts the user
  unit `carbonian-deck.service` when a deck is plugged in; the program exits when it is unplugged. Once a second, with
  nothing pressed, it compares the dates of deck.conf (both) and of the palette and redraws on a change, and reaps the
  programs the keys started. After `idle` without a press the deck dims; the press that wakes it runs nothing.
- **Settings.** `/etc/carbonian/deck.conf`, then `~/.config/carbonian/deck.conf`: settings per line, the user's
  winning; keys as a whole (once the user's file has a `key` line, its keys are the whole deck). See deck.conf(5).

`carbonian-deck --list` names the decks plugged in; `--preview DIR` writes every key of an XL to `DIR/key-NN.jpg`
(upright), to see a layout without the device.

Build: `cargo build --release --locked --offline` (a member of the repository's workspace: toolchain and crates pinned at its root, ADR 0006); lints:
`cargo clippy --release -- -D warnings` (pedantic); tests: `cargo test`.
