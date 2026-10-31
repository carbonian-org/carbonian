//! What Enter (or Tab) does with the query and the selected line, and doing it: a new pane in the space
//! on screen (tmux split-window, through `carbonian-dgpu auto`), a web search in the browser, a sum's
//! answer to the clipboard (qalc, wl-copy), and the compositor's control socket.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Duration;

/// What a choice comes to.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// A shell line, in a new pane.
    Run(String),
    /// Text to the clipboard (a sum's answer).
    Copy(String),
    /// Nothing (an empty query).
    Nothing,
}

/// A query that names a file: `/...` or `~/...`, ~ made $HOME.
#[must_use]
pub fn as_path(query: &str, home: &str) -> Option<PathBuf> {
    let q = query.trim();
    if q.starts_with('/') {
        Some(PathBuf::from(q))
    } else {
        q.strip_prefix("~/")
            .map(|rest| PathBuf::from(home).join(rest))
    }
}

/// What a path does on Enter: an executable file runs, any other file or a directory opens
/// (xdg-open); None when there is nothing there.
#[must_use]
pub fn path_action(p: &std::path::Path) -> Option<(&'static str, String)> {
    use std::os::unix::fs::PermissionsExt;
    let m = std::fs::metadata(p).ok()?;
    let quoted = shell_quote(&p.to_string_lossy());
    if m.is_file() && m.permissions().mode() & 0o111 != 0 {
        Some(("run", quoted))
    } else {
        Some(("open", format!("xdg-open {quoted}")))
    }
}

/// The text a sum is in: the query, or what follows its `=`; None when it cannot be one (empty, a
/// `?` search, a `>` command, no digit).
#[must_use]
pub fn sum_text(query: &str) -> Option<&str> {
    let q = query.strip_prefix('=').unwrap_or(query);
    if q.is_empty()
        || q.starts_with('?')
        || q.starts_with('>')
        || !q.bytes().any(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(q)
}

/// Decides what Enter (`tab` false) or Tab does, as carbonian-launch did:
/// `?words` searches the web, `>line` runs the line, `=sum` copies its answer; otherwise the selected
/// app or command starts; with nothing selected, or with Tab, the query's answer is copied when it is a
/// sum, else the query is searched on the web. A query that names a file (`/...`, `~/...`) runs it, or
/// opens it, when it is there. `answer` gives a sum's answer (qalc).
pub fn decide(
    query: &str,
    selected: Option<&str>,
    tab: bool,
    home: &str,
    search: &str,
    answer: &mut dyn FnMut(&str) -> Option<String>,
) -> Action {
    if let Some(words) = query.strip_prefix('?') {
        return Action::Run(format!(
            "xdg-open {}",
            shell_quote(&search_url(search, words))
        ));
    }
    if let Some(line) = query.strip_prefix('>') {
        return if line.trim().is_empty() {
            Action::Nothing
        } else {
            Action::Run(line.to_string())
        };
    }
    if let Some(sum) = query.strip_prefix('=') {
        return answer(sum).map_or(Action::Nothing, Action::Copy);
    }
    if let Some(p) = as_path(query, home)
        && let Some((_, line)) = path_action(&p)
    {
        return Action::Run(line);
    }
    match selected {
        Some(run) if !tab => Action::Run(run.to_string()),
        _ => {
            if let Some(a) = sum_text(query).and_then(&mut *answer) {
                Action::Copy(a)
            } else if query.trim().is_empty() {
                Action::Nothing
            } else {
                Action::Run(format!(
                    "xdg-open {}",
                    shell_quote(&search_url(search, query))
                ))
            }
        }
    }
}

/// The search engine's URL for some words: spaces as `+`, the rest of what a URL cannot carry as %XX.
#[must_use]
pub fn search_url(base: &str, words: &str) -> String {
    let mut u = String::from(base);
    for b in words.trim().bytes() {
        match b {
            b' ' => u.push('+'),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                u.push(b as char);
            }
            _ => {
                let _ = write!(u, "%{b:02X}");
            }
        }
    }
    u
}

