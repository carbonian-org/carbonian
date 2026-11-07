//! The screen: an editor with the program, a line of what is happening, a line of keys. `^E` runs the program (the
//! music changes at once, as in the browser), `^G` stops it, and the words that are sounding light up.

use crate::editor::Editor;
use crate::lang;
use crate::midi::Out;
use crate::play::{self, Shared};
use crate::sys;
use crate::viz::{self, Scope};
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Where a movement goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    WordLeft,
    WordRight,
    DocStart,
    DocEnd,
    PageUp,
    PageDown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Backspace,
    Delete,
    Tab,
    Ctrl(char),
    /// A movement, with the selection following it (Shift).
    Nav(Move, bool),
    DeleteWordBack,
    DeleteWordForward,
    /// Alt+Up and Alt+Down: the line (or the lines selected) one place up or down.
    MoveLines(bool),
    /// Ctrl+/ or Alt+/: comment or uncomment.
    Comment,
    /// Text pasted through the terminal (bracketed paste): kept as it comes, not typed.
    Paste(String),
    /// Ctrl+Enter, Alt+Enter, Ctrl+J: run.
    Run,
    /// Ctrl+. : stop.
    Hush,
    Esc,
}

const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";

/// Keys from the bytes one read gave. Besides the usual sequences: arrows with modifiers (`CSI 1 ; 5 D`), Alt+letter
/// (`ESC b`), pasted text between the markers of the bracketed paste, and what a terminal with the keyboard protocol on
/// sends (`CSI code ; modifiers u`, or `CSI 27 ; modifiers ; code ~`) for Ctrl+Enter, Ctrl+. and Ctrl+/.
#[must_use]
pub fn keys(bytes: &[u8]) -> Vec<Key> {
    let text = String::from_utf8_lossy(bytes).into_owned();
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        let k = match c {
            '\x1b' => match chars.get(i) {
                Some('[') => {
                    // the paste first: everything up to its end marker is text
                    let start: Vec<char> = PASTE_START.chars().collect();
                    let end: Vec<char> = PASTE_END.chars().collect();
                    let here = i - 1;
                    if chars[here..].starts_with(&start) {
                        let from = here + start.len();
                        let stop = (from..=chars.len()).find(|&p| chars[p..].starts_with(&end)).unwrap_or(chars.len());
                        out.push(Key::Paste(chars[from..stop].iter().collect()));
                        i = (stop + end.len()).min(chars.len());
                        continue;
                    }
                    i += 1;
                    let mut seq = String::new();
                    while i < chars.len() {
                        let d = chars[i];
                        i += 1;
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
                    i += 1;
                    match chars.get(i) {
                        Some('H') => {
                            i += 1;
                            Key::Nav(Move::Home, false)
                        }
                        Some('F') => {
                            i += 1;
                            Key::Nav(Move::End, false)
                        }
                        _ => continue,
                    }
                }
                Some('\r' | '\n') => {
                    i += 1;
                    Key::Run
                }
                // Alt+letter: b and f move by words, d deletes one, / comments; Alt+Backspace deletes a word back
                Some('b') => {
                    i += 1;
                    Key::Nav(Move::WordLeft, false)
                }
                Some('f') => {
                    i += 1;
                    Key::Nav(Move::WordRight, false)
                }
                Some('d') => {
                    i += 1;
                    Key::DeleteWordForward
                }
                Some('/') => {
                    i += 1;
                    Key::Comment
                }
                Some('\x7f') => {
                    i += 1;
                    Key::DeleteWordBack
                }
                _ => Key::Esc,
            },
            '\r' => Key::Enter,
            '\n' => Key::Run,
            '\t' => Key::Tab,
            '\x7f' => Key::Backspace,
            // Ctrl+Backspace (and Ctrl+H) arrive as 0x08; Ctrl+/ arrives as 0x1f
            '\x08' => Key::DeleteWordBack,
            '\x1f' => Key::Comment,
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
    // the modifiers of an arrow or a Home: `1;5` is Ctrl, `1;2` Shift, `1;3` Alt
    let mods = nums.get(1).copied().unwrap_or(1).saturating_sub(1);
    let (shift, alt, ctrl) = (mods & 1 != 0, mods & 2 != 0, mods & 4 != 0);
    Some(match last {
        'A' if alt && !shift => Key::MoveLines(true),
        'B' if alt && !shift => Key::MoveLines(false),
        'A' => Key::Nav(Move::Up, shift),
        'B' => Key::Nav(Move::Down, shift),
        'C' => Key::Nav(if ctrl || alt { Move::WordRight } else { Move::Right }, shift),
        'D' => Key::Nav(if ctrl || alt { Move::WordLeft } else { Move::Left }, shift),
        'H' => Key::Nav(if ctrl { Move::DocStart } else { Move::Home }, shift),
        'F' => Key::Nav(if ctrl { Move::DocEnd } else { Move::End }, shift),
        '~' => match nums.as_slice() {
            [1 | 7, ..] => Key::Nav(if ctrl { Move::DocStart } else { Move::Home }, shift),
            [4 | 8, ..] => Key::Nav(if ctrl { Move::DocEnd } else { Move::End }, shift),
            [3, ..] if ctrl || alt => Key::DeleteWordForward,
            [3, ..] => Key::Delete,
            [5, ..] => Key::Nav(Move::PageUp, shift),
            [6, ..] => Key::Nav(Move::PageDown, shift),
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
        47 if ctrl || alt => Some(Key::Comment),
        9 => Some(Key::Tab),
        127 | 8 if ctrl || alt => Some(Key::DeleteWordBack),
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

#[allow(clippy::struct_excessive_bools)] // the state of the screen: what is on, what is armed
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
    /// What was copied or cut (the system clipboard has it too, through wl-copy, when there is one).
    clip: String,
    /// The piano roll under the editor (`^P`), and the scope (`^O`, a recording of the output that exists only while it is on).
    roll: bool,
    scope: Option<Scope>,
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
    // the screen is kept apart: whatever a loaded plugin prints goes nowhere
    let mut stdout = sys::take_screen().map_err(|e| format!("screen: {e}"))?;
    let screen_fd = std::os::fd::AsRawFd::as_raw_fd(&stdout);
    // the alternate screen, and the keyboard protocol that tells Ctrl+Enter from Enter (ignored where unknown)
    let _ = stdout.write_all(b"\x1b[?1049h\x1b[>1u\x1b[?2004h");
    let _screen = Leave(stdout.try_clone().map_err(|e| e.to_string())?);
    let (tx, rx) = mpsc::channel();
    let mut app = App { ed: Editor::new(&text), shared, file, dest, message, is_error, top: 0, left: 0, quit_armed: false, clip: String::new(), roll: false, scope: None, tx: tx.clone(), busy: false };
    std::thread::spawn(move || {
        let mut stdin = io::stdin();
        let mut buf = [0u8; 4096];
        // what has come and is not parsed yet: a paste that is still arriving waits for its end marker
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => {
                    let _ = tx.send(Ev::Closed);
                    return;
                }
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    let has = |m: &str| pending.windows(m.len()).any(|w| w == m.as_bytes());
                    if has(PASTE_START) && !has(PASTE_END) {
                        continue;
                    }
                    if tx.send(Ev::Keys(keys(&std::mem::take(&mut pending)))).is_err() {
                        return;
                    }
                }
            }
        }
    });
    let mut size = (0, 0);
    let mut dirty = true;
    loop {
        let now = sys::term_size(screen_fd).unwrap_or((80, 24));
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
        let animated = playing || app.scope.is_some();
        let wait = if animated { Duration::from_millis(60) } else { Duration::from_millis(500) };
        dirty = animated;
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
struct Leave(std::fs::File);

impl Drop for Leave {
    fn drop(&mut self) {
        let out = &mut self.0;
        let _ = out.write_all(b"\x1b[?2004l\x1b[<u\x1b[?25h\x1b[?1049l");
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
        if program.instruments.is_empty() && program.claps.is_empty() {
            self.ready(Ok((program, Vec::new())));
            return;
        }
        self.busy = true;
        self.say("starting the instruments…", false);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = crate::rig::launch(&program.instruments).and_then(|mut said| {
                said.extend(crate::clap::launch(&program.claps)?);
                Ok((program, said))
            });
            let _ = tx.send(Ev::Ready(Box::new(r)));
        });
    }

    /// The program takes over the music.
    fn ready(&mut self, r: Result<(lang::Program, Vec<String>), String>) {
        self.busy = false;
        let text = self.ed.text();
        if text.contains(".pianoroll(") {
            self.roll = true;
        }
        if text.contains(".scope(") && self.scope.is_none() {
            self.scope = Scope::start();
        }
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
            Key::Ctrl('p') => self.roll = !self.roll,
            Key::Ctrl('o') => {
                if self.scope.take().is_none() {
                    self.scope = Scope::start();
                    if self.scope.is_none() {
                        self.say("no scope: pw-record is needed", true);
                    }
                }
            }
            Key::Ctrl('s') => self.save(),
            Key::Ctrl('z') => self.ed.undo(),
            Key::Ctrl('a') => self.ed.select_all(),
            Key::Ctrl('c') => self.copy(false),
            Key::Ctrl('x') => self.copy(true),
            Key::Ctrl('v') => self.paste(),
            Key::Ctrl('k') => self.ed.kill_line(),
            Key::Ctrl('d') => self.ed.duplicate_line(),
            Key::Paste(text) => self.ed.insert_str(text),
            Key::Char(c) => self.ed.insert(*c),
            Key::Tab => {
                self.ed.insert(' ');
                self.ed.insert(' ');
            }
            Key::Enter => self.ed.newline(),
            Key::Backspace => self.ed.backspace(),
            Key::Delete => self.ed.delete(),
            Key::DeleteWordBack => self.ed.delete_word_back(),
            Key::DeleteWordForward => self.ed.delete_word_forward(),
            Key::MoveLines(up) => self.ed.move_lines(*up),
            Key::Comment => self.ed.toggle_comment(),
            Key::Nav(m, sel) => match m {
                Move::Left => self.ed.left(*sel),
                Move::Right => self.ed.right(*sel),
                Move::Up => self.ed.up(1, *sel),
                Move::Down => self.ed.down(1, *sel),
                Move::Home => self.ed.home(*sel),
                Move::End => self.ed.end(*sel),
                Move::WordLeft => self.ed.word_left(*sel),
                Move::WordRight => self.ed.word_right(*sel),
                Move::DocStart => self.ed.doc_start(*sel),
                Move::DocEnd => self.ed.doc_end(*sel),
                Move::PageUp => self.ed.up(page, *sel),
                Move::PageDown => self.ed.down(page, *sel),
            },
            Key::Esc | Key::Ctrl(_) => {}
        }
        false
    }

    /// Copies the selection (and removes it when `cut`), to the clipboard of the screen too when there is one.
    fn copy(&mut self, cut: bool) {
        let Some(text) = self.ed.selected_text() else { return };
        self.clip.clone_from(&text);
        if let Ok(mut child) = std::process::Command::new("wl-copy").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()
            && let Some(mut stdin) = child.stdin.take()
        {
            // wl-copy stays alive to serve the clipboard until something else is copied: it is not waited for
            let _ = stdin.write_all(text.as_bytes());
            drop(stdin);
            // a moment for it to take the clipboard before a paste can ask for it
            std::thread::sleep(Duration::from_millis(60));
        }
        if cut {
            self.ed.delete_selection();
        }
    }

    /// Pastes the screen's clipboard, or what was copied here when there is none.
    fn paste(&mut self) {
        let from_screen = std::process::Command::new("wl-paste").arg("-n").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let text = from_screen.filter(|t| !t.is_empty()).unwrap_or_else(|| self.clip.clone());
        if !text.is_empty() {
            self.ed.insert_str(&text);
        }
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
        let roll_h = if self.roll { 9usize.min(rows / 3) } else { 0 };
        let scope_h = if self.scope.is_some() { 6usize.min(rows / 4) } else { 0 };
        let body = rows.saturating_sub(3 + roll_h + scope_h).max(1);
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
                let sel = self.ed.selection().and_then(|((r1, c1), (r2, c2))| {
                    (row >= r1 && row <= r2).then(|| (if row == r1 { c1 } else { 0 }, if row == r2 { c2 } else { line.chars().count() + 1 }))
                });
                f.push_str(&paint(line, base, self.left, width, &lit, sel));
            }
            f.push_str("\x1b[K\r\n");
        }
        if roll_h > 1 {
            let (pattern, cycle) = self.shared.lock().map_or((crate::pattern::Pattern::silence(), 0.0), |s| (s.pattern.clone(), s.cycle));
            let mut lines = viz::roll(&pattern, cycle, 4, cols.saturating_sub(6).max(8), roll_h);
            lines.resize(roll_h, String::new());
            for l in lines {
                f.push_str(&l);
                f.push_str("\x1b[K\r\n");
            }
        }
        if scope_h > 1 {
            let samples = self.scope.as_ref().map(Scope::samples).unwrap_or_default();
            let tail = &samples[samples.len().saturating_sub(5000)..];
            let _ = write!(f, "\x1b[1m scope · the output\x1b[0m\x1b[K\r\n");
            for l in viz::scope_lines(tail, cols.saturating_sub(2).max(8), scope_h - 1) {
                let _ = write!(f, " \x1b[36m{l}\x1b[0m\x1b[K\r\n");
            }
        }
        let (msg_style, msg) = if self.is_error { ("\x1b[31m", &self.message) } else { ("\x1b[36m", &self.message) };
        let _ = write!(f, "{msg_style}{}\x1b[K\x1b[0m\r\n", clip(&format!(" {msg}"), cols));
        let _ = write!(f, "\x1b[2m{}\x1b[K\x1b[0m", clip(" ^E run  ^G stop/go  ^S save  ^Q quit  ^Z undo  ^P pianoroll  ^O scope  ^A all  ^C ^X ^V  ^K cut line  ^D copy line  Ctrl+/ comment  Ctrl+←→ word  Alt+↑↓ move line", cols));
        let _ = write!(f, "\x1b[{};{}H\x1b[?25h", self.ed.row - self.top + 2, self.ed.col - self.left + gutter + 1);
        f
    }
}

