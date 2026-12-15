//! The Windows lock said on the screen: a toast of carbonian-shell (its control socket's `toast` verb), so that a
//! locked Windows key, which takes every Super shortcut with it, is never a mystery. The red key alone is easy to
//! miss, and the lock is kept across reboots: a session can start with it on.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// One id for both toasts: the new one takes the place of the old (`toast_add` replaces the same id).
const ID: u32 = 4_000_000_017;

/// Tells the shell; false when it could not (no shell yet, or not this session's), so that the caller may try later.
pub fn windows_lock(locked: bool) -> bool {
    let (summary, body) = if locked {
        (
            "Windows key locked",
            "Super shortcuts are off (Ctrl+Alt still works for them). The padlock key unlocks it.",
        )
    } else {
        ("Windows key unlocked", "Super shortcuts are back.")
    };
    send(&format!("toast\t{ID}\t1\tKeyboard\t{summary}\t{body}\n"))
}

fn send(line: &str) -> bool {
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return false;
    };
    let path = std::path::Path::new(&dir).join("carbonian-shell.sock");
    let Ok(mut s) = UnixStream::connect(path) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
    if s.write_all(line.as_bytes()).is_err() {
        return false;
    }
    let mut reply = String::new();
    let _ = s.read_to_string(&mut reply);
    reply.starts_with("ok")
}