/// A word for sh: in single quotes, each ' as '\''.
#[must_use]
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Starts a shell line in a new pane of the space on screen (session `carbonian`, its current window),
/// beside the active pane when it is wide (cells are about twice as tall as wide), else below; through
/// `carbonian-dgpu auto`, so the GPU tile decides whether it runs on the dedicated GPU.
pub fn launch(line: &str) {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    let out = Command::new("tmux")
        .args([
            "display",
            "-p",
            "-t",
            "carbonian:",
            "#{session_name}:#{window_index} #{e|>:#{pane_width},#{e|*:#{pane_height},2}}",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let text = out
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let (space, wide) = match text.split_once(' ') {
        Some((s, w)) if !s.is_empty() => (s.to_string(), w == "1"),
        _ => ("carbonian:".to_string(), false),
    };
    let cmd = format!("carbonian-dgpu auto {}", shell_quote(line));
    let _ = Command::new("tmux")
        .args([
            "split-window",
            if wide { "-h" } else { "-v" },
            "-t",
            &space,
            "-c",
            &home,
            &cmd,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Text to the clipboard (wl-copy keeps serving it after it returns).
pub fn copy(text: &str) {
    if let Ok(mut c) = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(text.as_bytes());
        }
        let _ = c.wait();
    }
}

/// qalc's answer to a sum, running in the background while the query is typed.
#[derive(Debug)]
pub struct Calc {
    child: Child,
    out: ChildStdout,
    buf: Vec<u8>,
    /// The sum asked.
    pub sum: String,
}

impl Calc {
    /// Starts qalc on a sum; None when it is not installed.
    #[must_use]
    pub fn start(sum: &str) -> Option<Calc> {
        let mut child = Command::new("qalc")
            .arg("-t")
            .arg(sum)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let out = child.stdout.take()?;
        Some(Calc {
            child,
            out,
            buf: Vec::new(),
            sum: sum.to_string(),
        })
    }

    #[must_use]
    pub fn fd(&self) -> i32 {
        use std::os::fd::AsRawFd;
        self.out.as_raw_fd()
    }

    /// Reads what qalc wrote (one read: poll said there is something). Some(answer) once it is done:
    /// Some(None) when it is no answer.
    #[allow(clippy::option_option)]
    pub fn read(&mut self) -> Option<Option<String>> {
        let mut b = [0u8; 4096];
        match self.out.read(&mut b) {
            Ok(n) if n > 0 => {
                self.buf.extend_from_slice(&b[..n]);
                None
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => None,
            _ => {
                let _ = self.child.wait();
                Some(answer_of(&self.sum, &String::from_utf8_lossy(&self.buf)))
            }
        }
    }

    /// Waits for the answer (Enter came before it): up to `limit`.
    pub fn finish(mut self, limit: Duration) -> Option<String> {
        let start = std::time::Instant::now();
        loop {
            let mut fds = [crate::sys::PollFd {
                fd: self.fd(),
                events: crate::sys::POLLIN,
                revents: 0,
            }];
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                return None;
            }
            let _ = crate::sys::wait(
                &mut fds,
                i32::try_from(left.as_millis()).unwrap_or(i32::MAX),
            );
            if fds[0].revents != 0
                && let Some(a) = self.read()
            {
                return a;
            }
        }
    }
}

impl Drop for Calc {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// qalc's output made an answer: its last line, unless it is empty, an error or the sum itself.
#[must_use]
pub fn answer_of(sum: &str, out: &str) -> Option<String> {
    let last = out.lines().rev().find(|l| !l.trim().is_empty())?.trim();
    (!last.contains("error") && !last.contains("Error") && last != sum.trim())
        .then(|| last.to_string())
}

/// The compositor's control socket (`$CARBONIAN_SHELL_SOCK`, else `$XDG_RUNTIME_DIR/carbonian-shell.sock`).
#[must_use]
pub fn socket_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("CARBONIAN_SHELL_SOCK").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|p| !p.is_empty())
        .map(|d| PathBuf::from(d).join("carbonian-shell.sock"))
}

/// One request to the compositor (`launcher close`), its one-line answer.
pub fn ctl(request: &str) -> Option<String> {
    let mut s = UnixStream::connect(socket_path()?).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    s.write_all(format!("{request}\n").as_bytes()).ok()?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).ok()?;
    Some(line.trim().to_string())
}

/// The `watch` connection: a state line now and at each change, nothing in between.
#[derive(Debug)]
pub struct Watch {
    pub stream: UnixStream,
    buf: Vec<u8>,
}

impl Watch {
    /// Connects and reads the first line (it comes at once). None: no compositor, or one without
    /// `watch` (older than 0.24.64).
    #[must_use]
    pub fn connect() -> Option<(Watch, String)> {
        let mut s = UnixStream::connect(socket_path()?).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        s.write_all(b"watch\n").ok()?;
        let mut w = Watch {
            stream: s,
            buf: Vec::new(),
        };
        loop {
            if let Some(line) = w.take_line() {
                if !line.starts_with("ok") {
                    return None;
                }
                w.stream.set_nonblocking(true).ok()?;
                return Some((w, line));
            }
            let mut b = [0u8; 512];
            match w.stream.read(&mut b) {
                Ok(n) if n > 0 => w.buf.extend_from_slice(&b[..n]),
                _ => return None,
            }
        }
    }

    fn take_line(&mut self) -> Option<String> {
        let nl = self.buf.iter().position(|&b| b == b'\n')?;
        let line: Vec<u8> = self.buf.drain(..=nl).collect();
        Some(String::from_utf8_lossy(&line).trim().to_string())
    }

    /// Reads what came; Ok(the last whole line, if any), Err when the compositor closed it.
    ///
    /// # Errors
    /// The connection ended.
    pub fn read(&mut self) -> Result<Option<String>, ()> {
        let mut last = None;
        let mut b = [0u8; 1024];
        loop {
            match self.stream.read(&mut b) {
                Ok(0) => return Err(()),
                Ok(n) => self.buf.extend_from_slice(&b[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return Err(()),
            }
        }
        while let Some(l) = self.take_line() {
            last = Some(l);
        }
        Ok(last)
    }
}

/// Whether a state line says the launcher is open (the login screen has none).
#[must_use]
pub fn launcher_open(state: &str) -> bool {
    state.starts_with("ok session") && state.split_whitespace().any(|w| w == "launcher=1")
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "https://duckduckgo.com/?q=";

    fn no_sum(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn sums() {
        assert_eq!(sum_text("2+2"), Some("2+2"));
        assert_eq!(sum_text("=20% of 80"), Some("20% of 80"));
        assert_eq!(sum_text("htop"), None);
        assert_eq!(sum_text("?1 usd in brl"), None);
        assert_eq!(sum_text(">sleep 1"), None);
        assert_eq!(answer_of("2+2", "4\n"), Some("4".into()));
        assert_eq!(answer_of("x2", "x2\n"), None);
        assert_eq!(answer_of("2+", "error: Expected operand\n"), None);
        assert_eq!(answer_of("1", ""), None);
        assert!(launcher_open(
            "ok session drawer=0 widgets=0 quick=0 launcher=1 overview=0 hotspot=0 monitor=0"
        ));
        assert!(!launcher_open(
            "ok session drawer=0 widgets=0 quick=0 launcher=0 overview=0 hotspot=0 monitor=0"
        ));
        assert!(!launcher_open("ok login drawer=0 launcher=1"));
    }

    #[test]
    fn choices() {
        let mut four = |s: &str| (s == "2+2").then(|| "4".to_string());
        // the selected line starts
        assert_eq!(
            decide("fire", Some("firefox-esr"), false, "/h", S, &mut no_sum),
            Action::Run("firefox-esr".into())
        );
        // Tab: the query as typed: its answer, or a web search
        assert_eq!(
            decide("2+2", Some("x"), true, "/h", S, &mut four),
            Action::Copy("4".into())
        );
        assert_eq!(
            decide("rust book", Some("x"), true, "/h", S, &mut no_sum),
            Action::Run(format!("xdg-open '{S}rust+book'"))
        );
        // nothing selected: the same
        assert_eq!(
            decide("2+2", None, false, "/h", S, &mut four),
            Action::Copy("4".into())
        );
        assert_eq!(
            decide("c++ & go", None, false, "/h", S, &mut no_sum),
            Action::Run(format!("xdg-open '{S}c%2B%2B+%26+go'"))
        );
        assert_eq!(
            decide("", None, false, "/h", S, &mut no_sum),
            Action::Nothing
        );
        // the prefixes
        assert_eq!(
            decide("?it's", Some("x"), false, "/h", S, &mut no_sum),
            Action::Run(format!("xdg-open '{S}it%27s'"))
        );
        assert_eq!(
            decide(">echo 'a b'", Some("x"), false, "/h", S, &mut no_sum),
            Action::Run("echo 'a b'".into())
        );
        assert_eq!(
            decide(">", Some("x"), false, "/h", S, &mut no_sum),
            Action::Nothing
        );
        assert_eq!(
            decide("=2+2", Some("x"), false, "/h", S, &mut four),
            Action::Copy("4".into())
        );
        assert_eq!(
            decide("=2+", Some("x"), false, "/h", S, &mut four),
            Action::Nothing
        );
    }

    #[test]
    fn paths() {
        assert_eq!(
            as_path("/usr/bin/env", "/h"),
            Some(PathBuf::from("/usr/bin/env"))
        );
        assert_eq!(
            as_path("~/bin/x", "/home/u"),
            Some(PathBuf::from("/home/u/bin/x"))
        );
        assert_eq!(as_path("bin/x", "/h"), None);
        assert_eq!(as_path("~", "/h"), None);
        // an executable runs, a directory or other file opens, nothing there is a web search
        assert_eq!(
            decide("/bin/sh", Some("x"), false, "/h", S, &mut no_sum),
            Action::Run("'/bin/sh'".into())
        );
        assert_eq!(
            decide("/etc", Some("x"), false, "/h", S, &mut no_sum),
            Action::Run("xdg-open '/etc'".into())
        );
        assert_eq!(
            decide("/no/such/file", None, false, "/h", S, &mut no_sum),
            Action::Run(format!("xdg-open '{S}%2Fno%2Fsuch%2Ffile'"))
        );
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
    }
}
