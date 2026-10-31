//! carbonian-clock: a big-digit clock for a terminal pane, Carbonian's "time" widget (widgets.conf).
//!
//! The digits are a small bitmap font drawn with the half-block characters (two pixels a cell, one above the other, so
//! a pixel is about square): 5 rows tall, 3 or 2 times that in a pane with room for it, 3 rows in a small one, plain
//! text in a tiny one. They are in the terminal's ANSI magenta, the accent of every Carbonian palette, so a palette
//! change recolours them without a redraw. A date line (the locale's names, strftime) goes under them when it fits.
//!
//! It costs nothing while nobody looks. It draws only when the text changes: one timer (a timerfd on the wall clock,
//! absolute, so a suspend or a clock change cannot leave it late) wakes it at the next minute, or second with seconds
//! on. With `--panel NAME` it keeps the compositor's `watch` connection open (carbonian-ctl(1)): while that panel is
//! hidden the timer is off and it sleeps on the socket, and the moment the panel opens it draws the time. Without the
//! socket (an older shell, outside Carbonian) it keeps the timer alone. SIGWINCH redraws it at the pane's new size.
//!
//! Settings: /etc/carbonian/clock.conf, then ~/.config/carbonian/clock.conf, then `--KEY VALUE` on the command line,
//! read again each time the panel opens (clock.conf(5)). `--once` prints one frame and exits.

use std::fmt::Write as _;
use std::ffi::{CString, c_char, c_int, c_long, c_ulong, c_void};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::process::exit;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------------------------------------------------
// The fonts: '#' is a pixel. Two pixel rows make one row of cells (upper and lower half blocks).

#[derive(Debug)]
struct Font {
    height: usize,
    gap: usize,
    digits: [&'static [&'static str]; 10],
    colon: &'static [&'static str],
}

/// 6 x 10 pixels, 5 rows: strokes two pixels thick, the round digits with their corners cut.
const LARGE: Font = Font {
    height: 10,
    gap: 2,
    digits: [
        &[".####.", "######", "##..##", "##..##", "##..##", "##..##", "##..##", "##..##", "######", ".####."],
        &[".###..", "####..", "..##..", "..##..", "..##..", "..##..", "..##..", "..##..", "######", "######"],
        &[".####.", "######", "....##", "....##", ".#####", "#####.", "##....", "##....", "######", "######"],
        &[".####.", "######", "....##", "....##", "..####", "..####", "....##", "....##", "######", ".####."],
        &["##..##", "##..##", "##..##", "##..##", "######", "######", "....##", "....##", "....##", "....##"],
        &["######", "######", "##....", "##....", "#####.", "######", "....##", "....##", "######", "#####."],
        &[".####.", "######", "##....", "##....", "#####.", "######", "##..##", "##..##", "######", ".####."],
        &["######", "######", "....##", "....##", "....##", "....##", "....##", "....##", "....##", "....##"],
        &[".####.", "######", "##..##", "##..##", ".####.", ".####.", "##..##", "##..##", "######", ".####."],
        &[".####.", "######", "##..##", "##..##", "######", ".#####", "....##", "....##", "######", ".####."],
    ],
    colon: &["..", "..", "##", "##", "..", "..", "##", "##", "..", ".."],
};

/// 3 x 5 pixels, 3 rows (the last half empty): for a pane too small for the large one.
const SMALL: Font = Font {
    height: 5,
    gap: 1,
    digits: [
        &["###", "#.#", "#.#", "#.#", "###"],
        &[".#.", "##.", ".#.", ".#.", "###"],
        &["###", "..#", "###", "#..", "###"],
        &["###", "..#", "###", "..#", "###"],
        &["#.#", "#.#", "###", "..#", "..#"],
        &["###", "#..", "###", "..#", "###"],
        &["###", "#..", "###", "#.#", "###"],
        &["###", "..#", "..#", "..#", "..#"],
        &["###", "#.#", "###", "#.#", "###"],
        &["###", "#.#", "###", "..#", "###"],
    ],
    colon: &[".", "#", ".", "#", "."],
};

