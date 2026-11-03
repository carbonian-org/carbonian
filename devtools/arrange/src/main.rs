//! carbonian-arrange: the screens as rectangles in the terminal, dragged with the mouse (or a finger on a touch screen) where they should be, as in GNOME's and
//! Windows' display settings. It draws what `carbonian-ctl display layout` says, snaps a dragged screen to the edges of the others, never lets two overlap, and
//! applies the place on release with `carbonian-ctl display place NAME X Y` (the shell keeps it in ~/.config/carbonian/positions).
//!
//!   drag     move a screen          p   make the selected screen the main one
//!   click    select a screen        d   forget the selected screen's place (back to the automatic one)
//!   r        read the layout again  q   quit
//!
//! No crates: the terminal is put in raw mode with `stty`, the size is read with ioctl, the mouse comes as SGR reports (CSI < b ; x ; y M|m).
mod gui;

use std::io::{Read, Write};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Screen {
    name: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    primary: bool,
    virt: bool,
}

impl Screen {
    fn right(&self) -> i32 {
        self.x + self.w
    }
    fn bottom(&self) -> i32 {
        self.y + self.h
    }
}

// ---- the geometry: snapping, overlaps, staying connected (tested below) ----

const SNAP: i32 = 60; // pixels: how near an edge pulls a dragged screen

fn overlaps(a: &Screen, b: &Screen) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

/// Two screens share a border (touch, with some length in common): the pointer can cross there.
fn touches(a: &Screen, b: &Screen) -> bool {
    let vertical = (a.right() == b.x || b.right() == a.x) && a.y < b.bottom() && a.bottom() > b.y;
    let horizontal = (a.bottom() == b.y || b.bottom() == a.y) && a.x < b.right() && a.right() > b.x;
    vertical || horizontal
}

fn nearest(v: i32, cands: &[i32]) -> Option<i32> {
    cands.iter().copied().filter(|c| (c - v).abs() <= SNAP).min_by_key(|c| (c - v).abs())
}

/// Every screen touches another, edge to edge, all in one piece: the pointer reaches each of them.
pub(crate) fn connected(screens: &[Screen]) -> bool {
    if screens.len() <= 1 {
        return true;
    }
    let mut seen = vec![false; screens.len()];
    let mut stack = vec![0usize];
    seen[0] = true;
    let mut n = 0;
    while let Some(i) = stack.pop() {
        n += 1;
        for j in 0..screens.len() {
            if !seen[j] && touches(&screens[i], &screens[j]) {
                seen[j] = true;
                stack.push(j);
            }
        }
    }
    n == screens.len()
}

/// The layout with one screen moved
pub(crate) fn moved(screens: &[Screen], i: usize, x: i32, y: i32) -> Vec<Screen> {
    let mut v = screens.to_vec();
    v[i].x = x;
    v[i].y = y;
    v
}

/// Where a screen dropped at (x, y) ends up among the others: pulled to their edges, pushed out of any it overlaps, joined to the nearest if it is alone.
pub(crate) fn settle(dragged: &Screen, x: i32, y: i32, others: &[Screen]) -> (i32, i32) {
    let (mut x, mut y) = (x, y);
    let (w, h) = (dragged.w, dragged.h);
    // 1. edges: next to another's (right to its left, left to its right, same for top and bottom) or lined up with it
    let xc: Vec<i32> = others.iter().flat_map(|o| [o.right(), o.x - w, o.x, o.right() - w]).collect();
    let yc: Vec<i32> = others.iter().flat_map(|o| [o.bottom(), o.y - h, o.y, o.bottom() - h]).collect();
    if let Some(c) = nearest(x, &xc) {
        x = c;
    }
    if let Some(c) = nearest(y, &yc) {
        y = c;
    }
    // 2. never on top of another: out by the shortest way
    for _ in 0..others.len() + 1 {
        let me = Screen { x, y, ..dragged.clone() };
        let Some(o) = others.iter().find(|o| overlaps(&me, o)) else { break };
        let opts = [(o.x - w, y, (x - (o.x - w)).abs()), (o.right(), y, (x - o.right()).abs()), (x, o.y - h, (y - (o.y - h)).abs()), (x, o.bottom(), (y - o.bottom()).abs())];
        let best = opts.iter().min_by_key(|t| t.2).unwrap();
        x = best.0;
        y = best.1;
    }
    // 3. a screen that touches none is no place the pointer can reach: it joins the nearest, on the side that faces it
    let me = Screen { x, y, ..dragged.clone() };
    if !others.is_empty() && !others.iter().any(|o| touches(&me, o)) {
        let (cx, cy) = (x + w / 2, y + h / 2);
        let o = others.iter().min_by_key(|o| {
            let (ox, oy) = (o.x + o.w / 2, o.y + o.h / 2);
            ((ox - cx) as i64).pow(2) + ((oy - cy) as i64).pow(2)
        }).unwrap();
        let (dx, dy) = ((cx - (o.x + o.w / 2)) as f64 / o.w.max(1) as f64, (cy - (o.y + o.h / 2)) as f64 / o.h.max(1) as f64);
        if dx.abs() >= dy.abs() {
            x = if dx > 0.0 { o.right() } else { o.x - w };
            y = y.clamp(o.y - h + 1, o.bottom() - 1);
        } else {
            y = if dy > 0.0 { o.bottom() } else { o.y - h };
            x = x.clamp(o.x - w + 1, o.right() - 1);
        }
    }
    (x, y)
}

