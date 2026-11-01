//! carbonian-pause-hidden PANEL COMMAND [ARGS...]: runs COMMAND in this pane (its own stdin, stdout and exit status) and
//! stops it (SIGSTOP) while the panel PANEL ('widgets', 'hotspot', 'launcher', ... as the compositor names them) is not on
//! screen, then lets it go on (SIGCONT) when the panel comes back. For a program that animates or ticks by itself (cbonsai
//! writes about 75 times a second, fzf wakes 50 times a second) and that nobody sees: stopped, it costs nothing, and
//! neither does the tmux server that would have taken its output.
//!
//! The compositor says what is on screen on its control socket: with a shell that has `watch` (0.24.64) one connection
//! stays open and a line comes only when a panel changes, so this sleeps until then; an older shell is asked `state` once a
//! second. No answer counts as shown. The first three seconds run free, so that the panel has a picture when it is first
//! opened. If this process goes away the command is killed with it (a stopped command left behind would stay stopped).
//! SIGTERM, SIGHUP and SIGINT are passed on (with a SIGCONT first, when the command is stopped).
//!
//! It is the Python pause-hidden of carbonian-theme 113 to 122, in Rust: the same behaviour in about a tenth of the
//! memory (one runs per paused program: the widgets' bonsai, the hot spot, the launcher).

use std::ffi::{c_int, c_ulong, c_void};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, exit};
use std::time::{Duration, Instant};

const SIGHUP: c_int = 1;
const SIGINT: c_int = 2;
const SIGKILL: c_int = 9;
const SIGTERM: c_int = 15;
const SIGCHLD: c_int = 17;
const SIGCONT: c_int = 18;
const SIGSTOP: c_int = 19;
const FREE_START: Duration = Duration::from_secs(3);

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

unsafe extern "C" {
    fn kill(pid: c_int, sig: c_int) -> c_int;
    fn prctl(option: c_int, ...) -> c_int;
    fn poll(fds: *mut PollFd, n: c_ulong, timeout: c_int) -> c_int;
    fn sigemptyset(set: *mut c_void) -> c_int;
    fn sigaddset(set: *mut c_void, sig: c_int) -> c_int;
    fn pthread_sigmask(how: c_int, set: *const c_void, old: *mut c_void) -> c_int;
    fn signalfd(fd: c_int, mask: *const c_void, flags: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
}

/// The compositor's control socket, as panelstate finds it.
fn sock_path() -> String {
    std::env::var("CARBONIAN_SHELL_SOCK").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
        let dir = std::env::var("XDG_RUNTIME_DIR").ok().filter(|s| !s.is_empty());
        let dir = dir.unwrap_or_else(|| format!("/run/user/{}", std::fs::metadata("/proc/self").map_or(0, |m| {
            use std::os::unix::fs::MetadataExt;
            m.uid()
        })));
        format!("{dir}/carbonian-shell.sock")
    })
}

/// What is on screen: the `watch` connection when the shell has it, else one `state` question at a time.
struct Panels {
    watch: Option<UnixStream>,
    buf: Vec<u8>,
    last: String,
    retry_at: Instant,
}

impl Panels {
    fn ask(verb: &str) -> std::io::Result<(UnixStream, String, Vec<u8>)> {
        let mut s = UnixStream::connect(sock_path())?;
        s.set_read_timeout(Some(Duration::from_secs(1)))?;
        s.write_all(verb.as_bytes())?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 512];
        while !buf.contains(&b'\n') {
            let n = s.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let end = buf.iter().position(|&b| b == b'\n').unwrap_or(buf.len());
        let line = String::from_utf8_lossy(&buf[..end]).trim().to_string();
        let rest = buf.get(end + 1..).unwrap_or_default().to_vec();
        if line.starts_with("ok") { Ok((s, line, rest)) } else { Err(ErrorKind::InvalidData.into()) }
    }

    /// The watch socket's descriptor (connecting when there is none), or None: no watch, poll `state`.
    fn watch_fd(&mut self) -> Option<c_int> {
        if self.watch.is_none() && Instant::now() >= self.retry_at {
            match Self::ask("watch\n").and_then(|(s, line, rest)| s.set_nonblocking(true).map(|()| (s, line, rest))) {
                Ok((s, line, rest)) => (self.watch, self.last, self.buf) = (Some(s), line, rest),
                Err(_) => self.retry_at = Instant::now() + Duration::from_secs(30),
            }
        }
        self.watch.as_ref().map(AsRawFd::as_raw_fd)
    }

    /// Read what the watch socket has, without waiting, and keep the last whole line.
    fn drain(&mut self) {
        let Some(s) = self.watch.as_mut() else { return };
        let mut chunk = [0u8; 4096];
        loop {
            match s.read(&mut chunk) {
                Ok(0) => break self.lost(),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break self.lost(),
            }
        }
        if let Some(end) = self.buf.iter().rposition(|&b| b == b'\n') {
            let lines = String::from_utf8_lossy(&self.buf[..end]).into_owned();
            self.last = lines.rsplit('\n').next().unwrap_or_default().trim().to_string();
            self.buf.drain(..=end);
        }
    }