/// The rows of cells that draw TEXT (digits and colons) in FONT, each pixel SCALE x SCALE. All rows have the same width.
fn render(font: &Font, text: &str, scale: usize) -> Vec<String> {
    let mut px: Vec<Vec<bool>> = vec![Vec::new(); font.height];
    let glyphs = text.chars().filter_map(|c| match c {
        '0'..='9' => Some(font.digits[c as usize - '0' as usize]),
        ':' => Some(font.colon),
        _ => None,
    });
    for (i, glyph) in glyphs.enumerate() {
        for (row, bits) in px.iter_mut().zip(glyph.iter()) {
            if i > 0 {
                row.extend(std::iter::repeat_n(false, font.gap));
            }
            row.extend(bits.bytes().map(|b| b == b'#'));
        }
    }
    let px: Vec<Vec<bool>> = px
        .iter()
        .flat_map(|row| {
            let wide: Vec<bool> = row.iter().flat_map(|&p| std::iter::repeat_n(p, scale)).collect();
            std::iter::repeat_n(wide, scale)
        })
        .collect();
    px.chunks(2)
        .map(|pair| {
            (0..pair[0].len())
                .map(|x| match (pair[0][x], pair.get(1).is_some_and(|b| b[x])) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                })
                .collect()
        })
        .collect()
}

fn width(s: &str) -> usize {
    s.chars().count()
}

// ---------------------------------------------------------------------------------------------------------------------
// The settings (clock.conf(5)): defaults, then /etc, then the user's file, then the command line.

#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    Auto,
    Large,
    Small,
    Text,
}

#[derive(Clone, Debug, PartialEq)]
struct Look {
    h12: bool,
    seconds: bool,
    date: bool,
    date_format: String,
    size: Size,
    color: String, // the SGR parameter: 35 is ANSI magenta, the accent
}

impl Default for Look {
    fn default() -> Self {
        Look {
            h12: false,
            seconds: false,
            date: true,
            date_format: "%a %-d %b".into(),
            size: Size::Auto,
            color: "35".into(),
        }
    }
}

const KEYS: [&str; 6] = ["format", "seconds", "date", "date-format", "size", "color"];

fn yes_no(v: &str) -> Option<bool> {
    match v {
        "yes" | "on" | "true" | "1" => Some(true),
        "no" | "off" | "false" | "0" => Some(false),
        _ => None,
    }
}

/// The SGR colour parameter of a `color` value: accent, default, a colour's name, or `ansi N` (0 to 15).
fn color_sgr(v: &str) -> Option<String> {
    const NAMES: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
    let words: Vec<&str> = v.split_whitespace().collect();
    match words.as_slice() {
        ["accent"] => Some("35".into()),
        ["default" | "foreground"] => Some("39".into()),
        ["ansi", n] => match n.parse::<u8>().ok()? {
            n @ 0..=7 => Some((30 + n).to_string()),
            n @ 8..=15 => Some((90 + n - 8).to_string()),
            _ => None,
        },
        [name] => NAMES.iter().position(|c| c == name).map(|i| (30 + i).to_string()),
        _ => None,
    }
}

/// One setting; false (and nothing changed) for an unknown key or a bad value.
fn apply(look: &mut Look, key: &str, value: &str) -> bool {
    match key {
        "format" => match value {
            "24h" => look.h12 = false,
            "12h" => look.h12 = true,
            _ => return false,
        },
        "seconds" => match yes_no(value) {
            Some(b) => look.seconds = b,
            None => return false,
        },
        "date" => match yes_no(value) {
            Some(b) => look.date = b,
            None => return false,
        },
        "date-format" => {
            if value.is_empty() || value.contains('\0') {
                return false;
            }
            look.date_format = value.into();
        }
        "size" => {
            look.size = match value {
                "auto" => Size::Auto,
                "large" => Size::Large,
                "small" => Size::Small,
                "text" => Size::Text,
                _ => return false,
            }
        }
        "color" => match color_sgr(value) {
            Some(c) => look.color = c,
            None => return false,
        },
        _ => return false,
    }
    true
}

/// `key value` lines (`key=value` too); `#` at the start of a line or after a blank starts a comment.
fn parse_conf(text: &str, look: &mut Look) {
    for line in text.lines() {
        let line = line.split(" #").next().unwrap_or_default().split("\t#").next().unwrap_or_default().trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(i) = line.find(|c: char| c.is_whitespace() || c == '=') else { continue };
        let value = line[i..].trim_start().trim_start_matches('=').trim();
        apply(look, &line[..i], value);
    }
}

fn conf_paths() -> Vec<String> {
    let user = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOME").ok().map(|h| format!("{h}/.config")));
    let mut paths = vec!["/etc/carbonian/clock.conf".to_string()];
    paths.extend(user.map(|d| format!("{d}/carbonian/clock.conf")));
    paths
}

