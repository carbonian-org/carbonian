# carbonian-keyboard

Carbonian's RGB keyboard: a Corsair K68 RGB in the palette's colour, with its brightness and Windows-lock keys
(`keyboard.conf`). The protocol, as found on the device: `reports/k68-rgb-protocol.md` in the control repository.

- **The device.** Two hidraw nodes: interface 1 is the control (vendor page 0xFFC2, 64-byte reports without an
  ID), which **answers feature reports only** (a plain `write()` is taken and ignored); interface 0 carries the keys,
  report 3 being a bitmap of every key. No dependency: the binary links libc and nothing else.
- **Software mode.** Special function (`07 04 02`: without it the K68 shows no colour), lighting control
  (`07 05 02`), the K68's setup step (`07 05 08`), then the key map (`07 40`): each key id at `C0` (also sent
  through the normal HID interface: it types) or `40` (the bitmap alone: the system does not see it). The ids
  left out follow the layout from the firmware info (`0E 01`): OpenRGB's ANSI and ISO lists, and for ABNT the ANSI
  one less `0x31` and `0x53`, the two keys ABNT2 adds (left out, they went dead). The map reaches `0x83`, the volume
  keys. Nothing goes to the keyboard's flash (never `07 13`); unplugging it undoes everything, and
  `carbonian-keyboard --release` does the same without unplugging.
- **The two keys left to it.** Brightness (`0x47`) steps 100%, 66%, 33%, off; the padlock (`0x60`) puts the Windows
  key (`0x3d`) at `40` and paints it `lock-color`. Both are remembered in `~/.local/state/carbonian/keyboard`.
  The media and volume keys keep working by themselves (the consumer report).
- **The life.** `70-carbonian-keyboard.rules` gives both nodes to the user at the seat (uaccess) and starts the user
  unit `carbonian-keyboard.service` when the keyboard is plugged in; it exits when unplugged. Once a second, with
  no key down, it compares the dates of keyboard.conf (both) and the palette and repaints on a change.
- **Privacy.** The keys' bitmap carries every key, so the seat's user can read it; that user already gets every
  key through the keyboard itself. The program reads only the two ids it acts on and keeps nothing.

Build: `cargo build --release --locked --offline` (a member of the repository's workspace: toolchain and crates pinned at its root, ADR 0006); lints:
`cargo clippy --release -- -D warnings` (pedantic); tests: `cargo test`.
