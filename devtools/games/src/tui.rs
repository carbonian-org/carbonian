//! The screen: the account's games, what is installed in the library folder, and installing one.
//!
//!   ↑ ↓ PgUp PgDn Home End   move          /   search (Esc clears it)
//!   Enter                    run           Tab native Linux games / installed / every game
//!   i                        install
//!   q                        quit (twice while an install runs: it stops it; `install` again resumes)

use crate::conf::{self, Conf};
use crate::cover;
use crate::downloads::{self, Net, Record, Speed};
use crate::install::{self, Progress, State};
use crate::library::{Game, Runs};
use crate::sys;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Esc,
    Tab,
    Backspace,
    CtrlC,
    Char(char),
}

/// Which games the list shows (Tab goes round them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Native,
    Installed,
    All,
}

impl View {
    fn next(self) -> View {
        match self {
            View::Native => View::Installed,
            View::Installed => View::All,
            View::All => View::Native,
        }
    }

    fn label(self) -> &'static str {
        match self {
            View::Native => "native Linux",
            View::Installed => "installed",
            View::All => "every game",
        }
    }
}

/// A cover at a size: the game and the pixel box it was made for.
type CoverKey = (u32, usize, usize);

#[derive(Debug)]
enum Event {
    Cover(CoverKey, Option<Vec<u8>>),
    Keys(Vec<Key>),
    Pid(u32),
    Line(String),
    Done(Result<(), String>),
    InputClosed,
}

#[derive(Debug)]
struct Job {
    appid: u32,
    name: String,
    pid: Option<u32>,
    progress: Option<Progress>,
    last: String,
    started: Instant,
    speed: Speed,
}

#[derive(Debug)]
struct App {
    conf: Conf,
    games: Vec<Game>,
    states: HashMap<u32, State>,
    view: View,
    query: String,
    searching: bool,
    sel: usize,
    top: usize,
    job: Option<Job>,
    /// Games waiting for the one download at a time to finish, in the order they were asked.
    queue: VecDeque<Game>,
    /// Downloads that ended in this session.
    records: Vec<Record>,
    /// The downloads panel (`d`) instead of the list.
    panel: bool,
    qsel: usize,
    net: Net,
    last_draw: Instant,
    message: String,
    quit_armed: bool,
    running: HashMap<u32, (String, Child)>,
    /// The terminal's cell size in pixels (0: it does not say, and there are no covers).
    cell: (usize, usize),
    covers: HashMap<CoverKey, Option<Vec<u8>>>,
    cover_pending: HashSet<CoverKey>,
    /// What the cover panel shows now (a cover, its placeholder, or nothing: None redraws it).
    cover_shown: Option<CoverKey>,
}

/// Keys from the bytes one read gave: escape sequences whole, a lone ESC as Esc.
fn keys(bytes: &[u8]) -> Vec<Key> {
    let mut out = Vec::new();
    let text = String::from_utf8_lossy(bytes);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let k = match c {
            '\x1b' => match chars.peek() {
                Some('[' | 'O') => {
                    chars.next();
                    let mut seq = String::new();
                    while let Some(&d) = chars.peek() {
                        chars.next();
                        seq.push(d);
                        if d.is_ascii_alphabetic() || d == '~' {
                            break;
                        }
                    }
                    match seq.as_str() {
                        "A" => Key::Up,
                        "B" => Key::Down,
                        "5~" => Key::PageUp,
                        "6~" => Key::PageDown,
                        "H" | "1~" => Key::Home,
                        "F" | "4~" => Key::End,
                        _ => continue,
                    }
                }
                _ => Key::Esc,
            },
            '\r' | '\n' => Key::Enter,
            '\t' => Key::Tab,
            '\x7f' | '\x08' => Key::Backspace,
            '\x03' => Key::CtrlC,
            c if c.is_control() => continue,
            c => Key::Char(c),
        };
        out.push(k);
    }
    out
}