fn load(cli: &[(String, String)]) -> Look {
    let mut look = Look::default();
    for path in conf_paths() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            parse_conf(&text, &mut look);
        }
    }
    for (k, v) in cli {
        apply(&mut look, k, v);
    }
    look
}

// ---------------------------------------------------------------------------------------------------------------------
// The time: libc's localtime_r (the time zone of /etc/localtime or TZ) and strftime (the locale's names).

#[repr(C)]
#[derive(Debug)]
struct Tm {
    sec: c_int,
    min: c_int,
    hour: c_int,
    mday: c_int,
    mon: c_int,
    year: c_int,
    wday: c_int,
    yday: c_int,
    isdst: c_int,
    gmtoff: c_long,
    zone: *const c_char,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Timespec {
    sec: c_long,
    nsec: c_long,
}

#[repr(C)]
#[derive(Debug)]
struct Itimerspec {
    interval: Timespec,
    value: Timespec,
}

#[repr(C)]
#[derive(Debug)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

#[repr(C)]
#[derive(Debug, Default)]
struct Winsize {
    rows: u16,
    cols: u16,
    xpixel: u16,
    ypixel: u16,
}

// c_long is time_t on the four ports (32 bits on armhf, whose glibc keeps these symbols for it)
unsafe extern "C" {
    fn localtime_r(t: *const c_long, tm: *mut Tm) -> *mut Tm;
    fn tzset();
    fn strftime(s: *mut c_char, max: usize, format: *const c_char, tm: *const Tm) -> usize;
    fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
    fn timerfd_create(clock: c_int, flags: c_int) -> c_int;
    fn timerfd_settime(fd: c_int, flags: c_int, new: *const Itimerspec, old: *mut Itimerspec) -> c_int;
    fn poll(fds: *mut PollFd, n: c_ulong, timeout: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn isatty(fd: c_int) -> c_int;
    fn tcgetattr(fd: c_int, termios: *mut c_void) -> c_int;
    fn tcsetattr(fd: c_int, action: c_int, termios: *const c_void) -> c_int;
    fn sigemptyset(set: *mut c_void) -> c_int;
    fn sigaddset(set: *mut c_void, sig: c_int) -> c_int;
    fn pthread_sigmask(how: c_int, set: *const c_void, old: *mut c_void) -> c_int;
    fn signalfd(fd: c_int, mask: *const c_void, flags: c_int) -> c_int;
}

const LC_ALL: c_int = 6;
const CLOCK_REALTIME: c_int = 0;
const TFD_TIMER_ABSTIME: c_int = 1;
const TFD_TIMER_CANCEL_ON_SET: c_int = 2;
const O_NONBLOCK: c_int = 0o4000;
const O_CLOEXEC: c_int = 0o2_000_000;
const TIOCGWINSZ: c_ulong = 0x5413;
const POLLIN: i16 = 1;
const SIGHUP: c_int = 1;
const SIGINT: c_int = 2;
const SIGTERM: c_int = 15;
const SIGWINCH: c_int = 28;

fn local(t: i64) -> Tm {
    let mut tm = Tm { sec: 0, min: 0, hour: 0, mday: 1, mon: 0, year: 70, wday: 4, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    let t = t as c_long;
    unsafe { localtime_r(&raw const t, &raw mut tm) };
    tm
}

fn strf(format: &str, tm: &Tm) -> String {
    let Ok(f) = CString::new(format) else { return String::new() };
    let mut buf = [0u8; 256];
    let n = unsafe { strftime(buf.as_mut_ptr().cast(), buf.len(), f.as_ptr(), tm) };
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The digits: 24 h with a leading zero (09:05), 12 h without (9:05, 12:05 at midnight and noon).
fn time_text(hour: i32, min: i32, sec: i32, h12: bool, seconds: bool) -> String {
    let mut s = if h12 {
        let h = if hour % 12 == 0 { 12 } else { hour % 12 };
        format!("{h}:{min:02}")
    } else {
        format!("{hour:02}:{min:02}")
    };
    if seconds {
        let _ = write!(s, ":{sec:02}");
    }
    s
}

/// What a frame shows.
#[derive(Debug, Default, PartialEq)]
struct Shown {
    time: String,
    ampm: String,
    date: String,
}

fn shown_at(look: &Look, t: i64) -> Shown {
    let tm = local(t);
    let ampm = if look.h12 {
        let p = strf("%p", &tm).trim().to_lowercase();
        if p.is_empty() { (if tm.hour < 12 { "am" } else { "pm" }).to_string() } else { p }
    } else {
        String::new()
    };
    let date = if look.date { strf(&look.date_format, &tm).trim().to_string() } else { String::new() };
    Shown { time: time_text(tm.hour, tm.min, tm.sec, look.h12, look.seconds), ampm, date }
}

/// The next whole minute (or second) after T: when the text changes next.
fn next_boundary(t: i64, period: i64) -> i64 {
    (t.div_euclid(period) + 1) * period
}

/// /etc/localtime changed (timedatectl set-timezone): glibc reads it once, and again only when TZ changes. So TZ goes
/// between unset and another name of the same file, and `tzset()` reads it. A TZ the user set is left alone.
#[derive(Debug, Default)]
struct Zone {
    seen: Option<String>,
    flip: bool,
    user_tz: bool,
}

impl Zone {
    fn check(&mut self) {
        if self.user_tz {
            return;
        }
        let key = std::fs::metadata("/etc/localtime").ok().map(|m| {
            use std::os::unix::fs::MetadataExt;
            let link = std::fs::read_link("/etc/localtime").map(|p| p.display().to_string()).unwrap_or_default();
            format!("{} {} {} {link}", m.ino(), m.mtime(), m.len())
        });
        if self.seen.is_some() && key != self.seen {
            self.flip = !self.flip;
            // single-threaded: nothing reads the environment meanwhile
            unsafe {
                if self.flip {
                    std::env::set_var("TZ", "/etc/./localtime");
                } else {
                    std::env::remove_var("TZ");
                }
                tzset();
            }
        }
        self.seen = key;
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The frame: the largest size that fits the pane, centred, the date under it when it fits too.

/// ROWS lines for a pane of COLS x ROWS (escape sequences for the colour, no trailing blanks).
fn frame(look: &Look, shown: &Shown, cols: usize, rows: usize) -> Vec<String> {
    // twice the size (each pixel a whole cell; three times would split the corners' half blocks), the large digits,
    // the small ones, the plain text
    let tries: &[(Size, usize)] = match look.size {
        Size::Auto => &[(Size::Large, 2), (Size::Large, 1), (Size::Small, 1), (Size::Text, 1)],
        Size::Large => &[(Size::Large, 1), (Size::Small, 1), (Size::Text, 1)],
        Size::Small => &[(Size::Small, 1), (Size::Text, 1)],
        Size::Text => &[(Size::Text, 1)],
    };
    let suffix = if shown.ampm.is_empty() { 0 } else { 1 + width(&shown.ampm) };
    let fits = |b: &[String], extra: usize| width(&b[0]) + suffix <= cols && b.len() + extra <= rows;
    let dated = !shown.date.is_empty() && width(&shown.date) <= cols;
    // the first size that fits: with the date under it (after a blank row when there is room), else alone; the doubled
    // size only with its date (a pane that fits it alone shows the large digits and the date)
    let pick = tries.iter().find_map(|&(size, k)| {
        let b = match size {
            Size::Large => render(&LARGE, &shown.time, k),
            Size::Small => render(&SMALL, &shown.time, k),
            _ => vec![shown.time.clone()],
        };
        let (gap, with_date) = if dated && fits(&b, 2) {
            (1, true)
        } else if dated && fits(&b, 1) {
            (0, true)
        } else if (!dated || k == 1) && fits(&b, 0) {
            (0, false)
        } else {
            return None;
        };
        Some((b, gap, with_date))
    });
    let mut out = vec![String::new(); rows];
    let Some((block, gap, dated)) = pick else {
        // not even the plain text: what fits of it
        if rows > 0 {
            let t: String = shown.time.chars().take(cols).collect();
            out[(rows - 1) / 2] = format!("\x1b[{}m{t}\x1b[0m", look.color);
        }
        return out;
    };
    let total = block.len() + if dated { 1 + gap } else { 0 };
    let top = (rows - total) / 2;
    let left = " ".repeat((cols - width(&block[0]) - suffix) / 2);
    for (r, line) in block.iter().enumerate() {
        let last = r + 1 == block.len();
        let line = if last && suffix > 0 { line.as_str() } else { line.trim_end() };
        out[top + r] = if line.is_empty() { String::new() } else { format!("{left}\x1b[{}m{line}\x1b[0m", look.color) };
        if last && suffix > 0 {
            let _ = write!(out[top + r], " {}", shown.ampm);
        }
    }
    if dated {
        out[top + block.len() + gap] = format!("{}{}", " ".repeat((cols - width(&shown.date)) / 2), shown.date);
    }
    out
}

fn strip_sgr(s: &str) -> String {
    let mut out = String::new();
    let mut esc = false;
    for c in s.chars() {
        if esc {
            esc = !c.is_ascii_alphabetic();
        } else if c == '\x1b' {
            esc = true;
        } else {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// The terminal and the compositor.

fn pane_size() -> (usize, usize) {
    let mut ws = Winsize::default();
    if unsafe { ioctl(1, TIOCGWINSZ, &raw mut ws) } == 0 && ws.cols > 0 && ws.rows > 0 {
        return (ws.cols as usize, ws.rows as usize);
    }
    let env = |k: &str, d: usize| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    (env("COLUMNS", 80), env("LINES", 24))
}

/// Draws a frame: only the rows that changed, in one synchronized update.
#[derive(Debug, Default)]
struct Painter {
    prev: Vec<String>,
}

impl Painter {
    fn paint(&mut self, lines: Vec<String>, full: bool) {
        if full {
            self.prev.clear();
        }
        let mut buf = String::from("\x1b[?2026h");
        if self.prev.is_empty() {
            buf += "\x1b[H\x1b[2J";
        }
        let mut changed = self.prev.is_empty();
        for (i, line) in lines.iter().enumerate() {
            if self.prev.get(i) != Some(line) {
                let _ = write!(buf, "\x1b[{};1H{line}\x1b[K", i + 1);
                changed = true;
            }
        }
        if !changed {
            return;
        }
        buf += "\x1b[?2026l";
        let mut out = std::io::stdout().lock();
        if out.write_all(buf.as_bytes()).and_then(|()| out.flush()).is_err() {
            exit(0); // the pane is gone
        }
        self.prev = lines;
    }
}

/// The compositor's control socket, as panelstate finds it.
fn sock_path() -> String {
    std::env::var("CARBONIAN_SHELL_SOCK").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
        let dir = std::env::var("XDG_RUNTIME_DIR").ok().filter(|s| !s.is_empty());
        let dir = dir.unwrap_or_else(|| {
            use std::os::unix::fs::MetadataExt;
            format!("/run/user/{}", std::fs::metadata("/proc/self").map_or(0, |m| m.uid()))
        });
        format!("{dir}/carbonian-shell.sock")
    })
}

/// Whether the panel is on screen, from the compositor's `watch` stream. No panel, no socket or a shell without
/// `watch`: always shown (the clock keeps its timer).
#[derive(Debug)]
struct Watch {
    panel: Option<String>,
    sock: Option<UnixStream>,
    buf: Vec<u8>,
    last: String,
    retry_at: Instant,
}

impl Watch {
    fn connect(&mut self) {
        if self.panel.is_none() || self.sock.is_some() || Instant::now() < self.retry_at {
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

    fn fd(&self) -> Option<c_int> {
        self.sock.as_ref().map(AsRawFd::as_raw_fd)
    }

    fn take_lines(&mut self) {
        if let Some(end) = self.buf.iter().rposition(|&b| b == b'\n') {
            let lines = String::from_utf8_lossy(&self.buf[..end]).into_owned();
            self.last = lines.rsplit('\n').next().unwrap_or_default().trim().to_string();
            self.buf.drain(..=end);
        }
    }

    /// Read what the socket has, without waiting.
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
        self.retry_at = Instant::now() + Duration::from_secs(1); // the next tick (a shell that restarts takes a moment)
    }

    fn shown(&self) -> bool {
        match (&self.panel, &self.sock) {
            (Some(p), Some(_)) => self.last.split_whitespace().any(|w| w.strip_prefix(p.as_str()) == Some("=1")),
            _ => true,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------

const USAGE: &str = "usage: carbonian-clock [--once] [--panel NAME] [--format 24h|12h] [--seconds yes|no] [--date yes|no]
                       [--date-format STRFTIME] [--size auto|large|small|text] [--color accent|NAME|ansi N]
A big-digit clock for a terminal pane. The keys are clock.conf(5)'s, and win over its files.
  --once        print one frame for the terminal's size (COLUMNS and LINES when it is not one) and exit
  --panel NAME  sleep while the compositor's panel NAME (widgets) is hidden";

fn usage_error(why: &str) -> ! {
    eprintln!("carbonian-clock: {why}\n{USAGE}");
    exit(2);
}

/// The terminal settings to put back on the way out.
static mut SAVED_TERMIOS: Option<[u32; 15]> = None;

fn restore_and_exit() -> ! {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(b"\x1b[0m\x1b[?7h\x1b[?25h\x1b[?1049l");
    let _ = out.flush();
    if let Some(t) = unsafe { (&raw const SAVED_TERMIOS).read() } {
        unsafe { tcsetattr(0, 0, t.as_ptr().cast()) };
    }
    exit(0);
}

#[allow(clippy::too_many_lines)]
fn main() {
    let mut once = false;
    let mut panel = None;
    let mut cli: Vec<(String, String)> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--once" => once = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            _ if a.starts_with("--") => {
                let body = &a[2..];
                let (k, v) = match body.split_once('=') {
                    Some((k, v)) => (k.to_string(), v.to_string()),
                    None => (body.to_string(), args.next().unwrap_or_else(|| usage_error(&format!("{a} needs a value")))),
                };
                if k == "panel" {
                    panel = Some(v);
                } else if KEYS.contains(&k.as_str()) {
                    if !apply(&mut Look::default(), &k, &v) {
                        eprintln!("carbonian-clock: ignoring --{k} {v}: not a value it takes");
                    }
                    cli.push((k, v));
                } else {
                    usage_error(&format!("unknown option {a}"));
                }
            }
            _ => usage_error(&format!("unexpected {a}")),
        }
    }
    unsafe {
        setlocale(LC_ALL, c"".as_ptr());
        tzset();
    }
    let mut look = load(&cli);

    if once {
        let t = std::env::var("CARBONIAN_CLOCK_NOW").ok().and_then(|v| v.parse().ok()).unwrap_or_else(now);
        let (cols, rows) = pane_size();
        let color = unsafe { isatty(1) } == 1;
        let lines: Vec<String> = frame(&look, &shown_at(&look, t), cols, rows)
            .into_iter()
            .map(|l| if color { l } else { strip_sgr(&l).trim_end().to_string() })
            .collect();
        let first = lines.iter().position(|l| !l.is_empty()).unwrap_or(0);
        let end = lines.iter().rposition(|l| !l.is_empty()).map_or(0, |i| i + 1);
        for l in &lines[first..end.max(first)] {
            println!("{l}");
        }
        return;
    }

    // SIGWINCH (resize) and the ending signals through a signalfd, so that one poll() waits for everything
    let mut mask = [0u64; 16]; // glibc's sigset_t: 128 bytes
    let sfd = unsafe {
        sigemptyset(mask.as_mut_ptr().cast());
        for s in [SIGWINCH, SIGINT, SIGTERM, SIGHUP] {
            sigaddset(mask.as_mut_ptr().cast(), s);
        }
        pthread_sigmask(0, mask.as_ptr().cast(), std::ptr::null_mut()); // SIG_BLOCK
        let fd = signalfd(-1, mask.as_ptr().cast(), O_CLOEXEC | O_NONBLOCK);
        if fd < 0 {
            pthread_sigmask(1, mask.as_ptr().cast(), std::ptr::null_mut());
        }
        fd
    };
    let tfd = unsafe { timerfd_create(CLOCK_REALTIME, O_CLOEXEC | O_NONBLOCK) };

    // keys typed into the pane are read and dropped, not echoed over the digits
    let keys = unsafe { isatty(0) } == 1;
    if keys {
        let mut t = [0u32; 15]; // glibc's struct termios: c_lflag is the fourth word
        if unsafe { tcgetattr(0, t.as_mut_ptr().cast()) } == 0 {
            unsafe { SAVED_TERMIOS = Some(t) };
            t[3] &= !(0o10 | 0o2); // ECHO, ICANON
            unsafe { tcsetattr(0, 0, t.as_ptr().cast()) };
        }
    }
    {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(b"\x1b[?1049h\x1b[?25l\x1b[?7l");
    }

    let mut watch = Watch { panel, sock: None, buf: Vec::new(), last: String::new(), retry_at: Instant::now() };
    watch.connect();
    let mut zone = Zone { user_tz: std::env::var_os("TZ").is_some(), ..Zone::default() };
    zone.check();
    let mut painter = Painter::default();
    let (mut cols, mut rows) = pane_size();
    let draw = |painter: &mut Painter, look: &Look, cols, rows, full| {
        painter.paint(frame(look, &shown_at(look, now()), cols, rows), full);
    };
    draw(&mut painter, &look, cols, rows, true);
    let mut shown = watch.shown();
    let mut armed = false;
    loop {
        let period = if look.seconds { 1 } else { 60 };
        let at = next_boundary(now(), period);
        if tfd >= 0 && (shown || armed) {
            let value = Timespec { sec: if shown { at as c_long } else { 0 }, nsec: 0 };
            let spec = Itimerspec { interval: Timespec { sec: 0, nsec: 0 }, value };
            let flags = if shown { TFD_TIMER_ABSTIME | TFD_TIMER_CANCEL_ON_SET } else { 0 };
            unsafe { timerfd_settime(tfd, flags, &raw const spec, std::ptr::null_mut()) };
            armed = shown;
        }
        let mut fds: Vec<PollFd> = [Some(sfd).filter(|&f| f >= 0), Some(tfd).filter(|&f| f >= 0), watch.fd(), keys.then_some(0)]
            .into_iter()
            .flatten()
            .map(|fd| PollFd { fd, events: POLLIN, revents: 0 })
            .collect();
        // no timerfd: poll's own timeout to the boundary
        let timeout = if tfd < 0 && shown { ((at - now()).max(0) * 1000 + 5) as c_int } else { -1 };
        let n = unsafe { poll(fds.as_mut_ptr(), fds.len() as c_ulong, timeout) };
        let ready = |fd: c_int| fds.iter().any(|p| p.fd == fd && p.revents != 0);
        let mut redraw = n == 0; // the poll timeout: a boundary
        let mut full = false;
        if sfd >= 0 && ready(sfd) {
            let mut info = [0u8; 128]; // struct signalfd_siginfo; ssi_signo first
            while unsafe { read(sfd, info.as_mut_ptr().cast(), info.len()) } == 128 {
                match u32::from_ne_bytes([info[0], info[1], info[2], info[3]]) as c_int {
                    SIGWINCH => {
                        (cols, rows) = pane_size();
                        redraw = true;
                        full = true;
                    }
                    _ => restore_and_exit(),
                }
            }
        }
        if tfd >= 0 && ready(tfd) {
            let mut ticks = [0u8; 8];
            unsafe { read(tfd, ticks.as_mut_ptr().cast(), 8) }; // the count, or ECANCELED: the clock was set
            armed = false;
            redraw = true;
            watch.connect(); // a socket that was missing or lost: look again, at most every 30 s
        }
        if let Some(w) = watch.fd()
            && ready(w)
        {
            watch.drain();
        }
        if keys && ready(0) {
            let mut junk = [0u8; 256];
            if unsafe { read(0, junk.as_mut_ptr().cast(), junk.len()) } <= 0 {
                restore_and_exit(); // the pane's input is gone
            }
        }
        let now_shown = watch.shown();
        if now_shown && !shown {
            // the panel opened: the settings and the time zone may have changed meanwhile
            look = load(&cli);
            zone.check();
            redraw = true;
        }
        shown = now_shown;
        if redraw {
            draw(&mut painter, &look, cols, rows, full);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[String]) -> Vec<String> {
        lines.iter().map(|l| strip_sgr(l).trim_end().to_string()).collect()
    }

    #[test]
    fn fonts_are_regular() {
        for (font, w) in [(&LARGE, 6), (&SMALL, 3)] {
            for d in font.digits {
                assert_eq!(d.len(), font.height);
                assert!(d.iter().all(|r| r.len() == w && r.bytes().all(|b| b == b'#' || b == b'.')));
            }
            assert_eq!(font.colon.len(), font.height);
        }
    }

    #[test]
    fn large_digits() {
        let r = render(&LARGE, "0123456789", 1);
        let want = [
            "▄████▄  ▄███    ▄████▄  ▄████▄  ██  ██  ██████  ▄████▄  ██████  ▄████▄  ▄████▄",
            "██  ██    ██        ██      ██  ██  ██  ██      ██          ██  ██  ██  ██  ██",
            "██  ██    ██    ▄████▀    ████  ██████  █████▄  █████▄      ██   ████   ▀█████",
            "██  ██    ██    ██          ██      ██      ██  ██  ██      ██  ██  ██      ██",
            "▀████▀  ██████  ██████  ▀████▀      ██  █████▀  ▀████▀      ██  ▀████▀  ▀████▀",
        ];
        let got: Vec<&str> = r.iter().map(|l| l.trim_end()).collect();
        assert_eq!(got, want);
        // every row as wide as the text: 10 digits of 6 and 9 gaps of 2
        assert!(r.iter().all(|l| width(l) == 78));
    }

    #[test]
    fn small_digits_and_colon() {
        let r = render(&SMALL, "12:34", 1);
        assert_eq!(r, ["▄█  ▀▀█ ▄ ▀▀█ █ █", " █  █▀▀ ▄ ▀▀█ ▀▀█", "▀▀▀ ▀▀▀   ▀▀▀   ▀"]);
    }

    #[test]
    fn scaled() {
        let r = render(&LARGE, "1", 2);
        assert_eq!(r.len(), 10);
        assert!(r.iter().all(|l| width(l) == 12));
        assert_eq!(r[0], "  ██████    ");
        assert_eq!(r[1], "████████    ");
    }

    #[test]
    fn time_formats() {
        assert_eq!(time_text(9, 5, 7, false, false), "09:05");
        assert_eq!(time_text(21, 7, 5, false, true), "21:07:05");
        assert_eq!(time_text(0, 5, 0, true, false), "12:05");
        assert_eq!(time_text(12, 0, 0, true, false), "12:00");
        assert_eq!(time_text(13, 7, 9, true, true), "1:07:09");
    }

    #[test]
    fn boundaries() {
        assert_eq!(next_boundary(120, 60), 180);
        assert_eq!(next_boundary(179, 60), 180);
        assert_eq!(next_boundary(179, 1), 180);
    }

    #[test]
    fn conf_files() {
        let mut look = Look::default();
        parse_conf("# a comment\n\nseconds yes\nformat=12h\ndate no  # inline\nsize huge\ncolor ansi 12\nnonsense 3\n", &mut look);
        assert!(look.seconds && look.h12 && !look.date);
        assert_eq!(look.size, Size::Auto); // a bad value is ignored
        assert_eq!(look.color, "94");
        parse_conf("date-format %A, %-d de %B\ncolor accent\n", &mut look);
        assert_eq!(look.date_format, "%A, %-d de %B");
        assert_eq!(look.color, "35");
    }

    #[test]
    fn colours() {
        assert_eq!(color_sgr("accent").as_deref(), Some("35"));
        assert_eq!(color_sgr("cyan").as_deref(), Some("36"));
        assert_eq!(color_sgr("ansi 8").as_deref(), Some("90"));
        assert_eq!(color_sgr("ansi 16"), None);
        assert_eq!(color_sgr("purple"), None);
    }

    fn shown(time: &str, ampm: &str, date: &str) -> Shown {
        Shown { time: time.into(), ampm: ampm.into(), date: date.into() }
    }

    #[test]
    fn the_largest_that_fits() {
        let look = Look::default();
        let s = shown("21:07", "", "sáb 31 out");
        // 40 x 9: the large digits (34 wide, 5 rows), a blank row, the date, centred
        let f = plain(&frame(&look, &s, 40, 9));
        assert_eq!(f.len(), 9);
        assert_eq!(f[0], "");
        assert_eq!(f[1], "   ▄████▄  ▄███        ▄████▄  ██████");
        assert_eq!(f[6], "");
        assert_eq!(f[7], "               sáb 31 out");
        assert_eq!(f[8], "");
        // 40 x 6: no room for the blank row
        let f = plain(&frame(&look, &s, 40, 6));
        assert_eq!(f[5], "               sáb 31 out");
        // 20 x 5: the small digits
        let f = plain(&frame(&look, &s, 20, 5));
        assert_eq!(f[0], " ▀▀█ ▄█  ▄ █▀█ ▀▀█");
        // 7 x 1: the plain text
        assert_eq!(plain(&frame(&look, &s, 7, 1)), [" 21:07"]);
        // 80 x 14: twice the size
        let f = plain(&frame(&look, &s, 80, 14));
        assert!(width(&f.iter().find(|l| !l.is_empty()).unwrap().trim_start().to_string()) > 60);
    }

    #[test]
    fn colour_and_ampm() {
        let look = Look { h12: true, ..Look::default() };
        let f = frame(&look, &shown("9:41", "pm", ""), 40, 5);
        assert!(f[0].contains("\x1b[35m"));
        assert!(f[4].ends_with("\x1b[0m pm"));
        assert_eq!(width(&strip_sgr(&f[4])), 5 + 26 + 3);
    }
}
