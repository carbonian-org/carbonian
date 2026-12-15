//! carbonian-keyboard: Carbonian's RGB keyboard. It puts a Corsair K68 RGB in software mode, paints every key
//! in the palette's colour (keyboard.conf(5)) and does what the keyboard leaves to the software there: the
//! brightness key steps 100%, 66%, 33%, off, and the padlock locks the Windows key (the system stops seeing it;
//! the key turns `lock-color`, and carbonian-shell shows a toast: locking, unlocking, and a session that starts locked). A palette change, or an edit of keyboard.conf, repaints it within a second.
//! It drives the keyboard through /dev/hidraw alone: started by udev when the keyboard is plugged in
//! (carbonian-keyboard.service, a user unit), it exits when it is unplugged.
//!
//! `carbonian-keyboard --list` names the keyboards it sees; `--release` hands the keyboard back to its own
//! lighting and keys (hardware mode), as unplugging it does.

mod conf;
mod device;
mod notice;
mod sys;

use std::process::exit;
use std::thread::sleep;
use std::time::Duration;

use conf::{Conf, Palette, State};
use device::{KEY_BRIGHTNESS, KEY_LOCK, KEYS, Keyboard, LED_WINDOWS};
use sys::Ready;

const HELP: &str = "usage: carbonian-keyboard [--list | --release | --help | --version]
Paints the Corsair K68 RGB plugged in in the palette's colour (keyboard.conf: /etc/carbonian, then
~/.config/carbonian) and runs its brightness and Windows-lock keys. Exits when it is unplugged.
  --list      the keyboards this machine has, and their /dev/hidraw nodes
  --release   back to the keyboard's own lighting and keys (hardware mode)";

/// Every key's colour: the configured one at the brightness, the Windows key in `lock-color` while locked.
fn colors(conf: &Conf, palette: &Palette, state: State) -> [[u8; 3]; KEYS] {
    let scale = |c: [u8; 3]| c.map(|v| (u16::from(v) * u16::from(state.brightness) / 100) as u8);
    let accent = palette.get("accent", [0xd0, 0x90, 0x30]);
    let mut all = [scale(palette.get(&conf.color, accent)); KEYS];
    if state.windows_locked {
        all[LED_WINDOWS] = scale(palette.get(&conf.lock_color, [0xe0, 0x30, 0x30]));
    }
    all
}

fn fail(what: &str, e: &std::io::Error) -> ! {
    // the keyboard went away mid-write or mid-read: unplugged, the usual way out
    eprintln!("carbonian-keyboard: {what}: {e}");
    exit(0);
}

/// The keyboard opens a moment after udev starts the unit (the node's permissions come last): a few tries.
/// At login it may be started with none plugged in: that is an exit 0.
fn open() -> Keyboard {
    let mut last = None;
    for _ in 0..20 {
        match Keyboard::open_first() {
            Ok(k) => return k,
            Err(e) => last = Some(e),
        }
        sleep(Duration::from_millis(250));
    }
    // none plugged in (the unit also starts with the session): nothing to do, and nothing for systemd to retry
    if device::find().is_empty() {
        eprintln!("carbonian-keyboard: no keyboard plugged in");
        exit(0);
    }
    eprintln!(
        "carbonian-keyboard: {}",
        last.map_or_else(|| "no keyboard".to_string(), |e| e.to_string())
    );
    exit(1);
}

/// The command line: false when an option did all there was to do.
fn arguments() -> bool {
    match std::env::args().nth(1).as_deref() {
        None => true,
        Some("--list") => {
            for (control, keys, name) in device::find() {
                println!("{}\t{name} (keys: {})", control.display(), keys.display());
            }
            false
        }
        Some("--release") => {
            let k = open();
            if let Err(e) = k.release() {
                eprintln!("carbonian-keyboard: {e}");
                exit(1);
            }
            println!(
                "{} on {}: back to its own lighting and keys",
                k.name,
                k.control_node.display()
            );
            false
        }
        Some("--version") => {
            println!("carbonian-keyboard {}", env!("CARGO_PKG_VERSION"));
            false
        }
        Some("-h" | "--help") => {
            println!("{HELP}");
            false
        }
        Some(other) => {
            eprintln!("carbonian-keyboard: unknown argument {other}\n{HELP}");
            exit(2);
        }
    }
}

fn main() {
    if !arguments() {
        return;
    }
    let (mut conf, problems) = conf::load();
    for p in problems {
        eprintln!("carbonian-keyboard: {p}");
    }
    let mut palette = Palette::load();
    let mut state = State::load(&conf);
    let mut kb = open();
    eprintln!(
        "carbonian-keyboard: {} ({}) on {}",
        kb.name,
        kb.layout.name(),
        kb.control_node.display()
    );
    if let Err(e) = kb
        .take_over(state.windows_locked)
        .and_then(|()| kb.paint(&colors(&conf, &palette, state)))
    {
        fail("taking over", &e);
    }

    let mut held: Vec<usize> = Vec::new();
    let mut stamp = conf::stamp();
    // started locked (the lock is kept across reboots): said once the shell is there to say it, for a minute at most
    let mut tell_locked = if state.windows_locked && !notice::windows_lock(true) { 60 } else { 0 };
    loop {
        match sys::wait(kb.keys_fd(), 1000) {
            Err(e) => fail("waiting", &e),
            Ok(Ready::Gone) => fail("waiting", &std::io::Error::other("unplugged")),
            Ok(Ready::Input) => {
                let now = match kb.read_keys() {
                    Ok(Some(k)) => k,
                    Ok(None) => continue,
                    Err(e) => fail("reading", &e),
                };
                let pressed = |id: usize| now.contains(&id) && !held.contains(&id);
                let (brightness, lock) = (pressed(KEY_BRIGHTNESS), pressed(KEY_LOCK));
                held = now;
                if !brightness && !lock {
                    continue;
                }
                if brightness {
                    state.next_brightness();
                }
                if lock {
                    state.windows_locked = !state.windows_locked;
                    if let Err(e) = kb.lock_windows(state.windows_locked) {
                        fail("locking", &e);
                    }
                    eprintln!("carbonian-keyboard: Windows key {}", if state.windows_locked { "locked" } else { "unlocked" });
                    notice::windows_lock(state.windows_locked);
                    tell_locked = 0;
                }
                state.save();
                if let Err(e) = kb.paint(&colors(&conf, &palette, state)) {
                    fail("painting", &e);
                }
            }
            Ok(Ready::Timeout) => {
                if tell_locked > 0 {
                    tell_locked = if notice::windows_lock(true) { 0 } else { tell_locked - 1 };
                }
                let now = conf::stamp();
                if now != stamp {
                    stamp = now;
                    let (c, problems) = conf::load();
                    for p in problems {
                        eprintln!("carbonian-keyboard: {p}");
                    }
                    conf = c;
                    palette = Palette::load();
                    if let Err(e) = kb.paint(&colors(&conf, &palette, state)) {
                        fail("painting", &e);
                    }
                }
            }
        }
    }
}
