//! Every call into the C library, and so every `unsafe` of the program (docs/adr/0006): the terminal's
//! raw mode and size, poll(2), and the pipe that turns a signal into something poll sees.
//!
//! Declared by hand instead of through the `libc` crate (6.7 MB of vendored source for seven calls).
//! The layouts are glibc's on Linux, the same on the four ports (x86-64, armv7, aarch64, riscv64: the
//! asm-generic `termios`, `winsize` and `pollfd`, the same flag values and signal numbers). No struct here
//! holds a `time_t`: poll's timeout is milliseconds in an int.
#![allow(unsafe_code)]

use std::ffi::{c_int, c_ulong, c_void};
use std::fs::File;
use std::io;
use std::os::fd::{FromRawFd, RawFd};
use std::sync::atomic::{AtomicI32, Ordering};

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

/// One descriptor for `poll` (struct pollfd).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PollFd {
    pub fd: c_int,
    pub events: i16,
    pub revents: i16,
}

pub const POLLIN: i16 = 0x1;
pub const POLLERR: i16 = 0x8;
pub const POLLHUP: i16 = 0x10;
pub const SIGWINCH: c_int = 28;

unsafe extern "C" {
    fn tcgetattr(fd: c_int, t: *mut Termios) -> c_int;
    fn tcsetattr(fd: c_int, action: c_int, t: *const Termios) -> c_int;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn poll(fds: *mut PollFd, n: c_ulong, timeout: c_int) -> c_int;
    fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
    fn signal(sig: c_int, handler: usize) -> usize;
    fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
    fn __errno_location() -> *mut c_int;
}

const TCSANOW: c_int = 0;
const TIOCGWINSZ: c_ulong = 0x5413;
const O_NONBLOCK: c_int = 0o4000;
const O_CLOEXEC: c_int = 0o2_000_000;
// termios flags (asm-generic)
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

/// The terminal's size in cells (columns, rows), when `fd` is a terminal.
#[must_use]
pub fn term_size(fd: RawFd) -> Option<(u16, u16)> {
    let mut ws = Winsize::default();
    // SAFETY: TIOCGWINSZ writes one struct winsize into the valid, writable ws.
    let r = unsafe { ioctl(fd, TIOCGWINSZ, &raw mut ws) };
    (r == 0 && ws.col > 0 && ws.row > 0).then_some((ws.col, ws.row))
}

/// poll(2): waits until one of `fds` is ready, or `timeout_ms` (-1: forever). A signal ends the wait
/// with `ErrorKind::Interrupted`.
///
/// # Errors
/// poll's own error, `Interrupted` included.
pub fn wait(fds: &mut [PollFd], timeout_ms: i32) -> io::Result<usize> {
    // SAFETY: fds is a valid, writable slice of pollfd of the length given; poll writes only revents.
    let n = unsafe { poll(fds.as_mut_ptr(), fds.len() as c_ulong, timeout_ms) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(n.unsigned_abs() as usize)
}

static SIGNAL_FD: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(_sig: c_int) {
    let fd = SIGNAL_FD.load(Ordering::Relaxed);
    if fd < 0 {
        return;
    }
    // SAFETY: errno is thread-local and __errno_location never fails; write(2) is async-signal-safe,
    // the pipe is non-blocking (a full pipe drops the byte, which is enough: one byte wakes poll), and
    // errno is put back so the code the signal interrupted reads its own.
    unsafe {
        let errno = __errno_location();
        let saved = *errno;
        let byte = 0u8;
        write(fd, (&raw const byte).cast(), 1);
        *errno = saved;
    }
}

/// A pipe that gets a byte each time one of `signals` comes: its read end, non-blocking, for poll.
/// Once per process (the write end lives as long as it does).
///
/// # Errors
/// pipe2's.
pub fn signal_pipe(signals: &[c_int]) -> io::Result<File> {
    let mut fds = [0 as c_int; 2];
    // SAFETY: fds has room for the two descriptors pipe2 writes.
    if unsafe { pipe2(fds.as_mut_ptr(), O_NONBLOCK | O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    SIGNAL_FD.store(fds[1], Ordering::Relaxed);
    for &s in signals {
        // SAFETY: on_signal is an extern "C" fn(c_int) that only does async-signal-safe work.
        unsafe { signal(s, on_signal as extern "C" fn(c_int) as usize) };
    }
    // SAFETY: fds[0] was just made by pipe2 and nothing else owns it.
    Ok(unsafe { File::from_raw_fd(fds[0]) })
}
