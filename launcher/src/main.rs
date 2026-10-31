//! carbonian-launcher: the picker of Carbonian's launcher panel (Super+Space), in place of fzf.
//!
//! It runs in the panel's tmux session for the whole session and costs nothing while the panel is
//! hidden: it blocks in poll(2) on the terminal and on the compositor's `watch` stream (a line only when
//! a panel opens or closes), with no timer. When the panel closes it clears the query and draws the
//! fresh list then, while hidden, so the panel opens on it at once; at the opening it only looks at the
//! directories again (one stat each) and draws again if something was installed or removed.
//!
//! The list, the keys and the looks are carbonian-launch's with fzf (see carbonian-launcher(1)).

mod act;
mod index;
mod keys;
mod rank;
mod sys;
mod ui;

use act::{Action, Calc, Watch};
use index::{Index, Kind};
use keys::Key;
use rank::Ranker;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// The rows above the list: the header, the prompt, the separator (as fzf draws them).
const HEAD_ROWS: usize = 3;

const USAGE: &str =
    "usage: carbonian-launcher [--list | --rank QUERY [N] | --bench QUERY | --version]";

#[derive(Debug)]
struct Picker {
    index: Index,
    ranker: Ranker,
    matches: Vec<u32>,
    query: Vec<char>,
    cursor: usize,
    sel: usize,
    top: usize,
    killed: String,
    /// A sum's answer for the query as it is now.
    answer: Option<String>,
    /// What Enter does with a query that names a file (" run /x", " open /x").
    path_hint: Option<String>,
    calc: Option<Calc>,
    no_qalc: bool,
    open: bool,
    watch: Option<Watch>,
    retry_at: Option<Instant>,
    retry_gap: Duration,
    cols: usize,
    rows: usize,
    home: String,
    search: String,
    last_click: Option<(Instant, usize)>,
    log: Option<File>,
    dirty: bool,
}