/// `s` cut or padded to `w` columns (one per char: the names are mostly Latin).
fn fit(s: &str, w: usize) -> String {
    let n = s.chars().count();
    if n <= w {
        format!("{s}{}", " ".repeat(w - n))
    } else if w > 0 {
        format!("{}…", s.chars().take(w - 1).collect::<String>())
    } else {
        String::new()
    }
}

impl App {
    fn visible(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        self.games
            .iter()
            .enumerate()
            .filter(|(_, g)| match self.view {
                View::Native => g.runs == Runs::Native,
                View::All => true,
                View::Installed => {
                    matches!(self.states.get(&g.appid), Some(State::Installed { .. } | State::Partial))
                        || self.running.contains_key(&g.appid)
                        || self.job.as_ref().is_some_and(|j| j.appid == g.appid)
                        || self.queue.iter().any(|q| q.appid == g.appid)
                }
            })
            .filter(|(_, g)| q.is_empty() || g.name.to_lowercase().contains(&q) || g.appid.to_string().contains(&q))
            .map(|(i, _)| i)
            .collect()
    }

    fn refresh_state(&mut self, appid: u32) {
        if let Some(g) = self.games.iter().find(|g| g.appid == appid) {
            self.states.insert(appid, install::state(&self.conf, g));
        }
    }

