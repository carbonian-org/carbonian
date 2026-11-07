//! The screen: an editor with the program, a line of what is happening, a line of keys. `^E` runs the program (the
//! music changes at once, as in the browser), `^G` stops it, and the words that are sounding light up.

use crate::editor::Editor;
use crate::lang;
use crate::midi::Out;
use crate::play::{self, Shared};
use crate::sys;
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Tab,
    Ctrl(char),
    /// Ctrl+Enter, Alt+Enter, Ctrl+J: run.
    Run,
    /// Ctrl+. : stop.
    Hush,
    Esc,
}

/// Keys from the bytes one read gave. Besides the usual sequences, the ones a terminal that has the keyboard
/// protocol on (`CSI code ; modifiers u`, or `CSI 27 ; modifiers ; code ~`) sends for Ctrl+Enter and Ctrl+.
#[must_use]
pub fn keys(bytes: &[u8]) -> Vec<Key> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        let k = match c {
            '\x1b' => match it.peek() {
                Some('[') => {
                    it.next();
                    let mut seq = String::new();
                    while let Some(&d) = it.peek() {
                        it.next();
                        seq.push(d);
                        if d.is_ascii_alphabetic() || d == '~' {
                            break;
                        }
                    }
                    match csi(&seq) {
                        Some(k) => k,
                        None => continue,
                    }
                }
                Some('O') => {
                    it.next();
                    match it.next() {
                        Some('H') => Key::Home,
                        Some('F') => Key::End,
                        _ => continue,
                    }
                }
                Some('\r' | '\n') => {
                    it.next();
                    Key::Run
                }
                _ => Key::Esc,
            },
            '\r' => Key::Enter,
            '\n' => Key::Run,
            '\t' => Key::Tab,
            '\x7f' | '\x08' => Key::Backspace,
            c if (c as u32) < 0x20 => Key::Ctrl((c as u8 + b'a' - 1) as char),
            c => Key::Char(c),
        };
        out.push(k);
    }
    out
}

fn csi(seq: &str) -> Option<Key> {
    let body = &seq[..seq.len() - 1];
    let last = seq.chars().last()?;
    let nums: Vec<u32> = body.split(';').filter_map(|p| p.split(':').next()?.parse().ok()).collect();
    Some(match last {
        'A' => Key::Up,
        'B' => Key::Down,
        'C' => Key::Right,
        'D' => Key::Left,
        'H' => Key::Home,
        'F' => Key::End,
        '~' => match nums.as_slice() {
            [1 | 7] => Key::Home,
            [4 | 8] => Key::End,
            [3] => Key::Delete,
            [5] => Key::PageUp,
            [6] => Key::PageDown,
            // modifyOtherKeys: 27 ; modifiers ; code
            [27, m, code] => by_code(*code, *m)?,
            _ => return None,
        },
        'u' => match nums.as_slice() {
            [code] => by_code(*code, 1)?,
            [code, m, ..] => by_code(*code, *m)?,
            _ => return None,
        },
        _ => return None,
    })
}

fn by_code(code: u32, modifiers: u32) -> Option<Key> {
    let ctrl = modifiers.saturating_sub(1) & 4 != 0;
    let alt = modifiers.saturating_sub(1) & 2 != 0;
    match code {
        13 if ctrl || alt => Some(Key::Run),
        13 => Some(Key::Enter),
        46 if ctrl => Some(Key::Hush),
        9 => Some(Key::Tab),
        127 | 8 => Some(Key::Backspace),
        27 => Some(Key::Esc),
        c if ctrl => char::from_u32(c).map(Key::Ctrl),
        c => char::from_u32(c).map(Key::Char),
    }
}

const SAMPLE: &str = "// carbonian-strudel: ^E runs it, ^G stops it\nsetcps(0.5)\n\n$: s(\"bd [~ bd] sd [hh hh]*2\")\n";

pub struct Options {
    pub file: Option<PathBuf>,
    pub dest: Option<String>,
    pub drums: Option<String>,
}

enum Ev {
    Keys(Vec<Key>),
    Closed,
    /// An evaluation whose instruments came up (or did not): the program to swap in.
    Ready(Box<Result<(lang::Program, Vec<String>), String>>),
}

struct App {
    ed: Editor,
    shared: Arc<Mutex<Shared>>,
    file: PathBuf,
    dest: String,
    message: String,
    is_error: bool,
    top: usize,
    left: usize,
    quit_armed: bool,
    tx: mpsc::Sender<Ev>,
    /// An evaluation is bringing instruments up in the background; the music goes on meanwhile.
    busy: bool,
}