fn clip(s: &str, w: usize) -> String {
    s.chars().take(w).collect()
}

/// One line coloured: strings green, numbers yellow, comments dim, methods cyan; the words sounding now bold on
/// reverse. `left` columns are cut off, `width` shown.
fn paint(line: &str, base: usize, left: usize, width: usize, lit: &[(usize, usize)], sel: Option<(usize, usize)>) -> String {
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
        let selected = sel.is_some_and(|(from, to)| i >= from && i < to);
        if i < left || i >= left + width {
            continue;
        }
        let want = format!("{style}{}{}", if on { "\x1b[1;7m" } else { "" }, if selected { "\x1b[7m" } else { "" });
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
        assert_eq!(keys(b"\x1b[A\x1b[3~\x1b[H"), [Key::Nav(Move::Up, false), Key::Delete, Key::Nav(Move::Home, false)]);
        assert_eq!(keys(b"\x05\x07"), [Key::Ctrl('e'), Key::Ctrl('g')]);
    }

    #[test]
    fn modifiers_on_arrows() {
        assert_eq!(keys(b"\x1b[1;5C"), [Key::Nav(Move::WordRight, false)]);
        assert_eq!(keys(b"\x1b[1;6D"), [Key::Nav(Move::WordLeft, true)]);
        assert_eq!(keys(b"\x1b[1;2B"), [Key::Nav(Move::Down, true)]);
        assert_eq!(keys(b"\x1b[1;3A"), [Key::MoveLines(true)]);
        assert_eq!(keys(b"\x1b[1;5H"), [Key::Nav(Move::DocStart, false)]);
        assert_eq!(keys(b"\x1b[3;5~"), [Key::DeleteWordForward]);
        assert_eq!(keys(b"\x1bb\x1bf"), [Key::Nav(Move::WordLeft, false), Key::Nav(Move::WordRight, false)]);
        assert_eq!(keys(b"\x1b\x7f"), [Key::DeleteWordBack]);
        assert_eq!(keys(b"\x1f"), [Key::Comment]);
        assert_eq!(keys(b"\x1b[47;5u"), [Key::Comment]);
    }

    #[test]
    fn a_paste_is_one_piece_of_text() {
        assert_eq!(keys(b"a\x1b[200~s(\"bd\")\nn(1)\x1b[201~b"), [Key::Char('a'), Key::Paste("s(\"bd\")\nn(1)".into()), Key::Char('b')]);
        assert_eq!(keys(b"\x1b[200~without an end"), [Key::Paste("without an end".into())]);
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
        let s = paint("s(\"bd sd\")", 100, 0, 40, &[(103, 105)], None);
        assert!(s.contains("\x1b[1;7m"));
    }

    #[test]
    fn methods_are_found() {
        let chars: Vec<(usize, char)> = "a.fast(2)".char_indices().collect();
        assert!(is_method(&chars, 3));
        assert!(!is_method(&chars, 0));
    }
}