    fn lost(&mut self) {
        self.watch = None;
        self.retry_at = Instant::now() + Duration::from_secs(1); // not at once: a shell that closes at every connect would spin us
    }

    /// On screen, or shown by the VR home (`vr_PANEL=1`, carbonian-shell 0.24.76).
    fn shown(&mut self, panel: &str) -> bool {
        let (key, vr) = (format!("{panel}=1"), format!("vr_{panel}=1"));
        let has = |line: &str| line.split_whitespace().any(|w| w == key || w == vr);
        if self.watch_fd().is_some() {
            self.drain();
            if self.watch.is_some() {
                return has(&self.last);
            }
        }
        Self::ask("state\n").map_or(true, |(_, line, _)| has(&line))
    }
}

fn status_code(child: &mut Child) -> Option<i32> {
    let st = child.try_wait().ok()??;
    Some(st.code().unwrap_or_else(|| 128 + st.signal().unwrap_or(0)))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: pause-hidden PANEL COMMAND [ARGS...]");
        exit(2);
    }
    let panel = &args[1];
    // the signals come through a signalfd, so that one poll() waits for them, the command's end (SIGCHLD) and the panels;
    // the command unblocks them again before its exec
    let mut mask = [0u64; 16]; // glibc's sigset_t: 128 bytes
    let sfd = unsafe {
        sigemptyset(mask.as_mut_ptr().cast());
        for s in [SIGTERM, SIGHUP, SIGINT, SIGCHLD] {
            sigaddset(mask.as_mut_ptr().cast(), s);
        }
        pthread_sigmask(0, mask.as_ptr().cast(), std::ptr::null_mut()); // SIG_BLOCK
        let fd = signalfd(-1, mask.as_ptr().cast(), 0o2_000_000 | 0o4000); // SFD_CLOEXEC | SFD_NONBLOCK
        if fd < 0 {
            pthread_sigmask(1, mask.as_ptr().cast(), std::ptr::null_mut()); // SIG_UNBLOCK: a signal then ends this, and the command with it
        }
        fd
    };
    let mut cmd = Command::new(&args[2]);
    cmd.args(&args[3..]);
    unsafe {
        cmd.pre_exec(move || {
            pthread_sigmask(1, mask.as_ptr().cast(), std::ptr::null_mut()); // SIG_UNBLOCK: the command takes its signals itself
            prctl(1, SIGKILL as c_ulong); // PR_SET_PDEATHSIG: dies with this process
            Ok(())
        });
    }
    let mut child = cmd.spawn().unwrap_or_else(|e| {
        let why = e.to_string();
        eprintln!("pause-hidden: {}: {}", args[2], why.split(" (os error").next().unwrap_or(&why));
        exit(127);
    });
    let pid = child.id() as c_int;
    let start = Instant::now();
    let mut panels = Panels { watch: None, buf: Vec::new(), last: String::new(), retry_at: start };
    let mut stopped = false;
    loop {
        if let Some(code) = status_code(&mut child) {
            exit(code);
        }
        let shown = panels.shown(panel);
        if shown && stopped {
            unsafe { kill(pid, SIGCONT) };
            stopped = false;
        } else if !shown && !stopped && start.elapsed() > FREE_START {
            unsafe { kill(pid, SIGSTOP) };
            stopped = true;
        }
        let wfd = panels.watch_fd();
        // with watch, events wake us: no timer, but for the end of the free start (a hidden panel is stopped then)
        let timeout = match wfd {
            Some(_) if !shown && !stopped => (FREE_START.saturating_sub(start.elapsed()).as_millis() + 50) as c_int,
            Some(_) => -1,
            None => 1000,
        };
        let mut fds: Vec<PollFd> = [Some(sfd).filter(|&fd| fd >= 0), wfd]
            .into_iter()
            .flatten()
            .map(|fd| PollFd { fd, events: 1, revents: 0 }) // POLLIN
            .collect();
        // without a signalfd the command's end is not seen at once: look again within a second
        let timeout = if sfd < 0 && !(0..=1000).contains(&timeout) { 1000 } else { timeout };
        unsafe { poll(fds.as_mut_ptr(), fds.len() as c_ulong, timeout) };
        let mut info = [0u8; 128]; // struct signalfd_siginfo; ssi_signo comes first
        while unsafe { read(sfd, info.as_mut_ptr().cast(), info.len()) } == 128 {
            let sig = u32::from_ne_bytes([info[0], info[1], info[2], info[3]]) as c_int;
            if sig != SIGCHLD {
                if stopped {
                    unsafe { kill(pid, SIGCONT) }; // a stopped command would not see the signal
                }
                unsafe { kill(pid, sig) };
            }
        }
    }
}