fn default_file() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"), PathBuf::from);
    base.join("carbonian/strudel/scratch.str")
}

/// Runs the screen until the user quits.
///
/// # Errors
/// Not a terminal.
pub fn run(opts: Options) -> Result<(), String> {
    let file = opts.file.unwrap_or_else(default_file);
    let text = std::fs::read_to_string(&file).unwrap_or_else(|_| SAMPLE.to_owned());
    let shared = Arc::new(Mutex::new(Shared::new()));
    let mut message = String::new();
    let mut is_error = false;
    let dest = opts.dest.clone().unwrap_or_default();
    // the player: its own thread, and its own MIDI port (the screen works without one, mute)
    match Out::open(opts.dest.as_deref(), opts.drums.as_deref()) {
        Ok(out) => {
            let s = shared.clone();
            std::thread::spawn(move || play::run(&s, &out));
        }
        Err(e) => {
            message = e;
            is_error = true;
        }
    }
    let raw = sys::raw_mode(0).map_err(|e| format!("not a terminal: {e}"))?;
    let mut stdout = io::stdout();
    // the alternate screen, and the keyboard protocol that tells Ctrl+Enter from Enter (ignored where unknown)
    let _ = stdout.write_all(b"\x1b[?1049h\x1b[>1u");
    let _screen = Leave;
    let (tx, rx) = mpsc::channel();
    let mut app = App { ed: Editor::new(&text), shared, file, dest, message, is_error, top: 0, left: 0, quit_armed: false, tx: tx.clone(), busy: false };
    std::thread::spawn(move || {
        let mut stdin = io::stdin();
        let mut buf = [0u8; 256];
        loop {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => {
                    let _ = tx.send(Ev::Closed);
                    return;
                }
                Ok(n) => {
                    if tx.send(Ev::Keys(keys(&buf[..n]))).is_err() {
                        return;
                    }
                }
            }
        }
    });
    let mut size = (0, 0);
    let mut dirty = true;
    loop {
        let now = sys::term_size(1).unwrap_or((80, 24));
        if now != size {
            size = now;
            dirty = true;
        }
        if dirty {
            let _ = stdout.write_all(app.draw(size.0, size.1).as_bytes());
            let _ = stdout.flush();
        }
        // lit words need a frame now and then while it plays; at rest there is a slow check for a resize
        let playing = app.shared.lock().is_ok_and(|s| s.playing);
        let wait = if playing { Duration::from_millis(60) } else { Duration::from_millis(500) };
        dirty = playing;
        match rx.recv_timeout(wait) {
            Ok(Ev::Keys(ks)) => {
                dirty = true;
                for k in ks {
                    if app.key(&k, size.1) {
                        if let Ok(mut s) = app.shared.lock() {
                            s.quit = true;
                        }
                        crate::rig::shutdown();
                        drop(raw);
                        return Ok(());
                    }
                }
            }
            Ok(Ev::Ready(r)) => {
                dirty = true;
                app.ready(*r);
            }
            Ok(Ev::Closed) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    if let Ok(mut s) = app.shared.lock() {
        s.quit = true;
    }
    crate::rig::shutdown();
    Ok(())
}

/// Leaves the alternate screen (and shows the cursor) when dropped, early return or not.
struct Leave;

impl Drop for Leave {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = out.write_all(b"\x1b[<u\x1b[?25h\x1b[?1049l");
        let _ = out.flush();
    }
}

impl App {
    fn say(&mut self, text: impl Into<String>, error: bool) {
        self.message = text.into();
        self.is_error = error;
    }

