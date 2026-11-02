//! What every widget shares: the frame drawn line by line (only what changed, in one synchronized update), the pane's
//! size, the panel's state from the compositor (`watch`: asleep with no timer while the widgets are hidden), SIGWINCH,
//! the keys in cbreak mode, programs run with a time limit, the local time.

use std::fmt::Write as _;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const A: &str = "\x1b[35m"; // the accent
pub const B: &str = "\x1b[1m"; // bold
pub const D: &str = "\x1b[90m"; // grey
pub const R: &str = "\x1b[0m"; // reset
pub const WARN: &str = "\x1b[33m";
pub const BAD: &str = "\x1b[31m";
pub const REV: &str = "\x1b[7;35m"; // the accent, inverted

/// The last frame, to draw only the lines that changed.
#[derive(Debug, Default)]
pub struct Painter {
    prev: Vec<String>,
}

impl Painter {
    /// A frame: only the lines that changed (all of them after a resize, `full`), in the terminal's synchronized update
    /// (mode 2026), so a frame arrives whole. The pane gone: the widget ends.
    pub fn paint(&mut self, lines: &[String], full: bool) {
        if full {
            self.prev.clear();
        }
        let mut buf = String::from("\x1b[?2026h\x1b[?25l");
        if self.prev.is_empty() {
            buf += "\x1b[2J";
        }
        for (i, line) in lines.iter().enumerate() {
            if self.prev.get(i) == Some(line) {
                continue;
            }
            let _ = write!(buf, "\x1b[{};1H{line}\x1b[K", i + 1);
        }
        if self.prev.len() > lines.len() {
            let _ = write!(buf, "\x1b[{};1H\x1b[J", lines.len() + 1);
        }
        buf += "\x1b[?2026l";
        let mut out = std::io::stdout().lock();
        if out.write_all(buf.as_bytes()).and_then(|()| out.flush()).is_err() {
            std::process::exit(0);
        }
        self.prev = lines.to_vec();
    }
}

/// The pane's columns and rows (COLUMNS and LINES when stdout is not a terminal, then the default).
pub fn size(default: (usize, usize)) -> (usize, usize) {
    let mut ws = libc::winsize { ws_row: 0, ws_col: 0, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: TIOCGWINSZ fills the struct we give it.
    if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &raw mut ws) } == 0 && ws.ws_col > 0 && ws.ws_row > 0 {
        return (ws.ws_col as usize, ws.ws_row as usize);
    }
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse().ok());
    (env("COLUMNS").unwrap_or(default.0), env("LINES").unwrap_or(default.1))
}

/// At most `n` characters of `s`.
pub fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn sock_path() -> String {
    std::env::var("CARBONIAN_SHELL_SOCK").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
        let dir = std::env::var("XDG_RUNTIME_DIR").ok().filter(|s| !s.is_empty());
        // SAFETY: getuid cannot fail.
        format!("{}/carbonian-shell.sock", dir.unwrap_or_else(|| format!("/run/user/{}", unsafe { libc::getuid() })))
    })
}

/// The compositor's word on a panel (python3-carbonian's panelstate, in Rust): with `watch` one socket stays open and
/// a line comes only when a panel changes; an older shell is asked with `state`; no answer at all counts as shown.
#[derive(Debug)]
pub struct Panel {
    name: String,
    sock: Option<UnixStream>,
    buf: Vec<u8>,
    last: Option<String>,
    retry_at: Instant,
    seen: bool,
    sig: i32,
    resized: bool,
}