    fn start_install(&mut self, game: &Game, tx: &Sender<Event>) {
        if game.runs != Runs::Native {
            self.message = format!("{}: only native Linux games for now ({})", game.name, game.runs.label());
            return;
        }
        if let Some(j) = &self.job {
            if j.appid == game.appid || self.queue.iter().any(|g| g.appid == game.appid) {
                self.message = format!("{} is already {}", game.name, if j.appid == game.appid { "downloading" } else { "in the queue" });
            } else {
                self.queue.push_back(game.clone());
                self.message = format!("{} queued (#{}): [d] shows the downloads", game.name, self.queue.len());
            }
            return;
        }
        self.job = Some(Job {
            appid: game.appid,
            name: game.name.clone(),
            pid: None,
            progress: None,
            last: "starting SteamCMD".into(),
            started: Instant::now(),
            speed: Speed::default(),
        });
        self.message.clear();
        let (conf, game, tx) = (self.conf.clone(), game.clone(), tx.clone());
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let r = install::install(
                &conf,
                &game,
                &mut |l| {
                    let _ = tx.send(Event::Line(l.to_owned()));
                },
                &mut |pid| {
                    let _ = tx2.send(Event::Pid(pid));
                },
            );
            let _ = tx.send(Event::Done(r));
        });
    }

    fn start_game(&mut self, game: &Game) {
        if self.running.contains_key(&game.appid) {
            self.message = format!("{} is already running", game.name);
            return;
        }
        let plan = match install::plan(&self.conf, game) {
            Ok(p) => p,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let logs = conf::cache_dir().join("logs");
        let log = logs.join(format!("{}.log", game.appid));
        let file = std::fs::create_dir_all(&logs).and_then(|()| std::fs::File::create(&log));
        let (out, err) = match file.and_then(|f| Ok((f.try_clone()?, f))) {
            Ok((a, b)) => (Stdio::from(a), Stdio::from(b)),
            Err(e) => {
                self.message = format!("{}: {e}", log.display());
                return;
            }
        };
        // `run` itself, which starts the game as games.conf says (its own Xwayland, when it needs X).
        let mut cmd = match std::env::current_exe() {
            Ok(me) => {
                let mut c = std::process::Command::new(me);
                c.args(["run", &game.appid.to_string()]);
                c
            }
            Err(_) => plan.command(),
        };
        // Its own process group: quitting this screen, or closing its terminal, leaves the game running.
        cmd.stdin(Stdio::null()).stdout(out).stderr(err).process_group(0);
        match cmd.spawn() {
            Ok(child) => {
                self.message = format!("{} started (log {})", game.name, log.display());
                self.running.insert(game.appid, (game.name.clone(), child));
            }
            Err(e) => self.message = format!("{}: {e}", plan.exe.display()),
        }
    }

    /// Notes the games that ended; true when one did.
    fn reap(&mut self) -> bool {
        let ended: Vec<(u32, String)> = self
            .running
            .iter_mut()
            .filter_map(|(id, (name, child))| match child.try_wait() {
                Ok(Some(st)) => Some((*id, format!("{name} ended ({st})"))),
                Ok(None) => None,
                Err(e) => Some((*id, format!("{name}: {e}"))),
            })
            .collect();
        for (id, msg) in &ended {
            self.running.remove(id);
            msg.clone_into(&mut self.message);
        }
        !ended.is_empty()
    }

    /// Handles a key; true to quit.
    fn key(&mut self, k: &Key, tx: &Sender<Event>, rows: usize) -> bool {
        let visible = self.visible();
        let page = rows.max(1);
        if self.panel {
            return self.panel_key(k);
        }
        if self.searching {
            match k {
                Key::Esc => {
                    self.query.clear();
                    self.searching = false;
                }
                Key::Enter => self.searching = false,
                Key::Backspace => {
                    self.query.pop();
                }
                Key::Char(c) => self.query.push(*c),
                Key::CtrlC => return self.quit(),
                _ => return self.move_key(k, visible.len(), page),
            }
            self.sel = 0;
            return false;
        }
        if *k != Key::Char('q') && *k != Key::CtrlC {
            self.quit_armed = false;
        }
        match k {
            Key::Char('q') | Key::CtrlC => return self.quit(),
            Key::Char('/') => self.searching = true,
            Key::Esc => self.query.clear(),
            Key::Tab => {
                self.view = self.view.next();
                self.sel = 0;
            }
            Key::Enter => {
                if let Some(&i) = visible.get(self.sel) {
                    let g = self.games[i].clone();
                    self.start_game(&g);
                }
            }
            Key::Char('d') => self.panel = true,
            Key::Char('i') => {
                if let Some(&i) = visible.get(self.sel) {
                    let g = self.games[i].clone();
                    self.start_install(&g, tx);
                }
            }
            _ => return self.move_key(k, visible.len(), page),
        }
        false
    }

    /// Keys in the downloads panel: back, cancel the running one, take a queued one out.
    fn panel_key(&mut self, k: &Key) -> bool {
        match k {
            Key::CtrlC => return self.quit(),
            Key::Esc | Key::Char('d' | 'q') | Key::Tab => self.panel = false,
            Key::Up | Key::Char('k') => self.qsel = self.qsel.saturating_sub(1),
            Key::Down | Key::Char('j') => self.qsel = (self.qsel + 1).min(self.queue.len().saturating_sub(1)),
            Key::Char('x') | Key::Backspace => {
                if self.qsel < self.queue.len() {
                    if let Some(g) = self.queue.remove(self.qsel) {
                        self.message = format!("{} taken out of the queue", g.name);
                    }
                    self.qsel = self.qsel.min(self.queue.len().saturating_sub(1));
                }
            }
            Key::Char('c') => {
                if let Some(pid) = self.job.as_ref().and_then(|j| j.pid) {
                    sys::terminate(pid);
                    self.message = "download stopped: install resumes it later".into();
                }
            }
            _ => {}
        }
        false
    }

    /// The next queued game starts when no download runs.
    fn pump(&mut self, tx: &Sender<Event>) {
        if self.job.is_none()
            && let Some(g) = self.queue.pop_front()
        {
            self.start_install(&g, tx);
        }
    }

    /// Once a second while a download runs or the panel is open: the speeds are read; true to redraw.
    fn tick(&mut self) -> bool {
        if self.job.is_none() && !self.panel {
            return false;
        }
        let now = Instant::now();
        if now.duration_since(self.last_draw) < Duration::from_secs(1) {
            return false;
        }
        self.last_draw = now;
        self.net.tick(now);
        if let Some(j) = &mut self.job {
            j.speed.tick(now);
        }
        true
    }

    fn move_key(&mut self, k: &Key, n: usize, page: usize) -> bool {
        let last = n.saturating_sub(1);
        self.sel = match k {
            Key::Up | Key::Char('k') => self.sel.saturating_sub(1),
            Key::Down | Key::Char('j') => (self.sel + 1).min(last),
            Key::PageUp => self.sel.saturating_sub(page),
            Key::PageDown => (self.sel + page).min(last),
            Key::Home | Key::Char('g') => 0,
            Key::End | Key::Char('G') => last,
            _ => self.sel,
        };
        false
    }

    fn quit(&mut self) -> bool {
        let Some(job) = &self.job else { return true };
        if self.quit_armed {
            if let Some(pid) = job.pid {
                sys::terminate(pid);
            }
            return true;
        }
        self.quit_armed = true;
        let waiting = if self.queue.is_empty() { String::new() } else { format!(" and {} in the queue are dropped", self.queue.len()) };
        self.message = format!("{} is installing: q again stops it{waiting} (install resumes it later)", job.name);
        false
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::Pid(p) => {
                if let Some(j) = &mut self.job {
                    j.pid = Some(p);
                }
            }
            Event::Line(l) => {
                if let Some(j) = &mut self.job {
                    if let Some(p) = install::progress(&l) {
                        // only the download itself has a network speed: verifying or committing counts disk bytes in jumps
                        if p.what.contains("download") {
                            j.speed.sample(Instant::now(), p.done);
                        } else {
                            j.speed.reset();
                        }
                        j.progress = Some(p);
                    } else if !l.trim().is_empty() {
                        l.trim().clone_into(&mut j.last);
                    }
                }
            }
            Event::Done(r) => {
                if let Some(j) = self.job.take() {
                    self.refresh_state(j.appid);
                    let size = match self.states.get(&j.appid) {
                        Some(State::Installed { bytes, .. }) => *bytes,
                        _ => j.progress.as_ref().map_or(0, |p| p.done),
                    };
                    self.records.push(Record {
                        name: j.name.clone(),
                        outcome: r.clone(),
                        bytes: size,
                        elapsed: j.started.elapsed(),
                    });
                    self.message = match r {
                        Ok(()) => format!("{} installed in {}", j.name, self.conf.library.display()),
                        Err(e) => format!("{}: {e}", j.name),
                    };
                }
            }
            Event::Cover(key, six) => {
                self.cover_pending.remove(&key);
                if self.covers.len() > 48 {
                    self.covers.clear();
                }
                self.covers.insert(key, six);
                if self.cover_shown == Some(key) {
                    self.cover_shown = None;
                }
            }
            Event::Keys(_) | Event::InputClosed => {}
        }
    }

    /// The list's width, and the cover panel (its first column, 1-based, and its width) when there is room
    /// for one and the terminal says its cell size.
    fn layout(&self, cols: usize) -> (usize, Option<(usize, usize)>) {
        if self.cell.0 == 0 || self.cell.1 == 0 || cols < 100 {
            return (cols, None);
        }
        let panel = (cols * 36 / 100).min(70);
        let list_w = cols - panel - 1;
        (list_w, Some((list_w + 2, panel)))
    }

    /// The cover panel's bytes: nothing when it already shows the selected game's cover; else the panel
    /// cleared and the cover drawn (or "cover…" while it is made, in a thread, or a word when there is none).
    fn cover_frame(&mut self, tx: &Sender<Event>, cols: usize, rows: usize) -> Vec<u8> {
        let (_, Some((col, panel))) = self.layout(cols) else {
            self.cover_shown = None;
            return Vec::new();
        };
        let list_rows = rows.saturating_sub(4);
        let visible = self.visible();
        let appid = visible.get(self.sel).map_or(0, |&i| self.games[i].appid);
        let key = (appid, (panel - 1) * self.cell.0, list_rows * self.cell.1);
        if self.cover_shown == Some(key) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for r in 0..list_rows {
            let _ = write!(out, "\x1b[{};{col}H{}", r + 3, " ".repeat(panel));
        }
        self.cover_shown = Some(key);
        if appid == 0 {
            return out;
        }
        match self.covers.get(&key) {
            Some(Some(six)) => {
                let _ = write!(out, "\x1b[3;{col}H");
                out.extend_from_slice(six);
            }
            Some(None) => {
                let _ = write!(out, "\x1b[3;{col}H\x1b[2m(no cover on Steam)\x1b[0m");
            }
            None => {
                let _ = write!(out, "\x1b[3;{col}H\x1b[2mcover…\x1b[0m");
                if self.cover_pending.insert(key) {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let six = cover::sixel(key.0, key.1, key.2);
                        let _ = tx.send(Event::Cover(key, six));
                    });
                }
            }
        }
        out
    }

    /// The downloads panel: the running one with its bar, speed, time left and graph, the queue, the ones that ended,
    /// and what the network itself receives (all programs, not only this one).
    fn draw_panel(&mut self, cols: usize, rows: usize) -> String {
        let now = Instant::now();
        let mut lines: Vec<String> = Vec::new();
        let net = downloads::human_rate(self.net.rate());
        lines.push(format!("\x1b[1m{}\x1b[0m", fit(&format!(" Downloads · network {net} · {} [d] back", self.conf.library.display()), cols)));
        lines.push(String::new());
        match &self.job {
            Some(j) => {
                let rate = j.speed.rate(now);
                let (pct, done, total, what) = j.progress.as_ref().map_or((0.0, 0, 0, j.last.clone()), |p| (p.percent, p.done, p.total, p.what.clone()));
                lines.push(format!("\x1b[36m {}\x1b[0m  {what}", j.name));
                let width = cols.saturating_sub(24).clamp(10, 60);
                lines.push(format!(" {} {pct:5.1}%", downloads::bar(pct, width)));
                let eta = downloads::eta(done, total, rate).map_or("…".into(), downloads::human_duration);
                lines.push(format!(
                    " {} / {} · {} (peak {}) · left {eta} · elapsed {}",
                    install::human(done),
                    install::human(total),
                    downloads::human_rate(rate),
                    downloads::human_rate(j.speed.peak()),
                    downloads::human_duration(j.started.elapsed().as_secs())
                ));
                let hist = j.speed.history();
                lines.push(format!(" \x1b[32m{}\x1b[0m  last {} s", downloads::sparkline(&hist, 60.min(cols.saturating_sub(14)), 1_000_000), hist.len()));
            }
            None => lines.push("\x1b[2m no download running: [i] on a game in the list\x1b[0m".into()),
        }
        lines.push(String::new());
        lines.push(format!("\x1b[1m{}\x1b[0m", fit(&format!(" Queue ({})", self.queue.len()), cols)));
        for (i, g) in self.queue.iter().enumerate() {
            let mark = if i == self.qsel { "\x1b[7m▌" } else { " " };
            lines.push(format!("{mark} {:>2}. {}\x1b[0m", i + 1, fit(&g.name, cols.saturating_sub(8))));
        }
        if self.queue.is_empty() {
            lines.push("\x1b[2m empty: [i] on more games adds them here\x1b[0m".into());
        }
        lines.push(String::new());
        lines.push(format!("\x1b[1m{}\x1b[0m", fit(&format!(" Done in this session ({})", self.records.len()), cols)));
        for r in self.records.iter().rev() {
            let (mark, colour) = if r.outcome.is_ok() { ("✓", "32") } else { ("✗", "31") };
            let detail = match &r.outcome {
                Ok(()) => format!("{} in {} (average {})", install::human(r.bytes), downloads::human_duration(r.elapsed.as_secs()), downloads::human_rate(r.average())),
                Err(e) => e.clone(),
            };
            lines.push(format!(" \x1b[{colour}m{mark}\x1b[0m {}  {detail}", r.name));
        }
        let mut f = String::from("\x1b[?25l\x1b[H");
        let body = rows.saturating_sub(3);
        for (n, l) in lines.iter().take(body).enumerate() {
            let _ = n;
            // each line is cleared to its end, not padded: it has colour codes in it
            let _ = write!(f, "{l}\x1b[K\r\n");
        }
        for _ in lines.len().min(body)..body {
            let _ = write!(f, "\x1b[K\r\n");
        }
        let _ = write!(f, "\x1b[36m{}\x1b[K\r\n", fit(&format!(" {}", self.message), cols));
        let _ = write!(f, "\x1b[0m\x1b[2m{}\x1b[0m", fit(" ↑↓ queue  x take out of the queue  c stop the running one  d/Esc back", cols));
        f
    }

    fn draw(&mut self, cols: usize, rows: usize) -> String {
        if self.panel {
            return self.draw_panel(cols, rows);
        }
        let list_rows = rows.saturating_sub(4);
        let (list_w, _) = self.layout(cols);
        let visible = self.visible();
        self.sel = self.sel.min(visible.len().saturating_sub(1));
        if self.sel < self.top {
            self.top = self.sel;
        } else if list_rows > 0 && self.sel >= self.top + list_rows {
            self.top = self.sel + 1 - list_rows;
        }
        let native = self.games.iter().filter(|g| g.runs == Runs::Native).count();
        let installed = self.states.values().filter(|s| matches!(s, State::Installed { .. })).count();
        let mut f = String::from("\x1b[?25l\x1b[H");
        let head = format!(
            " Games · {} · {} installed · {} native of {} · {} [Tab]",
            self.conf.library.display(),
            installed,
            native,
            self.games.len(),
            self.view.label()
        );
        let _ = write!(f, "\x1b[1m{}\x1b[0m\r\n", fit(&head, cols));
        let search = if self.searching || !self.query.is_empty() {
            format!(" /{}{}", self.query, if self.searching { "▏" } else { "" })
        } else {
            String::new()
        };
        let _ = write!(f, "\x1b[2m{}\x1b[0m\r\n", fit(&search, cols));
        let state_w = 22;
        // a row is exactly list_w wide, never cleared past it: the cover panel beside it keeps its picture
        let name_w = list_w.saturating_sub(13 + state_w);
        for row in 0..list_rows {
            let Some(&i) = visible.get(self.top + row) else {
                let _ = write!(f, "{}\r\n", " ".repeat(list_w));
                continue;
            };
            let g = &self.games[i];
            let (state, colour) = match (&self.job, self.states.get(&g.appid)) {
                _ if self.running.contains_key(&g.appid) => ("running".into(), "1;32"),
                (Some(j), _) if j.appid == g.appid => (
                    j.progress.as_ref().map_or("installing".into(), |p| format!("{} {:.0}%", p.what, p.percent)),
                    "36",
                ),
                _ if self.queue.iter().any(|q| q.appid == g.appid) => {
                    let n = self.queue.iter().position(|q| q.appid == g.appid).map_or(0, |p| p + 1);
                    (format!("queued #{n}"), "35")
                }
                (_, Some(State::Installed { bytes, .. })) => (format!("installed {}", install::human(*bytes)), "32"),
                (_, Some(State::Partial)) => ("partial".into(), "33"),
                _ if g.runs != Runs::Native => (g.runs.label().into(), "2"),
                _ => (String::new(), "0"),
            };
            let name = format!("{}{}", g.name, if g.demo { " [demo]" } else { "" });
            let sel = self.top + row == self.sel;
            let _ = write!(
                f,
                "{}{} {:>8}  {} \x1b[{colour}m{}\x1b[0m\r\n",
                if sel { "\x1b[7m" } else { "" },
                if sel { "▌" } else { " " },
                g.appid,
                fit(&name, name_w),
                fit(&state, state_w),
            );
        }
        let status = match &self.job {
            Some(j) => match &j.progress {
                Some(p) if p.total > 0 => format!(
                    " {}: {} {:.1}% ({} / {}) {}{}",
                    j.name,
                    p.what,
                    p.percent,
                    install::human(p.done),
                    install::human(p.total),
                    downloads::human_rate(j.speed.rate(Instant::now())),
                    if self.queue.is_empty() { String::new() } else { format!(" · {} queued", self.queue.len()) }
                ),
                _ => format!(" {}: {}", j.name, j.last),
            },
            None => format!(" {}", self.message),
        };
        let _ = write!(f, "\x1b[36m{}\x1b[0m\r\n", fit(&status, cols));
        let help = " ↑↓ move  Enter run  / search  i install  d downloads  Tab native/installed/all  q quit";
        let _ = write!(f, "\x1b[2m{}\x1b[0m", fit(help, cols));
        f
    }
}