    /// Runs the program. What it says is checked at once (a mistake shows now and the music goes on as it was);
    /// the instruments it names are brought up in the background, and the new music takes over when they are there.
    fn evaluate(&mut self) {
        if self.busy {
            self.say("still bringing the instruments up: run again in a moment", true);
            return;
        }
        let program = match lang::run(&self.ed.text()) {
            Ok(p) => p,
            Err(e) => {
                self.say(e, true);
                return;
            }
        };
        if program.instruments.is_empty() {
            self.ready(Ok((program, Vec::new())));
            return;
        }
        self.busy = true;
        self.say("starting the instruments…", false);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = crate::rig::launch(&program.instruments).map(|said| (program, said));
            let _ = tx.send(Ev::Ready(Box::new(r)));
        });
    }

    /// The program takes over the music.
    fn ready(&mut self, r: Result<(lang::Program, Vec<String>), String>) {
        self.busy = false;
        match r {
            Ok((p, said)) => {
                if let Ok(mut s) = self.shared.lock() {
                    s.instruments = p.instruments;
                    s.generation += 1;
                    s.pattern = p.pattern;
                    if let Some(c) = p.cps {
                        s.cps = c;
                    }
                    s.playing = true;
                    s.error = None;
                }
                self.say(if said.is_empty() { "running".to_owned() } else { format!("running · {}", said.join(", ")) }, false);
            }
            Err(e) => self.say(e, true),
        }
    }

    fn save(&mut self) {
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match std::fs::write(&self.file, self.ed.text()) {
            Ok(()) => {
                self.ed.dirty = false;
                self.say(format!("saved {}", self.file.display()), false);
            }
            Err(e) => self.say(format!("{}: {e}", self.file.display()), true),
        }
    }

    /// Handles a key; true to quit.
    fn key(&mut self, k: &Key, rows: usize) -> bool {
        if *k != Key::Ctrl('q') {
            self.quit_armed = false;
        }
        let page = rows.saturating_sub(4).max(1);
        match k {
            Key::Ctrl('q') => {
                if self.ed.dirty && !self.quit_armed {
                    self.quit_armed = true;
                    self.say("unsaved changes: ^Q again quits, ^S saves", true);
                } else {
                    return true;
                }
            }
            Key::Run | Key::Ctrl('e') => self.evaluate(),
            Key::Hush | Key::Ctrl('g') => {
                let playing = self.shared.lock().ok().map(|mut s| {
                    s.playing = !s.playing;
                    s.playing
                });
                if let Some(p) = playing {
                    if !p && let Ok(mut s) = self.shared.lock() {
                        s.panic = true;
                    }
                    self.say(if p { "running" } else { "stopped" }, false);
                }
            }
            Key::Ctrl('s') => self.save(),
            Key::Ctrl('z') => self.ed.undo(),
            Key::Char(c) => self.ed.insert(*c),
            Key::Tab => {
                self.ed.insert(' ');
                self.ed.insert(' ');
            }
            Key::Enter => self.ed.newline(),
            Key::Backspace => self.ed.backspace(),
            Key::Delete => self.ed.delete(),
            Key::Left => self.ed.left(),
            Key::Right => self.ed.right(),
            Key::Up => self.ed.up(1),
            Key::Down => self.ed.down(1),
            Key::Home => self.ed.home(),
            Key::End => self.ed.end(),
            Key::PageUp => self.ed.up(page),
            Key::PageDown => self.ed.down(page),
            Key::Esc | Key::Ctrl(_) => {}
        }
        false
    }

    /// The byte ranges of the words sounding now.
    fn lit(&self) -> Vec<(usize, usize)> {
        let now = Instant::now();
        let Ok(s) = self.shared.lock() else { return Vec::new() };
        s.lit
            .iter()
            .filter(|(at, _)| *at <= now && now < *at + Duration::from_millis(180))
            .flat_map(|(_, locs)| locs.iter().copied())
            .collect()
    }

    fn draw(&mut self, cols: usize, rows: usize) -> String {
        let body = rows.saturating_sub(3).max(1);
        let gutter = 4;
        let width = cols.saturating_sub(gutter + 1).max(1);
        if self.ed.row < self.top {
            self.top = self.ed.row;
        } else if self.ed.row >= self.top + body {
            self.top = self.ed.row + 1 - body;
        }
        if self.ed.col < self.left {
            self.left = self.ed.col;
        } else if self.ed.col >= self.left + width {
            self.left = self.ed.col + 1 - width;
        }
        let lit = self.lit();
        let (playing, cps) = self.shared.lock().map_or((false, 0.0), |s| (s.playing, s.cps));
        let mut f = String::from("\x1b[?25l\x1b[H");
        let state = if playing { "\x1b[32m▶ playing\x1b[0m\x1b[7m" } else { "■ stopped" };
        let dest = if self.dest.is_empty() { "no MIDI destination (aconnect to carbonian-strudel:out)".to_owned() } else { format!("→ {}", self.dest) };
        let title = format!(" carbonian-strudel · {}{} · {state} {cps:.2} cps · {dest}", self.file.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()), if self.ed.dirty { " +" } else { "" });
        let _ = write!(f, "\x1b[7m{}\x1b[K\x1b[0m\r\n", clip(&title, cols));
        for r in 0..body {
            let row = self.top + r;
            if let Some(line) = self.ed.lines.get(row) {
                let base = self.ed.offset(row, 0);
                let _ = write!(f, "\x1b[2m{:>3} \x1b[0m", row + 1);
                f.push_str(&paint(line, base, self.left, width, &lit));
            }
            f.push_str("\x1b[K\r\n");
        }
        let (msg_style, msg) = if self.is_error { ("\x1b[31m", &self.message) } else { ("\x1b[36m", &self.message) };
        let _ = write!(f, "{msg_style}{}\x1b[K\x1b[0m\r\n", clip(&format!(" {msg}"), cols));
        let _ = write!(f, "\x1b[2m{}\x1b[K\x1b[0m", clip(" ^E run  ^G stop/go  ^S save  ^Z undo  ^Q quit   (Ctrl+Enter runs, Ctrl+. stops where the terminal sends them)", cols));
        let _ = write!(f, "\x1b[{};{}H\x1b[?25h", self.ed.row - self.top + 2, self.ed.col - self.left + gutter + 1);
        f
    }
}