impl Picker {
    fn new(index: Index) -> Picker {
        let mut p = Picker {
            index,
            ranker: Ranker::new(),
            matches: Vec::new(),
            query: Vec::new(),
            cursor: 0,
            sel: 0,
            top: 0,
            killed: String::new(),
            answer: None,
            path_hint: None,
            calc: None,
            no_qalc: false,
            open: true,
            watch: None,
            retry_at: None,
            retry_gap: Duration::from_secs(1),
            cols: 72,
            rows: 18,
            home: std::env::var("HOME").unwrap_or_else(|_| "/".into()),
            search: std::env::var("CARBONIAN_SEARCH")
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "https://duckduckgo.com/?q=".into()),
            last_click: None,
            log: std::env::var_os("CARBONIAN_LAUNCHER_LOG")
                .and_then(|p| File::options().create(true).append(true).open(p).ok()),
            dirty: true,
        };
        p.rerank();
        p
    }

    fn logln(&mut self, what: std::fmt::Arguments<'_>) {
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "{what}");
        }
    }

    fn query_text(&self) -> String {
        self.query.iter().collect()
    }

    fn rerank(&mut self) {
        let q = self.query_text();
        self.ranker.rank(&self.index.items, &q, &mut self.matches);
        self.sel = 0;
        self.top = 0;
        self.dirty = true;
    }

    /// After each change of the query: the list, and in the background the sum's answer.
    fn query_changed(&mut self) {
        self.rerank();
        let q = self.query_text();
        self.answer = None;
        match act::sum_text(&q) {
            Some(s) if !self.no_qalc => {
                if self.calc.as_ref().is_none_or(|c| c.sum != s) {
                    self.calc = Calc::start(s);
                    self.no_qalc = self.calc.is_none();
                }
            }
            _ => self.calc = None,
        }
        self.path_hint = act::as_path(&q, &self.home)
            .and_then(|p| act::path_action(&p).map(|(what, _)| format!(" {what} {}", p.display())));
    }

    fn reset(&mut self) {
        self.query.clear();
        self.cursor = 0;
        self.answer = None;
        self.path_hint = None;
        self.calc = None;
        self.rerank();
    }

    fn set_open(&mut self, open: bool) {
        if open == self.open {
            return;
        }
        self.open = open;
        if open {
            let t = Instant::now();
            if self.index.refresh() {
                self.rerank();
            }
            let us = t.elapsed().as_micros();
            let redraw = self.dirty;
            self.logln(format_args!("open: refresh {us} us, redraw {redraw}"));
        } else {
            // hidden: the fresh list is drawn now, so the next opening shows it at once
            self.reset();
        }
    }

    fn connect_watch(&mut self) {
        self.retry_at = None;
        if let Some((w, line)) = Watch::connect() {
            self.watch = Some(w);
            self.retry_gap = Duration::from_secs(1);
            self.set_open(act::launcher_open(&line));
        } else if act::socket_path().is_some_and(|p| p.exists()) {
            // a compositor is there but did not answer watch: try again later, slower each time
            self.retry_at = Some(Instant::now() + self.retry_gap);
            self.retry_gap = (self.retry_gap * 2).min(Duration::from_secs(60));
        }
    }

    /// Closes the panel (the compositor slides it out; its watch line clears the query).
    fn close(&mut self) {
        let _ = act::ctl("launcher close");
        if self.watch.is_none() {
            self.reset();
        }
    }

    fn accept(&mut self, tab: bool) {
        let q = self.query_text();
        let selected = self
            .matches
            .get(self.sel)
            .map(|&i| self.index.items[i as usize].run.clone());
        let mut calc = self.calc.take();
        let known = self.answer.clone();
        let no_qalc = self.no_qalc;
        let mut answer = |sum: &str| -> Option<String> {
            if let Some(c) = calc.take()
                && c.sum == sum
            {
                return known.clone().or_else(|| c.finish(Duration::from_secs(3)));
            }
            if known.is_some() && act::sum_text(&q) == Some(sum) {
                return known.clone();
            }
            if no_qalc {
                None
            } else {
                Calc::start(sum)?.finish(Duration::from_secs(3))
            }
        };
        let action = act::decide(
            &q,
            selected.as_deref(),
            tab,
            &self.home,
            &self.search,
            &mut answer,
        );
        self.logln(format_args!("accept {q:?}: {action:?}"));
        match action {
            Action::Run(line) => act::launch(&line),
            Action::Copy(text) => act::copy(&text),
            Action::Nothing => {}
        }
        self.close();
    }

    fn move_sel(&mut self, d: isize) {
        let n = self.matches.len();
        if n == 0 {
            return;
        }
        self.sel = self.sel.saturating_add_signed(d).min(n - 1);
        self.dirty = true;
    }

    fn list_rows(&self) -> usize {
        self.rows.saturating_sub(HEAD_ROWS)
    }

    fn word_left(&self) -> usize {
        let mut i = self.cursor;
        while i > 0 && !self.query[i - 1].is_alphanumeric() {
            i -= 1;
        }
        while i > 0 && self.query[i - 1].is_alphanumeric() {
            i -= 1;
        }
        i
    }

    fn word_right(&self) -> usize {
        let mut i = self.cursor;
        let n = self.query.len();
        while i < n && !self.query[i].is_alphanumeric() {
            i += 1;
        }
        while i < n && self.query[i].is_alphanumeric() {
            i += 1;
        }
        i
    }

    fn kill(&mut self, from: usize, to: usize) {
        if from < to {
            self.killed = self.query.drain(from..to).collect();
            self.cursor = from;
            self.query_changed();
        }
    }

    fn insert(&mut self, s: &str) {
        for c in s.chars() {
            self.query.insert(self.cursor, c);
            self.cursor += 1;
        }
        self.query_changed();
    }

    fn key(&mut self, k: Key) {
        match k {
            Key::Char(c) => self.insert(c.encode_utf8(&mut [0; 4])),
            Key::Paste(s) => self.insert(&s),
            Key::Enter => self.accept(false),
            Key::Tab => self.accept(true),
            Key::Abort => self.close(),
            Key::DeleteOrEof if self.query.is_empty() => self.close(),
            Key::DeleteOrEof | Key::Delete => {
                self.kill(self.cursor, (self.cursor + 1).min(self.query.len()));
            }
            Key::Backspace => self.kill(self.cursor.saturating_sub(1), self.cursor),
            Key::Up => self.move_sel(-1),
            Key::Down => self.move_sel(1),
            Key::PageUp => self.move_sel(-(self.list_rows().max(1) as isize)),
            Key::PageDown => self.move_sel(self.list_rows().max(1) as isize),
            Key::Left => self.cursor = self.cursor.saturating_sub(1),
            Key::Right => self.cursor = (self.cursor + 1).min(self.query.len()),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.query.len(),
            Key::WordLeft => self.cursor = self.word_left(),
            Key::WordRight => self.cursor = self.word_right(),
            Key::KillLine => self.kill(0, self.cursor),
            Key::KillWordBack => self.kill(self.word_left(), self.cursor),
            Key::KillWordFwd => self.kill(self.cursor, self.word_right()),
            Key::Yank => {
                let s = self.killed.clone();
                self.insert(&s);
            }
            Key::Redraw => {}
            Key::Click(y) => {
                let y = y as usize;
                if y >= HEAD_ROWS && self.top + y - HEAD_ROWS < self.matches.len() {
                    let i = self.top + y - HEAD_ROWS;
                    let double = self
                        .last_click
                        .is_some_and(|(t, j)| j == i && t.elapsed() < Duration::from_millis(400));
                    self.sel = i;
                    self.last_click = Some((Instant::now(), i));
                    if double {
                        self.accept(false);
                    }
                }
            }
            Key::Wheel(up) => self.move_sel(if up { -1 } else { 1 }),
            Key::Ignored => return,
        }
        self.dirty = true;
    }

    fn frame(&mut self) -> String {
        let (cols, rows) = (self.cols, self.rows);
        let list = self.list_rows();
        if self.sel < self.top {
            self.top = self.sel;
        }
        if list > 0 && self.sel >= self.top + list {
            self.top = self.sel + 1 - list;
        }
        let mut out = String::with_capacity(64 * rows + 64);
        out.push_str("\x1b[?2026h\x1b[?25l\x1b[H");
        let head = match (&self.answer, &self.path_hint) {
            (Some(a), _) => format!(" = {a}"),
            (None, Some(h)) => h.clone(),
            _ => ui::HINT.to_string(),
        };
        ui::header(&mut out, &head, cols);
        let mut col = 0;
        if rows >= 2 {
            out.push_str("\r\n");
            col = ui::prompt(&mut out, &self.query, self.cursor, cols);
        }
        if rows >= 3 {
            out.push_str("\r\n");
            ui::separator(&mut out, cols);
        }
        for r in 0..list {
            out.push_str("\r\n");
            let Some(&i) = self.matches.get(self.top + r) else {
                out.push_str("\x1b[K");
                continue;
            };
            let it = &self.index.items[i as usize];
            let hl = self.ranker.highlight(it.key.slice(..)).to_vec();
            ui::row(
                &mut out,
                it.glyph,
                &it.name,
                &hl,
                self.top + r == self.sel,
                cols,
            );
        }
        let _ = write!(out, "\x1b[{};{}H\x1b[?25h\x1b[?2026l", rows.min(2), col + 1);
        out
    }

    fn draw(&mut self, out: &mut impl Write) {
        let f = self.frame();
        let _ = out.write_all(f.as_bytes());
        let _ = out.flush();
        self.dirty = false;
    }
}

