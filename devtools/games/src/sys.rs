//! Every call into the C library, and so every `unsafe` of the program (docs/adr/0006): the terminal's raw mode
//! and size, and stopping SteamCMD. Declared by hand, as the launcher's sys.rs (glibc's layouts on Linux).
#![allow(unsafe_code)]

use std::ffi::{c_int, c_ulong};
use std::io;
use std::os::fd::RawFd;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Termios {
    iflag: u32,
    oflag: u32,
    cflag: u32,
    lflag: u32,
    line: u8,
    cc: [u8; 32],
    ispeed: u32,
    ospeed: u32,
}

#[repr(C)]
#[derive(Default)]
struct Winsize {
    row: u16,
    col: u16,
    xpixel: u16,
    ypixel: u16,
}

unsafe extern "C" {
    fn tcgetattr(fd: c_int, t: *mut Termios) -> c_int;
    fn tcsetattr(fd: c_int, action: c_int, t: *const Termios) -> c_int;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn kill(pid: c_int, sig: c_int) -> c_int;
}

const TCSANOW: c_int = 0;
const TIOCGWINSZ: c_ulong = 0x5413;
const BRKINT: u32 = 0o2;
const INPCK: u32 = 0o20;
const ISTRIP: u32 = 0o40;
const ICRNL: u32 = 0o400;
const IXON: u32 = 0o2000;
const OPOST: u32 = 0o1;
const CS8: u32 = 0o60;
const ISIG: u32 = 0o1;
const ICANON: u32 = 0o2;
const ECHO: u32 = 0o10;
const IEXTEN: u32 = 0o100_000;
const VTIME: usize = 5;
const VMIN: usize = 6;
const SIGTERM: c_int = 15;

/// The terminal in raw mode (no echo, no line editing, no signals from keys) until this is dropped.
pub struct RawMode {
    fd: RawFd,
    saved: Termios,
}

impl std::fmt::Debug for RawMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RawMode({})", self.fd)
    }
}

/// Puts the terminal on `fd` in raw mode.
///
/// # Errors
/// When `fd` is not a terminal.
pub fn raw_mode(fd: RawFd) -> io::Result<RawMode> {
    let mut t = Termios::default();
    // SAFETY: t is a valid, writable termios of glibc's layout; tcgetattr only writes into it.
    if unsafe { tcgetattr(fd, &raw mut t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let saved = t;
    t.iflag &= !(BRKINT | ICRNL | INPCK | ISTRIP | IXON);
    t.oflag &= !OPOST;
    t.cflag |= CS8;
    t.lflag &= !(ECHO | ICANON | IEXTEN | ISIG);
    t.cc[VMIN] = 1;
    t.cc[VTIME] = 0;
    // SAFETY: t is a valid termios, read only by tcsetattr.
    if unsafe { tcsetattr(fd, TCSANOW, &raw const t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(RawMode { fd, saved })
}

impl Drop for RawMode {
    fn drop(&mut self) {
        // SAFETY: saved is the termios tcgetattr filled in; tcsetattr only reads it.
        unsafe { tcsetattr(self.fd, TCSANOW, &raw const self.saved) };
    }
}

/// The terminal's size: cells (columns, rows) and pixels (width, height; 0 when the terminal does not say).
#[must_use]
pub fn term_size(fd: RawFd) -> Option<((u16, u16), (u16, u16))> {
    let mut ws = Winsize::default();
    // SAFETY: TIOCGWINSZ writes one struct winsize into the valid, writable ws.
    let r = unsafe { ioctl(fd, TIOCGWINSZ, &raw mut ws) };
    (r == 0 && ws.col > 0 && ws.row > 0).then_some(((ws.col, ws.row), (ws.xpixel, ws.ypixel)))
}

/// Asks a process to stop (SIGTERM).
pub fn terminate(pid: u32) {
    let Ok(pid) = c_int::try_from(pid) else { return };
    if pid > 0 {
        // SAFETY: kill takes plain integers; a pid that is gone only makes it return an error.
        unsafe { kill(pid, SIGTERM) };
    }
}