impl Panel {
    /// For the panel `name` (widgets); SIGWINCH comes through a signalfd, so one poll waits for everything.
    pub fn new(name: &str) -> Panel {
        // SAFETY: a signal set of our own, the signal blocked for this thread and read from the descriptor instead.
        let sig = unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&raw mut set);
            libc::sigaddset(&raw mut set, libc::SIGWINCH);
            libc::sigprocmask(libc::SIG_BLOCK, &raw const set, std::ptr::null_mut());
            libc::signalfd(-1, &raw const set, libc::SFD_NONBLOCK | libc::SFD_CLOEXEC)
        };
        Panel { name: name.into(), sock: None, buf: Vec::new(), last: None, retry_at: Instant::now(), seen: true, sig, resized: false }
    }

    fn connect(&mut self) {
        if self.sock.is_some() || Instant::now() < self.retry_at {
            return;
        }
        let first = || -> std::io::Result<(UnixStream, Vec<u8>)> {
            let mut s = UnixStream::connect(sock_path())?;
            s.set_read_timeout(Some(Duration::from_secs(1)))?;
            s.write_all(b"watch\n")?;
            let mut buf = Vec::new();
            let mut chunk = [0u8; 512];
            while !buf.contains(&b'\n') {
                let n = s.read(&mut chunk)?;
                if n == 0 {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            s.set_nonblocking(true)?;
            Ok((s, buf))
        };
        match first() {
            Ok((s, buf)) if buf.starts_with(b"ok") => {
                self.sock = Some(s);
                self.buf = buf;
                self.take_lines();
            }
            _ => self.retry_at = Instant::now() + Duration::from_secs(30),
        }
    }

    fn take_lines(&mut self) {
        if let Some(end) = self.buf.iter().rposition(|&b| b == b'\n') {
            let lines = String::from_utf8_lossy(&self.buf[..end]).into_owned();
            self.last = Some(lines.rsplit('\n').next().unwrap_or_default().trim().to_string());
            self.buf.drain(..=end);
        }
    }

    fn drain(&mut self) {
        let Some(s) = self.sock.as_mut() else { return };
        let mut chunk = [0u8; 2048];
        loop {
            match s.read(&mut chunk) {
                Ok(0) => break self.lost(),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break self.lost(),
            }
        }
        self.take_lines();
    }

    fn lost(&mut self) {
        self.sock = None;
        self.buf.clear();
        self.retry_at = Instant::now() + Duration::from_secs(1);
    }

    /// The `state` line, asked once (an older shell, no `watch`).
    fn state() -> Option<String> {
        let mut s = UnixStream::connect(sock_path()).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        s.write_all(b"state\n").ok()?;
        let mut out = String::new();
        s.read_to_string(&mut out).ok()?;
        let out = out.trim().to_string();
        out.starts_with("ok").then_some(out)
    }

    fn has(line: &str, name: &str) -> bool {
        line.split_whitespace().any(|w| w.strip_prefix(name) == Some("=1"))
    }

    /// Whether the panel is on screen now (`wait()` sleeps by what this said).
    pub fn shown(&mut self) -> bool {
        self.connect();
        self.drain();
        self.seen = match (&self.sock, &self.last) {
            (Some(_), Some(l)) => Panel::has(l, &self.name),
            _ => Panel::state().is_none_or(|l| Panel::has(&l, &self.name)),
        };
        self.seen
    }

    /// Sleep after a look: while shown, `secs` at most; while hidden, until shown again (no timer with `watch`; a look a
    /// second on an older shell). A panel change, a resize or a key (`keys`: stdin) ends it sooner. True: a key is there.
    pub fn wait(&mut self, secs: f64, keys: bool) -> bool {
        let wfd = self.sock.as_ref().map(AsRawFd::as_raw_fd);
        let timeout = if self.seen {
            (secs * 1000.0) as i32
        } else if wfd.is_some() {
            -1
        } else {
            1000
        };
        let mut fds = vec![libc::pollfd { fd: self.sig, events: libc::POLLIN, revents: 0 }];
        if let Some(fd) = wfd {
            fds.push(libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        }
        if keys {
            fds.push(libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 });
        }
        // SAFETY: an array of pollfds of our own.
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if fds[0].revents != 0 {
            let mut info = [0u8; 128];
            // SAFETY: reading the signalfd's records into our buffer.
            while unsafe { libc::read(self.sig, info.as_mut_ptr().cast(), info.len()) } > 0 {}
            self.resized = true;
        }
        if wfd.is_some() && fds[1].revents != 0 {
            self.drain();
        }
        keys && fds.last().is_some_and(|f| f.fd == 0 && f.revents & libc::POLLIN != 0)
    }

    /// Whether the pane was resized since the last frame (it is drawn whole then).
    pub fn take_resized(&mut self) -> bool {
        std::mem::take(&mut self.resized)
    }
}

/// The keys one by one, no echo (cbreak); put back as it was when dropped.
#[derive(Debug)]
pub struct Cbreak(Option<libc::termios>);

impl Cbreak {
    pub fn on() -> Cbreak {
        // SAFETY: the terminal's settings read into our struct and set again changed.
        unsafe {
            if libc::isatty(0) == 0 {
                return Cbreak(None);
            }
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &raw mut t) != 0 {
                return Cbreak(None);
            }
            let old = t;
            t.c_lflag &= !(libc::ICANON | libc::ECHO);
            t.c_cc[libc::VMIN] = 1;
            t.c_cc[libc::VTIME] = 0;
            libc::tcsetattr(0, libc::TCSADRAIN, &raw const t);
            Cbreak(Some(old))
        }
    }

    /// Nothing changed (one frame, --once).
    pub fn none() -> Cbreak {
        Cbreak(None)
    }

    /// For a program that takes the terminal (vit): the settings it had, then cbreak again.
    pub fn pause(&self) {
        if let Some(t) = &self.0 {
            // SAFETY: the settings we saved.
            unsafe { libc::tcsetattr(0, libc::TCSADRAIN, t) };
        }
    }

    pub fn resume(&mut self) {
        if self.0.is_some() {
            let old = self.0.take();
            *self = Cbreak::on();
            if self.0.is_none() {
                self.0 = old;
            }
        }
    }
}