fn clip(s: &str, w: usize) -> String {
    s.chars().take(w).collect()
}

/// One line coloured: strings green, numbers yellow, comments dim, methods cyan; the words sounding now bold on
/// reverse. `left` columns are cut off, `width` shown.
fn paint(line: &str, base: usize, left: usize, width: usize, lit: &[(usize, usize)]) -> String {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let comment_from = line.find("//").unwrap_or(usize::MAX);
    let mut out = String::new();
    let mut quote: Option<char> = None;
    let mut cur = String::new();
    for (i, &(b, c)) in chars.iter().enumerate() {
        let style = if b >= comment_from {
            "\x1b[2m"
        } else if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            "\x1b[32m"
        } else if matches!(c, '"' | '\'' | '`') {
            quote = Some(c);
            "\x1b[32m"
        } else if c.is_ascii_digit() {
            "\x1b[33m"
        } else if is_method(&chars, i) {
            "\x1b[36m"
        } else {
            ""
        };
        let on = lit.iter().any(|&(s, e)| base + b >= s && base + b < e);
        if i < left || i >= left + width {
            continue;
        }
        let want = format!("{style}{}", if on { "\x1b[1;7m" } else { "" });
        if want != cur {
            out.push_str("\x1b[0m");
            out.push_str(&want);
            cur = want;
        }
        out.push(c);
    }
    out.push_str("\x1b[0m");
    out
}

/// A name after a dot and before an opening parenthesis: `.fast(`.
fn is_method(chars: &[(usize, char)], i: usize) -> bool {
    if !chars[i].1.is_ascii_alphanumeric() {
        return false;
    }
    let mut start = i;
    while start > 0 && (chars[start - 1].1.is_ascii_alphanumeric() || chars[start - 1].1 == '_') {
        start -= 1;
    }
    let mut end = i;
    while end + 1 < chars.len() && (chars[end + 1].1.is_ascii_alphanumeric() || chars[end + 1].1 == '_') {
        end += 1;
    }
    start > 0 && chars[start - 1].1 == '.' && chars.get(end + 1).is_some_and(|c| c.1 == '(')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_and_arrow_keys() {
        assert_eq!(keys(b"a\r\x7f"), [Key::Char('a'), Key::Enter, Key::Backspace]);
        assert_eq!(keys(b"\x1b[A\x1b[3~\x1b[H"), [Key::Up, Key::Delete, Key::Home]);
        assert_eq!(keys(b"\x05\x07"), [Key::Ctrl('e'), Key::Ctrl('g')]);
    }

    #[test]
    fn run_and_stop_keys() {
        assert_eq!(keys(b"\n"), [Key::Run]);
        assert_eq!(keys(b"\x1b\r"), [Key::Run]);
        assert_eq!(keys(b"\x1b[13;5u"), [Key::Run]);
        assert_eq!(keys(b"\x1b[46;5u"), [Key::Hush]);
        assert_eq!(keys(b"\x1b[27;5;13~"), [Key::Run]);
        assert_eq!(keys(b"\x1b"), [Key::Esc]);
        assert_eq!(keys("é".as_bytes()), [Key::Char('é')]);
    }

    #[test]
    fn lit_words_are_reverse_video() {
        let s = paint("s(\"bd sd\")", 100, 0, 40, &[(103, 105)]);
        assert!(s.contains("\x1b[1;7m"));
    }

    #[test]
    fn methods_are_found() {
        let chars: Vec<(usize, char)> = "a.fast(2)".char_indices().collect();
        assert!(is_method(&chars, 3));
        assert!(!is_method(&chars, 0));
    }
}