fn list() {
    let idx = Index::from_env();
    let mut out = std::io::stdout().lock();
    for it in &idx.items {
        let kind = if it.kind == Kind::App { "app" } else { "cmd" };
        let _ = writeln!(out, "{kind}\t{}  {}\t{}", it.glyph, it.name, it.run);
    }
}

fn rank(query: &str, n: usize) {
    let idx = Index::from_env();
    let mut r = Ranker::new();
    let mut m = Vec::new();
    r.rank(&idx.items, query, &mut m);
    for &i in m.iter().take(n) {
        if writeln!(std::io::stdout(), "{}", idx.items[i as usize].name).is_err() {
            return;
        }
    }
}

fn bench(query: &str) {
    let t = Instant::now();
    let mut idx = Index::from_env();
    let build = t.elapsed();
    let t = Instant::now();
    let changed = idx.refresh();
    let refresh = t.elapsed();
    let apps = idx.items.iter().filter(|i| i.kind == Kind::App).count();
    let _ = writeln!(
        std::io::stdout(),
        "index: {} items ({apps} apps): built in {} us, looked at again in {} us (changed {changed})",
        idx.items.len(),
        build.as_micros(),
        refresh.as_micros()
    );
    let mut p = Picker::new(idx);
    let mut sink = std::io::sink();
    for (n, c) in query.chars().enumerate() {
        let t = Instant::now();
        p.query.push(c);
        p.cursor += 1;
        p.rerank();
        let ranked = t.elapsed();
        let t = Instant::now();
        p.draw(&mut sink);
        let _ = writeln!(
            std::io::stdout(),
            "{:>2} {:<20} {:>5} matches: ranked in {:>6} us, frame in {:>5} us",
            n + 1,
            p.query_text(),
            p.matches.len(),
            ranked.as_micros(),
            t.elapsed().as_micros()
        );
    }
}

