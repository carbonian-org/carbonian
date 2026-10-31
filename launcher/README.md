# carbonian-launcher

The picker of the launcher panel (Super+Space), in Rust, in place of fzf: the applications (.desktop
files) and the commands of the PATH, fuzzy matched with [nucleo](https://github.com/helix-editor/nucleo)
(the Helix editor's matcher, fzf's syntax and smart case), sums answered by qalc, `?web`, `>line`, `=sum`,
paths. `carbonian-launch` (carbonian-org/shell) runs it in the panel's tmux session; what it does, its keys
and its looks are in `carbonian-launcher(1)` (`branding/carbonian-launcher/usr/share/man/man1`).

## Why

fzf (Go) woke about 50 times a second in the hidden panel, all session long, and was started again after
each choice. This program stays, and while the panel is hidden it is blocked in poll(2) on the terminal and
on the compositor's `watch` stream (`carbonian-ctl watch`: a line only when a panel opens or closes), with
no timer: no wakeup at all. It draws the fresh list as the panel closes, so the panel opens on it at once,
and at an opening it only stats the directories again.

Against the old pick() (`items | fzf` with the qalc header), on the Pi 2 (31/10, 1224 entries, in a pty):

| | fzf | carbonian-launcher |
|---|---|---|
| first frame after the start | 343 ms | 80 ms (no cache yet), 30 ms (cached) |
| a key to the end of its frame (median, max) | 36.5, 76 ms | 1.3, 1.9 ms |
| PSS | 6.0 MB (fzf and sh) | 1.0 MB |
| wakeups, untouched | 52 a second (0 when stopped by pause-hidden while hidden) | 0 |

## Pieces

| File | What |
|---|---|
| `src/index.rs` | the list: .desktop parsing, the PATH's commands, launcher.conf's `hide`, the directories' times |
| `src/rank.rs` | matching and ranking (nucleo-matcher's `Pattern`; ties: the name typed whole, the shorter, the list's order) |
| `src/act.rs` | what Enter does (`decide`), the pane (tmux), qalc in the background, wl-copy, the control socket |
| `src/keys.rs` | the terminal's bytes made keys (fzf's bindings, bracketed paste, SGR mouse) |
| `src/ui.rs` | the rows, as fzf drew them, in the terminal's 16 colours |
| `src/sys.rs` | every `unsafe`: raw mode, the window size, poll, the signal pipe (hand-declared glibc calls) |

## Building and testing

Rust 1.99.1 (`rust-toolchain.toml`), edition 2024. The crates are vendored (`vendor/`, `.cargo/config.toml`)
because the factory builds offline: after a change to `Cargo.toml`, `cargo vendor --locked vendor`. Two
crates only: nucleo-matcher without its grapheme feature, and memchr; the C calls are declared in `sys.rs`
instead of vendoring `libc`.

```
cargo build --release --locked --offline
cargo test --release --locked --offline        # matching and ranking, the list, keys, rows, decisions
cargo clippy --release --all-targets           # pedantic, clean (also --target armv7-unknown-linux-gnueabihf)
python3 tests/pty_run.py target/release/carbonian-launcher
target/release/carbonian-launcher --bench firefox
```

`tests/pty_run.py` runs it in a pseudo-terminal with a fake compositor socket and fake tmux, qalc and
wl-copy: types, selects and starts an app, a command, a sum, a search, a `>` line and a path, checks Tab,
Escape, a resize, a reconnection, and that the hidden picker draws nothing and does not wake. The factory
runs it for every port (branding/carbonian-launcher/rust; the foreign ones under qemu-user, without the
wakeup check).