/// Runs the screen until `q`.
///
/// # Errors
/// When stdin is not a terminal.
pub fn run(conf: Conf, games: Vec<Game>) -> Result<(), String> {
    let _raw = sys::raw_mode(0).map_err(|e| format!("the screen needs a terminal ({e}); try `list`"))?;
    let mut out = io::stdout().lock();
    let _ = out.write_all(b"\x1b[?1049h\x1b[?25l");
    let screen = Screen;
    let states = games.iter().map(|g| (g.appid, install::state(&conf, g))).collect();
    let mut app = App {
        conf,
        games,
        states,
        view: View::Native,
        query: String::new(),
        searching: false,
        sel: 0,
        top: 0,
        job: None,
        queue: VecDeque::new(),
        records: Vec::new(),
        panel: false,
        qsel: 0,
        net: Net::default(),
        last_draw: Instant::now(),
        message: String::new(),
        quit_armed: false,
        running: HashMap::new(),
        cell: (0, 0),
        covers: HashMap::new(),
        cover_pending: HashSet::new(),
        cover_shown: None,
    };
    let (tx, rx): (Sender<Event>, Receiver<Event>) = mpsc::channel();
    let input = tx.clone();
    std::thread::spawn(move || {
        let mut stdin = io::stdin();
        let mut buf = [0u8; 256];
        loop {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => {
                    let _ = input.send(Event::InputClosed);
                    return;
                }
                Ok(n) => {
                    if input.send(Event::Keys(keys(&buf[..n]))).is_err() {
                        return;
                    }
                }
            }
        }
    });
    let mut size = (0, 0);
    let mut dirty = true;
    loop {
        let (now, px) = sys::term_size(1).map_or(((80, 24), (0, 0)), |((c, r), (xp, yp))| {
            ((usize::from(c), usize::from(r)), (usize::from(xp), usize::from(yp)))
        });
        if now != size {
            size = now;
            app.cell = if px.0 > 0 && px.1 > 0 { (px.0 / size.0, px.1 / size.1) } else { (0, 0) };
            app.cover_shown = None;
            let _ = out.write_all(b"\x1b[2J");
            dirty = true;
        }
        if dirty {
            let frame = app.draw(size.0, size.1);
            let _ = out.write_all(frame.as_bytes());
            let pic = app.cover_frame(&tx, size.0, size.1);
            let _ = out.write_all(&pic);
            let _ = out.flush();
        }
        let e = match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(e) => e,
            Err(RecvTimeoutError::Timeout) => {
                let ended = app.reap();
                dirty = app.tick() || ended;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        dirty = true;
        match e {
            Event::Keys(ks) => {
                if ks.iter().any(|k| app.key(k, &tx, size.1.saturating_sub(4))) {
                    break;
                }
            }
            Event::InputClosed => break,
            other => {
                app.event(other);
                app.pump(&tx);
            }
        }
    }
    drop(screen);
    Ok(())
}

/// Leaves the alternate screen (and shows the cursor) when dropped, early return or not.
#[derive(Debug)]
struct Screen;

impl Drop for Screen {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = out.write_all(b"\x1b[?25h\x1b[?1049l");
        let _ = out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_from_bytes() {
        assert_eq!(
            keys(b"\x1b[Aj\x1b[6~\x1b/\r\x7f"),
            [Key::Up, Key::Char('j'), Key::PageDown, Key::Esc, Key::Char('/'), Key::Enter, Key::Backspace]
        );
    }

    #[test]
    fn fit_cuts_and_pads() {
        assert_eq!(fit("Factorio", 10), "Factorio  ");
        assert_eq!(fit("Factorio", 5), "Fact…");
    }
}