impl Drop for Cbreak {
    fn drop(&mut self) {
        self.pause();
        print!("\x1b[?25h");
        let _ = std::io::stdout().flush();
    }
}

/// The keys waiting on stdin (one read).
pub fn read_keys() -> String {
    let mut b = [0u8; 16];
    // SAFETY: reading stdin into our buffer.
    let n = unsafe { libc::read(0, b.as_mut_ptr().cast(), b.len()) };
    if n <= 0 {
        return String::new();
    }
    String::from_utf8_lossy(&b[..n as usize]).into_owned()
}

/// A program's output when it ends well within `secs` (else nothing: killed). SIGWINCH unblocked for it.
pub fn run(program: &str, args: &[&str], secs: u64, input: Option<&str>) -> String {
    run_opt(program, args, secs, input).unwrap_or_default()
}

/// The same, None when it failed, could not start or took too long (an empty answer is Some("")).
pub fn run_opt(program: &str, args: &[&str], secs: u64, input: Option<&str>) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::null()).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    unblock_for(&mut cmd);
    let Ok(mut child) = cmd.spawn() else { return None };
    if let (Some(text), Some(mut w)) = (input, child.stdin.take()) {
        let _ = w.write_all(text.as_bytes());
    }
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(Duration::from_secs(secs)) {
        Ok(Ok(o)) if o.status.success() => Some(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Ok(_) => None,
        Err(_) => {
            // SAFETY: the child we started, gone too long.
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
            None
        }
    }
}

/// SIGWINCH unblocked in a program started from here (the widgets block it for their signalfd).
pub fn unblock_for(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&raw mut set);
            libc::sigaddset(&raw mut set, libc::SIGWINCH);
            libc::sigprocmask(libc::SIG_UNBLOCK, &raw const set, std::ptr::null_mut());
            Ok(())
        });
    }
}

/// Whether a program is on PATH.
pub fn have(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

/// A file's text, trimmed (empty when it cannot be read).
pub fn first(path: &str) -> String {
    std::fs::read_to_string(path).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// The local time now (and seconds since 1970), broken down. The seconds come from std, and only `localtime_r` sees a
/// `time_t` (its symbol and the libc crate's `time_t` agree on every port: ADR 0006, the Pi's 64-bit `time_t`).
pub fn now() -> (libc::tm, i64) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    (local(secs), secs)
}

/// Seconds since 1970 as local time.
pub fn local(secs: i64) -> libc::tm {
    // SAFETY: localtime_r on our own struct.
    unsafe {
        let t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&raw const t, &raw mut tm);
        tm
    }
}

/// strftime on a broken-down time.
pub fn strftime(fmt: &str, tm: &libc::tm) -> String {
    let mut buf = [0u8; 128];
    let f = std::ffi::CString::new(fmt).unwrap_or_default();
    // SAFETY: a buffer of ours and a NUL-ended format.
    let n = unsafe { libc::strftime(buf.as_mut_ptr().cast(), buf.len(), f.as_ptr(), tm) };
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

/// A civil date as days since 1970-01-01 (Howard Hinnant's algorithm), and back.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Monday 0 .. Sunday 6, of days since 1970 (a Thursday).
pub fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

/// A broken-down time for a civil date at noon (for strftime's names).
pub fn tm_of(days: i64) -> libc::tm {
    let (y, m, d) = civil_from_days(days);
    // SAFETY: a zeroed tm filled by hand.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = (y - 1900) as i32;
    tm.tm_mon = (m - 1) as i32;
    tm.tm_mday = d as i32;
    tm.tm_hour = 12;
    tm.tm_wday = ((weekday(days) + 1) % 7) as i32;
    tm.tm_yday = (days - days_from_civil(y, 1, 1)) as i32;
    tm
}

/// Today, as days since 1970 (local).
pub fn today() -> i64 {
    let (tm, _) = now();
    days_from_civil(i64::from(tm.tm_year) + 1900, i64::from(tm.tm_mon) + 1, i64::from(tm.tm_mday))
}