// ---- the shell ----

pub(crate) fn ctl(args: &[&str]) -> String {
    match Command::new("carbonian-ctl").args(args).stderr(Stdio::null()).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(_) => "error: carbonian-ctl not found".into(),
    }
}

pub(crate) fn read_layout() -> Vec<Screen> {
    let mut v = Vec::new();
    for l in ctl(&["display", "layout"]).lines() {
        let t: Vec<&str> = l.split_whitespace().collect();
        if t.len() >= 7 && t[0] == "screen" {
            let n = |i: usize| t[i].parse::<i32>().unwrap_or(0);
            v.push(Screen { name: t[1].into(), x: n(2), y: n(3), w: n(4), h: n(5), primary: t[6] == "primary", virt: t.get(7) == Some(&"virtual") });
        }
    }
    v
}

// ---- the terminal ----

#[repr(C)]
#[derive(Default)]
struct Winsize {
    row: u16,
    col: u16,
    x: u16,
    y: u16,
}

unsafe extern "C" {
    fn ioctl(fd: i32, req: u64, ...) -> i32;
    fn poll(fds: *mut PollFd, n: u64, timeout: i32) -> i32;
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

fn term_size() -> (usize, usize) {
    let mut ws = Winsize::default();
    unsafe { ioctl(1, 0x5413, &mut ws) };
    if ws.col == 0 { (80, 24) } else { (ws.col as usize, ws.row as usize) }
}

fn stty(args: &[&str]) -> String {
    Command::new("stty").args(args).stdin(Stdio::inherit()).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

struct Term {
    saved: String,
}

impl Term {
    fn new() -> Term {
        let saved = stty(&["-g"]);
        stty(&["raw", "-echo"]);
        print!("\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1002h\x1b[?1006h");
        let _ = std::io::stdout().flush();
        Term { saved }
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        print!("\x1b[?1006l\x1b[?1002l\x1b[?1000l\x1b[?25h\x1b[?1049l");
        let _ = std::io::stdout().flush();
        if !self.saved.is_empty() {
            stty(&[&self.saved]);
        }
    }
}

enum Ev {
    Press(usize, usize),
    Drag(usize, usize),
    Release(usize, usize),
    Key(u8),
    Tick,
}

/// One event from stdin: waits up to 250 ms (the size is looked at again then).
fn next_event(buf: &mut Vec<u8>) -> Ev {
    let mut pf = PollFd { fd: 0, events: 1, revents: 0 };
    if unsafe { poll(&mut pf, 1, 250) } <= 0 && buf.is_empty() {
        return Ev::Tick;
    }
    let mut tmp = [0u8; 256];
    if let Ok(n) = std::io::stdin().read(&mut tmp) {
        if n == 0 {
            return Ev::Key(b'q');
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    // a mouse report: ESC [ < b ; x ; y (M|m)
    if buf.starts_with(b"\x1b[<") {
        if let Some(end) = buf.iter().position(|&c| c == b'M' || c == b'm') {
            let body = String::from_utf8_lossy(&buf[3..end]).to_string();
            let press = buf[end] == b'M';
            buf.drain(..=end);
            let p: Vec<usize> = body.split(';').filter_map(|s| s.parse().ok()).collect();
            if p.len() == 3 {
                let (b, x, y) = (p[0], p[1].saturating_sub(1), p[2].saturating_sub(1));
                if b & 64 != 0 {
                    return Ev::Tick; // the wheel
                }
                return if !press { Ev::Release(x, y) } else if b & 32 != 0 { Ev::Drag(x, y) } else if b & 3 == 0 { Ev::Press(x, y) } else { Ev::Tick };
            }
        } else if buf.len() < 32 {
            return Ev::Tick; // the rest of the report has not come yet
        }
        buf.clear();
        return Ev::Tick;
    }
    if buf.first() == Some(&0x1b) && buf.len() == 1 {
        buf.clear();
        return Ev::Key(b'q');
    }
    let c = buf.remove(0);
    if c == 0x1b {
        buf.clear();
    }
    Ev::Key(c)
}

// ---- the picture ----

pub(crate) const COLORS: [(u8, u8, u8); 6] = [(70, 110, 160), (160, 100, 70), (80, 140, 100), (140, 90, 150), (150, 140, 70), (90, 140, 150)];

pub(crate) struct View {
    ox: i32,
    oy: i32,
    s: f64,  // world pixels per unit across: a column in the character mode, a pixel of the picture in the pixel mode
    ys: f64, // a unit down is this many across (2: a character cell is twice as tall as wide; 1: pixels)
    cols: usize,
    rows: usize,
}

/// `cols` x `rows` units of room (the last rows are the text lines)
pub(crate) fn fit(screens: &[Screen], cols: usize, rows: usize, ys: f64, text_rows: usize) -> View {
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    let mut big = 0;
    for s in screens {
        x0 = x0.min(s.x);
        y0 = y0.min(s.y);
        x1 = x1.max(s.right());
        y1 = y1.max(s.bottom());
        big = big.max(s.w).max(s.h);
    }
    if screens.is_empty() {
        return View { ox: 0, oy: 0, s: 40.0, ys, cols, rows };
    }
    // room around them to drag a screen to any side
    let (mx, my) = (big * 3 / 4, big * 3 / 4);
    let (w, h) = ((x1 - x0 + 2 * mx) as f64, (y1 - y0 + 2 * my) as f64);
    let area_rows = rows.saturating_sub(text_rows).max(4);
    let s = (w / cols as f64).max(h / (area_rows as f64 * ys)).max(1.0);
    let (cw, ch) = (w / s, h / (s * ys));
    View { ox: x0 - mx - ((cols as f64 - cw) / 2.0 * s) as i32, oy: y0 - my - ((area_rows as f64 - ch) / 2.0 * s * ys) as i32, s, ys, cols, rows }
}

impl View {
    fn to_cell(&self, x: i32, y: i32) -> (i32, i32) {
        (((x - self.ox) as f64 / self.s).round() as i32, ((y - self.oy) as f64 / (self.s * self.ys)).round() as i32)
    }
    fn to_world(&self, cx: i32, cy: i32) -> (i32, i32) {
        ((cx as f64 * self.s) as i32 + self.ox, (cy as f64 * self.s * 2.0) as i32 + self.oy)
    }
}

fn draw(screens: &[Screen], view: &View, selected: Option<usize>, dragged: Option<(usize, i32, i32)>, status: &str) {
    let (cols, rows) = (view.cols, view.rows);
    let mut grid: Vec<Vec<(char, (u8, u8, u8), (u8, u8, u8))>> = vec![vec![(' ', (200, 200, 200), (16, 18, 22)); cols]; rows];
    let order: Vec<usize> = (0..screens.len()).filter(|&i| Some(i) != dragged.map(|d| d.0)).chain(dragged.map(|d| d.0)).collect();
    for i in order {
        let s = &screens[i];
        let (x, y) = dragged.filter(|d| d.0 == i).map(|d| (d.1, d.2)).unwrap_or((s.x, s.y));
        let (x0, y0) = view.to_cell(x, y);
        let (x1, y1) = view.to_cell(x + s.w, y + s.h);
        let (r, g, b) = COLORS[i % COLORS.len()];
        let lit = Some(i) == selected || dragged.map(|d| d.0) == Some(i);
        let bg = if lit { (r.saturating_add(60), g.saturating_add(60), b.saturating_add(60)) } else { (r, g, b) };
        for cy in y0.max(0)..y1.min(rows as i32 - 2) {
            for cx in x0.max(0)..x1.min(cols as i32) {
                let edge = cx == x0 || cx == x1 - 1 || cy == y0 || cy == y1 - 1;
                grid[cy as usize][cx as usize] = (' ', (255, 255, 255), if edge && lit { (255, 255, 255) } else if edge { (r / 2, g / 2, b / 2) } else { bg });
            }
        }
        let label = format!("{}{}{}", if s.primary { "* " } else { "" }, s.name, if s.virt { " (extra)" } else { "" });
        let size = format!("{}x{}", s.w, s.h);
        let mid = (y0 + y1) / 2;
        for (k, text) in [label, size].iter().enumerate() {
            let cy = mid - 1 + k as i32;
            let cx = (x0 + x1) / 2 - text.chars().count() as i32 / 2;
            for (j, ch) in text.chars().enumerate() {
                let px = cx + j as i32;
                if cy > y0 && cy < y1 - 1 && px > x0 && px < x1 - 1 && px >= 0 && (px as usize) < cols && cy >= 0 && (cy as usize) < rows {
                    grid[cy as usize][px as usize].0 = ch;
                    grid[cy as usize][px as usize].1 = if lit { (0, 0, 0) } else { (255, 255, 255) };
                }
            }
        }
    }
    let mut out = String::from("\x1b[H");
    for (ri, row) in grid.iter().enumerate() {
        if ri >= rows - 2 {
            break;
        }
        for (ch, fg, bg) in row {
            out.push_str(&format!("\x1b[38;2;{};{};{};48;2;{};{};{}m{}", fg.0, fg.1, fg.2, bg.0, bg.1, bg.2, ch));
        }
        out.push_str("\x1b[0m\r\n");
    }
    let help = "drag: move   click: select   p: main   d: automatic place   r: reload   q: quit";
    out.push_str(&format!("\x1b[{};1H\x1b[0;2m{:<width$}\x1b[0m", rows - 1, help, width = cols));
    out.push_str(&format!("\x1b[{};1H\x1b[0;1m{:<width$}\x1b[0m", rows, status, width = cols));
    print!("{out}");
    let _ = std::io::stdout().flush();
}

// ---- the pixel mode: the same picture as a sixel image, drawn with a console font ----

pub(crate) struct Font {
    data: &'static [u8],
    w: usize,
    h: usize,
    bpr: usize,
    csize: usize,
    head: usize,
    count: usize,
}

impl Font {
    fn parse(data: &'static [u8]) -> Font {
        let u32at = |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as usize;
        if data[..4] == [0x72, 0xb5, 0x4a, 0x86] {
            let (head, count, csize, h, w) = (u32at(8), u32at(16), u32at(20), u32at(24), u32at(28));
            Font { data, w, h, bpr: w.div_ceil(8), csize, head, count }
        } else {
            let csize = data[3] as usize; // PSF1: 8 wide
            Font { data, w: 8, h: csize, bpr: 1, csize, head: 4, count: if data[2] & 1 != 0 { 512 } else { 256 } }
        }
    }
}

static FONT_BIG: &[u8] = include_bytes!("../fonts/Lat15-TerminusBold20x10.psf");
static FONT_SMALL: &[u8] = include_bytes!("../fonts/Lat15-Terminus16.psf");

pub(crate) struct Canvas {
    w: usize,
    h: usize,
    buf: Vec<u8>,
    scale: i32, // text is drawn this many times larger (a big window, a touch screen)
}

pub(crate) type Rgb = (u8, u8, u8);

impl Canvas {
    fn new(w: usize, h: usize, bg: Rgb) -> Canvas {
        let mut buf = Vec::with_capacity(w * h * 3);
        for _ in 0..w * h {
            buf.extend_from_slice(&[bg.0, bg.1, bg.2]);
        }
        Canvas { w, h, buf, scale: 1 }
    }
    fn put(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let i = (y as usize * self.w + x as usize) * 3;
            self.buf[i] = c.0;
            self.buf[i + 1] = c.1;
            self.buf[i + 2] = c.2;
        }
    }
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb) {
        for y in y0.max(0)..y1.min(self.h as i32) {
            for x in x0.max(0)..x1.min(self.w as i32) {
                self.put(x, y, c);
            }
        }
    }
    fn border(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, t: i32, c: Rgb) {
        self.fill(x0, y0, x1, y0 + t, c);
        self.fill(x0, y1 - t, x1, y1, c);
        self.fill(x0, y0, x0 + t, y1, c);
        self.fill(x1 - t, y0, x1, y1, c);
    }
    fn text_width(&self, f: &Font, s: &str) -> i32 {
        (s.chars().count() * f.w) as i32 * self.scale
    }
    fn text(&mut self, f: &Font, x: i32, y: i32, s: &str, c: Rgb) {
        let sc = self.scale;
        for (k, ch) in s.chars().enumerate() {
            let idx = if (ch as usize) < f.count.min(256) { ch as usize } else { b'?' as usize };
            let g = f.head + idx * f.csize;
            for row in 0..f.h {
                for col in 0..f.w {
                    if f.data[g + row * f.bpr + col / 8] & (0x80 >> (col % 8)) != 0 {
                        self.fill(x + (k * f.w + col) as i32 * sc, y + row as i32 * sc, x + (k * f.w + col) as i32 * sc + sc, y + row as i32 * sc + sc, c);
                    }
                }
            }
        }
    }
}

/// The picture of the layout. `dragged`: the screen being moved, at its place right now.
pub(crate) fn render(screens: &[Screen], view: &View, selected: Option<usize>, dragged: Option<(usize, i32, i32)>, w: usize, h: usize, scale: i32) -> Canvas {
    let big = Font::parse(FONT_BIG);
    let small = Font::parse(FONT_SMALL);
    let mut c = Canvas::new(w, h, (18, 20, 26));
    c.scale = scale;
    // a faint grid, 1000 world pixels apart
    let step = (1000.0 / view.s) as i32;
    if step > 8 {
        let (gx, gy) = (((-view.ox) as f64 / view.s) as i32 % step, ((-view.oy) as f64 / (view.s * view.ys)) as i32 % step);
        let mut x = gx.rem_euclid(step);
        while x < w as i32 {
            c.fill(x, 0, x + 1, h as i32, (28, 31, 38));
            x += step;
        }
        let mut y = gy.rem_euclid(step);
        while y < h as i32 {
            c.fill(0, y, w as i32, y + 1, (28, 31, 38));
            y += step;
        }
    }
    let order: Vec<usize> = (0..screens.len()).filter(|&i| Some(i) != dragged.map(|d| d.0)).chain(dragged.map(|d| d.0)).collect();
    for i in order {
        let s = &screens[i];
        let (x, y) = dragged.filter(|d| d.0 == i).map(|d| (d.1, d.2)).unwrap_or((s.x, s.y));
        let (x0, y0) = view.to_cell(x, y);
        let (x1, y1) = view.to_cell(x + s.w, y + s.h);
        let (r, g, b) = COLORS[i % COLORS.len()];
        let lit = Some(i) == selected || dragged.map(|d| d.0) == Some(i);
        let fill = if lit { (r.saturating_add(40), g.saturating_add(40), b.saturating_add(40)) } else { (r, g, b) };
        c.fill(x0 + 3, y0 + 3, x1 + 3, y1 + 3, (10, 11, 14)); // a shadow
        c.fill(x0, y0, x1, y1, fill);
        c.border(x0, y0, x1, y1, if lit { 3 } else { 2 }, if lit { (255, 255, 255) } else { (r.saturating_add(90), g.saturating_add(90), b.saturating_add(90)) });
        // a bar on the top edge of the main screen
        if s.primary {
            c.fill(x0 + 3, y0 + 3, x1 - 3, y0 + 9, (255, 255, 255));
        }
        let size = format!("{}x{}{}", s.w, s.h, if s.primary { " main" } else { "" });
        let inner = (x1 - x0 - 12).max(0);
        // the name in the big font when it fits, else in the small one, else cut: never past the box
        let fit_text = |f: &Font, t: &str| -> String {
            let max = (inner / (f.w as i32 * scale)).max(0) as usize;
            if t.chars().count() <= max { t.to_string() } else if max > 1 { t.chars().take(max - 1).collect::<String>() + "~" } else { String::new() }
        };
        let name = &s.name;
        let f1 = if c.text_width(&big, name) <= inner { &big } else { &small };
        let name = fit_text(f1, name);
        let size = fit_text(&small, &size);
        let cx = (x0 + x1) / 2;
        let cy = (y0 + y1) / 2;
        let (h1, hs) = (f1.h as i32 * scale, small.h as i32 * scale);
        if y1 - y0 > 2 * h1 + 8 && !name.is_empty() {
            let (w1, ws) = (c.text_width(f1, &name), c.text_width(&small, &size));
            c.text(f1, cx - w1 / 2, cy - h1 - 1, &name, (255, 255, 255));
            c.text(&small, cx - ws / 2, cy + 4, &size, (225, 230, 240));
        } else if y1 - y0 > hs + 6 && !name.is_empty() {
            let one = fit_text(&small, &s.name);
            let wo = c.text_width(&small, &one);
            c.text(&small, cx - wo / 2, cy - hs / 2, &one, (255, 255, 255));
        }
    }
    c
}

/// Whether the terminal draws sixel: the answer to a device attributes request carries 4.
fn terminal_has_sixel() -> bool {
    print!("\x1b[c");
    let _ = std::io::stdout().flush();
    let mut pf = PollFd { fd: 0, events: 1, revents: 0 };
    let mut got = Vec::new();
    for _ in 0..4 {
        if unsafe { poll(&mut pf, 1, 150) } <= 0 {
            break;
        }
        let mut tmp = [0u8; 128];
        if let Ok(n) = std::io::stdin().read(&mut tmp) {
            got.extend_from_slice(&tmp[..n]);
        }
        if got.contains(&b'c') {
            break;
        }
    }
    let s = String::from_utf8_lossy(&got).to_string();
    s.split(['?', ';', 'c']).any(|t| t == "4")
}

/// The size of a character cell in pixels: the terminal's own report, else 10x20.
fn cell_px(cols: usize, rows: usize) -> (usize, usize) {
    let mut ws = Winsize::default();
    unsafe { ioctl(1, 0x5413, &mut ws) };
    if ws.x > 0 && ws.y > 0 && cols > 0 && rows > 0 {
        (((ws.x as usize) / cols).max(4), ((ws.y as usize) / rows).max(8))
    } else {
        (10, 20)
    }
}

fn show_pixels(screens: &[Screen], view: &View, selected: Option<usize>, dragged: Option<(usize, i32, i32)>, status: &str, cell: (usize, usize)) {
    let (cols, rows) = (view.cols / cell.0, view.rows / cell.1 + 2); // the view is in pixels; the terminal is in cells
    let canvas = render(screens, view, selected, dragged, view.cols, view.rows, 1);
    let idx = carbonian_sixel::quantize(&canvas.buf, canvas.w, canvas.h, 64, 0.001);
    let sixel = carbonian_sixel::encode(&idx);
    let mut out = Vec::with_capacity(sixel.len() + 400);
    out.extend_from_slice(b"\x1b[?80h\x1b[H");
    out.extend_from_slice(&sixel);
    let help = "drag: move   click: select   p: main   d: automatic place   r: reload   q: quit";
    out.extend_from_slice(format!("\x1b[{};1H\x1b[0;2m{:<w$}\x1b[0m\x1b[{};1H\x1b[0;1m{:<w$}\x1b[0m", rows - 1, help, rows, status, w = cols).as_bytes());
    let _ = std::io::stdout().write_all(&out);
    let _ = std::io::stdout().flush();
}

fn main() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // give the terminal back first (the mouse reports, the alternate screen), then say what happened
        print!("\x1b[?1006l\x1b[?1002l\x1b[?1000l\x1b[?25h\x1b[?1049l");
        let _ = std::io::stdout().flush();
        stty(&["sane"]);
        default_hook(info);
    }));
    let text_only = std::env::args().any(|a| a == "--text" || a == "--tui");
    if !text_only && !std::env::args().any(|a| a == "--preview") && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        std::process::exit(gui::run());
    }
    let mut screens = read_layout();
    if screens.is_empty() {
        eprintln!("carbonian-arrange: no screens from carbonian-ctl display layout (is the shell running?)");
        std::process::exit(1);
    }
    // --preview FILE.ppm [COLSxROWS]: the picture as a file, for a look without a terminal
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--preview") {
        let (c, r) = args.get(i + 2).and_then(|s| s.split_once('x')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((174usize, 19usize));
        let (w, h) = (c * 10, (r - 2) * 20 - 4);
        let view = fit(&screens, w, h, 1.0, 0);
        let canvas = render(&screens, &view, Some(0), None, w, h, 1);
        let mut out = format!("P6\n{} {}\n255\n", w, h).into_bytes();
        out.extend_from_slice(&canvas.buf);
        let _ = std::fs::write(args.get(i + 1).map(String::as_str).unwrap_or("arrange.ppm"), out);
        return;
    }
    let _term = Term::new();
    let pixels = !text_only && terminal_has_sixel();
    let mut buf: Vec<u8> = Vec::new();
    let mut selected: Option<usize> = None;
    let mut drag: Option<(usize, i32, i32, i32, i32)> = None; // screen, grab offset in pixels (dx, dy), current position (x, y)
    let mut status = String::from(if pixels { "drag a screen to where it is on your desk" } else { "drag a screen to where it is on your desk (no sixel here: the character mode)" });
    let (mut cols, mut rows) = term_size();
    let mut cell = cell_px(cols, rows);
    // the view: in pixels (the picture) or in cells (the characters)
    let make_view = |screens: &[Screen], cols: usize, rows: usize, cell: (usize, usize)| {
        if pixels { fit(screens, cols * cell.0, (rows.saturating_sub(2)) * cell.1 - 4, 1.0, 0) } else { fit(screens, cols, rows, 2.0, 3) }
    };
    let mut view = make_view(&screens, cols, rows, cell);
    let mut dirty = true;
    let mut last_draw = std::time::Instant::now() - std::time::Duration::from_secs(1);
    // an event position (a cell) in the view's units
    let unit = |cx: usize, cy: usize, cell: (usize, usize)| if pixels { (cx * cell.0 + cell.0 / 2, cy * cell.1 + cell.1 / 2) } else { (cx, cy) };
    loop {
        if dirty && last_draw.elapsed() >= std::time::Duration::from_millis(40) {
            let cur = drag.map(|d| (d.0, d.3, d.4));
            if pixels {
                show_pixels(&screens, &view, selected, cur, &status, cell);
            } else {
                draw(&screens, &view, selected, cur, &status);
            }
            dirty = false;
            last_draw = std::time::Instant::now();
        }
        match next_event(&mut buf) {
            Ev::Tick => {
                let sz = term_size();
                if sz != (cols, rows) {
                    (cols, rows) = sz;
                    cell = cell_px(cols, rows);
                    view = make_view(&screens, cols, rows, cell);
                    print!("\x1b[2J");
                    dirty = true;
                }
            }
            Ev::Press(cx, cy) => {
                let (ux, uy) = unit(cx, cy, cell);
                let (wx, wy) = view.to_world(ux as i32, uy as i32);
                if let Some(i) = screens.iter().rposition(|s| wx >= s.x && wx < s.right() && wy >= s.y && wy < s.bottom()) {
                    selected = Some(i);
                    drag = Some((i, wx - screens[i].x, wy - screens[i].y, screens[i].x, screens[i].y));
                } else {
                    selected = None;
                }
                dirty = true;
            }
            Ev::Drag(cx, cy) => {
                if let Some(d) = drag.as_mut() {
                    let (ux, uy) = unit(cx, cy, cell);
                    let (wx, wy) = view.to_world(ux as i32, uy as i32);
                    let others: Vec<Screen> = screens.iter().enumerate().filter(|(i, _)| *i != d.0).map(|(_, s)| s.clone()).collect();
                    let (x, y) = settle(&screens[d.0], wx - d.1, wy - d.2, &others);
                    if (d.3, d.4) != (x, y) {
                        d.3 = x;
                        d.4 = y;
                        dirty = true;
                    }
                }
            }
            Ev::Release(..) => {
                if let Some((i, _, _, x, y)) = drag.take() {
                    if (x, y) != (screens[i].x, screens[i].y) && !connected(&moved(&screens, i, x, y)) {
                        status = "not there: a screen would be left that the mouse cannot reach".into();
                    } else if (x, y) != (screens[i].x, screens[i].y) {
                        let r = ctl(&["display", "place", &screens[i].name.clone(), &x.to_string(), &y.to_string()]);
                        status = if r == "ok" { format!("{} placed at {},{}", screens[i].name, x, y) } else { r };
                        let name = screens[i].name.clone();
                        screens = read_layout();
                        selected = screens.iter().position(|s| s.name == name);
                    }
                    dirty = true;
                }
            }
            Ev::Key(b'q') | Ev::Key(3) => break,
            Ev::Key(b'r') => {
                screens = read_layout();
                view = make_view(&screens, cols, rows, cell);
                status = "layout read again".into();
                dirty = true;
            }
            Ev::Key(b'p') => {
                if let Some(i) = selected {
                    let r = ctl(&["display", "primary", &screens[i].name.clone()]);
                    status = if r.starts_with("ok") { format!("{} is the main screen now", screens[i].name) } else { r };
                    screens = read_layout();
                    dirty = true;
                }
            }
            Ev::Key(b'd') => {
                if let Some(i) = selected {
                    let r = ctl(&["display", "place", &screens[i].name.clone(), "auto"]);
                    status = if r == "ok" { format!("{}: automatic place", screens[i].name) } else { r };
                    screens = read_layout();
                    view = make_view(&screens, cols, rows, cell);
                    dirty = true;
                }
            }
            Ev::Key(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(name: &str, x: i32, y: i32, w: i32, h: i32) -> Screen {
        Screen { name: name.into(), x, y, w, h, primary: false, virt: false }
    }

    #[test]
    fn snaps_to_an_edge() {
        let main = s("a", 0, 0, 1920, 1080);
        let d = s("b", 0, 0, 2000, 1200);
        assert_eq!(settle(&d, 1950, 20, &[main.clone()]), (1920, 0)); // next to it, tops lined up
        assert_eq!(settle(&d, -1990, -30, &[main]), (-2000, 0));
    }

    #[test]
    fn never_overlaps() {
        let main = s("a", 0, 0, 1920, 1080);
        let d = s("b", 0, 0, 1000, 1000);
        let (x, y) = settle(&d, 1500, 300, &[main.clone()]);
        let me = Screen { x, y, ..d };
        assert!(!overlaps(&me, &main), "{x},{y}");
    }

    #[test]
    fn joins_when_far() {
        let main = s("a", 0, 0, 1920, 1080);
        let d = s("b", 0, 0, 1000, 1000);
        let (x, y) = settle(&d, 5000, 200, &[main.clone()]);
        assert!(touches(&Screen { x, y, ..d }, &main), "{x},{y}");
    }

    #[test]
    fn draws_without_panic() {
        let v = vec![s("eDP-1", 0, 0, 1920, 1080), s("a", 1920, 0, 1080, 2400), s("tablet", -2000, 0, 2000, 1200)];
        for (cols, rows) in [(174, 19), (80, 24), (20, 6), (300, 80)] {
            let view = fit(&v, cols, rows, 2.0, 3);
            draw(&v, &view, Some(1), Some((2, -2000, 100)), "status");
        }
    }

    #[test]
    fn renders_pixels_without_panic() {
        let v = vec![s("eDP-1", 0, 0, 1920, 1080), s("a", 1920, 0, 1080, 2400), s("tablet", -2000, 0, 2000, 1200)];
        for (w, h) in [(1740, 340), (800, 400), (200, 100)] {
            let view = fit(&v, w, h, 1.0, 0);
            let c = render(&v, &view, Some(0), Some((1, 1920, 50)), w, h, 1);
            assert_eq!(c.buf.len(), w * h * 3);
            let idx = carbonian_sixel::quantize(&c.buf, c.w, c.h, 64, 0.001);
            assert!(carbonian_sixel::encode(&idx).starts_with(b"\x1bP"));
        }
    }

    #[test]
    fn a_bridge_cannot_leave() {
        let a = s("a", 0, 0, 1920, 1080);
        let b = s("b", 1920, 0, 1080, 2400);
        let c = s("c", 3000, 0, 1000, 1000);
        let v = vec![a, b, c];
        assert!(connected(&v));
        assert!(!connected(&moved(&v, 1, 1920, 5000)), "the bridge moved away");
        assert!(connected(&moved(&v, 2, 3000, 1400)));
    }

    #[test]
    fn below_and_aligned() {
        let main = s("a", 0, 0, 1920, 1080);
        let d = s("b", 0, 0, 1000, 700);
        assert_eq!(settle(&d, 20, 1100, &[main]), (0, 1080));
    }
}