#[allow(clippy::too_many_lines)] // the event loop, in one piece
fn pick() -> ExitCode {
    let stdin = std::io::stdin();
    let fd = stdin.as_raw_fd();
    let Ok(raw) = sys::raw_mode(fd) else {
        eprintln!("carbonian-launcher: not a terminal\n{USAGE}");
        return ExitCode::from(2);
    };
    let mut sig = sys::signal_pipe(&[sys::SIGWINCH]).ok();
    let mut out = std::io::stdout().lock();
    // the alternate screen, the mouse (SGR) and bracketed paste, as fzf
    let _ = out.write_all(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h\x1b[?2004h");
    let t = Instant::now();
    let mut p = Picker::new(Index::from_env());
    let built = t.elapsed().as_micros();
    let n = p.index.items.len();
    p.logln(format_args!("start: {n} items in {built} us"));
    if let Some((c, r)) = sys::term_size(fd) {
        (p.cols, p.rows) = (c.into(), r.into());
    }
    p.connect_watch();
    p.draw(&mut out);
    let mut inbuf: Vec<u8> = Vec::new();
    let mut stdin = stdin.lock();
    loop {
        let mut fds = vec![sys::PollFd {
            fd,
            events: sys::POLLIN,
            revents: 0,
        }];
        let sig_at = sig.as_ref().map(|s| {
            fds.push(sys::PollFd {
                fd: s.as_raw_fd(),
                events: sys::POLLIN,
                revents: 0,
            });
            fds.len() - 1
        });
        let watch_at = p.watch.as_ref().map(|w| {
            fds.push(sys::PollFd {
                fd: w.stream.as_raw_fd(),
                events: sys::POLLIN,
                revents: 0,
            });
            fds.len() - 1
        });
        let calc_at = p.calc.as_ref().map(|c| {
            fds.push(sys::PollFd {
                fd: c.fd(),
                events: sys::POLLIN,
                revents: 0,
            });
            fds.len() - 1
        });
        let timeout = p.retry_at.map_or(-1, |t| {
            i32::try_from(t.saturating_duration_since(Instant::now()).as_millis())
                .unwrap_or(i32::MAX)
        });
        match sys::wait(&mut fds, timeout) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
        if fds[0].revents & sys::POLLIN != 0 {
            let t = Instant::now();
            let mut b = [0u8; 4096];
            match stdin.read(&mut b) {
                Ok(0) | Err(_) => break,
                Ok(n) => inbuf.extend_from_slice(&b[..n]),
            }
            let (ks, used) = keys::parse(&inbuf, true);
            inbuf.drain(..used);
            for k in ks {
                p.key(k);
            }
            if p.dirty {
                p.draw(&mut out);
                let us = t.elapsed().as_micros();
                let n = p.matches.len();
                p.logln(format_args!("key: {us} us to the frame ({n} matches)"));
            }
        } else if fds[0].revents & (sys::POLLHUP | sys::POLLERR) != 0 {
            break; // the terminal is gone
        }
        if let Some(i) = sig_at
            && fds[i].revents != 0
        {
            let mut b = [0u8; 64];
            if let Some(s) = &mut sig {
                while matches!(s.read(&mut b), Ok(n) if n > 0) {}
            }
            if let Some((c, r)) = sys::term_size(fd) {
                (p.cols, p.rows) = (c.into(), r.into());
            }
            p.dirty = true;
        }
        if let Some(i) = watch_at
            && fds[i].revents != 0
            && let Some(w) = &mut p.watch
        {
            match w.read() {
                Ok(Some(line)) => {
                    let t = Instant::now();
                    p.set_open(act::launcher_open(&line));
                    if p.dirty {
                        p.draw(&mut out);
                    }
                    let us = t.elapsed().as_micros();
                    p.logln(format_args!("state {line:?}: {us} us"));
                }
                Ok(None) => {}
                Err(()) => {
                    // the compositor went (a restart): connect again in a second
                    p.watch = None;
                    p.retry_gap = Duration::from_secs(1);
                    p.retry_at = Some(Instant::now() + p.retry_gap);
                }
            }
        }
        if let Some(i) = calc_at
            && fds[i].revents != 0
            && let Some(c) = &mut p.calc
            && let Some(a) = c.read()
        {
            p.calc = None;
            p.answer = a;
            p.dirty = true;
        }
        if p.retry_at.is_some_and(|t| Instant::now() >= t) {
            p.connect_watch();
        }
        if p.dirty {
            p.draw(&mut out);
        }
    }
    let _ = out.write_all(b"\x1b[?2004l\x1b[?1006l\x1b[?1000l\x1b[?1049l");
    let _ = out.flush();
    drop(raw);
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => pick(),
        Some("--list") => {
            list();
            ExitCode::SUCCESS
        }
        Some("--rank") if args.len() >= 2 => {
            rank(
                &args[1],
                args.get(2).and_then(|n| n.parse().ok()).unwrap_or(20),
            );
            ExitCode::SUCCESS
        }
        Some("--bench") if args.len() >= 2 => {
            bench(&args[1]);
            ExitCode::SUCCESS
        }
        Some("--version") => {
            println!("carbonian-launcher {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
