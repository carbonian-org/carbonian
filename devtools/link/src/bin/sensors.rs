//! carbonian-sensors: every sensor of an Android device on the cable, live, at once.
//!
//!   carbonian-sensors [ID] [--hz N]
//!
//! It asks carbonian-linkd for the device's sensors (`ctl ID info`) and opens one `stream ID sensor NAME HZ` for each, in a thread
//! of its own, so they all run in parallel; the list shows them by their nature (motion, light, proximity and touch, activity, the
//! maker's own), each with its last values in its units, the samples a second it really gets and how long ago the last one came. A
//! sensor that reports only on a change (light, proximity, steps) shows its last value until the next. Leaving (q, Ctrl-C) closes the
//! streams: the daemon switches each sensor off on the device when its last client goes. Without ID: the first device with sensors.
//! Keys: q quit, j/k or the arrows scroll, g/G the top/the end.
//!
//! The touches come first, kept at the top: the app is told `touch on` and `events ID t` brings every finger (`t down|move|up|cancel
//! ID X Y`, X and Y from 0 to 1 of the app's window); the fingers down now, where (also in the device's pixels), for how long, and the
//! last events. Leaving says `touch off`, unless the device is a screen of the shell right now (carbonian-screend needs its touches).
//!
//! For now a list; a view per nature (a level for the accelerometer, a compass for the magnetometer, a meter for the light) is next.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn socket() -> String {
    std::env::var("CARBONIAN_LINK_SOCK").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
        let dir = std::env::var("XDG_RUNTIME_DIR").ok().filter(|s| !s.is_empty());
        // SAFETY: getuid cannot fail.
        format!("{}/carbonian/link.sock", dir.unwrap_or_else(|| format!("/run/user/{}", unsafe { libc::getuid() })))
    })
}

/// One request to the daemon and its lines to `end` (or the first line when it does not end with `end`).
fn ask(request: &str) -> Result<Vec<String>, String> {
    let mut s = UnixStream::connect(socket()).map_err(|e| format!("carbonian-linkd is not running ({e})"))?;
    s.set_read_timeout(Some(Duration::from_secs(8))).ok();
    writeln!(s, "{request}").map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    for l in BufReader::new(s).lines() {
        let l = l.map_err(|e| e.to_string())?;
        if l == "end" {
            break;
        }
        if let Some(e) = l.strip_prefix("error ") {
            return Err(e.to_string());
        }
        lines.push(l);
    }
    Ok(lines)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Nature {
    Motion,
    Light,
    Near,
    Activity,
    Maker,
}

impl Nature {
    fn title(self) -> &'static str {
        match self {
            Nature::Motion => "Motion and orientation",
            Nature::Light => "Light",
            Nature::Near => "Proximity and touch",
            Nature::Activity => "Activity and gestures",
            Nature::Maker => "The maker's own",
        }
    }
}

/// What Android's sensor type says: the nature, the unit of the values, how many of them are worth showing.
fn kind(ty: i32, name: &str) -> (Nature, &'static str, usize) {
    let n = name.to_ascii_lowercase();
    match ty {
        1 | 9 | 10 | 35 => (Nature::Motion, "m/s²", 3),
        2 | 14 => (Nature::Motion, "µT", 3),
        4 | 16 => (Nature::Motion, "rad/s", 3),
        3 => (Nature::Motion, "°", 3),
        11 | 15 | 20 => (Nature::Motion, "", 4),
        27 => (Nature::Motion, "", 1),
        5 => (Nature::Light, "lx", 1),
        6 => (Nature::Maker, "hPa", 1),
        8 => (Nature::Near, "cm", 1),
        17 | 18 | 22 | 25 => (Nature::Activity, "", 1),
        19 => (Nature::Activity, "steps", 1),
        _ if n.contains("light") || n.contains("lux") || n.contains("bright") || n.contains("cct") => (Nature::Light, "", 1),
        _ if n.contains("prox") || n.contains("grip") || n.contains("hall") || n.contains("pocket") || n.contains("hover") => (Nature::Near, "", 1),
        _ if n.contains("motion") || n.contains("gesture") || n.contains("move") || n.contains("gyro") => (Nature::Activity, "", 3),
        _ => (Nature::Maker, "", 3),
    }
}

#[derive(Debug)]
struct Sensor {
    name: String,
    ty: i32,
    min_delay_us: i64,
    nature: Nature,
    unit: &'static str,
    shown: usize,
    // what its stream brings
    values: Vec<f64>,
    count: u64,
    last: Option<Instant>,
    rate: f64,          // samples a second, over the last window
    window: (Instant, u64),
    state: String,      // "", "waiting", or why the device refused it
}

/// The name without the maker's noise (`lsm6dsm_Accelerometer_Non-wakeup` → `lsm6dsm Accelerometer`).
fn pretty(name: &str) -> String {
    let mut s = name.replace("_Non-wakeup", "").replace("__Wakeup", " (wake)").replace("_Wakeup", " (wake)");
    s = s.replace("__", " ").replace('_', " ");
    s.trim().to_string()
}

/// A number in a fixed width, small or large alike.
fn num(v: f64) -> String {
    let a = v.abs();
    if a != 0.0 && (a >= 100_000.0 || a < 0.001) {
        format!("{v:>9.2e}")
    } else if a >= 1000.0 {
        format!("{v:>9.1}")
    } else {
        format!("{v:>9.3}")
    }
}

/// The touches: the fingers down now and the last events.
#[derive(Debug, Default)]
struct Touch {
    fingers: std::collections::BTreeMap<i32, (f32, f32, Option<Instant>, u64)>, // x, y, since, moves
    count: u64,
    rate: f64,
    window: Option<(Instant, u64)>,
    log: std::collections::VecDeque<String>,
    state: String,
}

fn touches(id: String, t: Arc<Mutex<Touch>>, stop: Arc<AtomicBool>) {
    let fail = |why: String| t.lock().unwrap().state = why;
    let Ok(mut s) = UnixStream::connect(socket()) else { return fail("no daemon".into()) };
    if writeln!(s, "events {id} t").is_err() {
        return fail("no daemon".into());
    }
    s.set_read_timeout(Some(Duration::from_millis(500))).ok();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    while !stop.load(Ordering::Relaxed) {
        line.clear();
        match r.read_line(&mut line) {
            Ok(0) => return fail("the events ended".into()),
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(e) => return fail(e.to_string()),
        }
        let l = line.trim_end();
        if let Some(e) = l.strip_prefix("error ") {
            return fail(e.to_string());
        }
        let w: Vec<&str> = l.split(' ').collect();
        let [ "t", act, fid, x, y ] = w.as_slice() else { continue };
        let (Ok(fid), Ok(x), Ok(y)) = (fid.parse::<i32>(), x.parse::<f32>(), y.parse::<f32>()) else { continue };
        let now = Instant::now();
        let mut g = t.lock().unwrap();
        g.count += 1;
        match *act {
            "down" => {
                g.fingers.insert(fid, (x, y, Some(now), 0));
            }
            "move" => {
                let e = g.fingers.entry(fid).or_insert((x, y, Some(now), 0));
                *e = (x, y, e.2, e.3 + 1);
            }
            "up" => {
                g.fingers.remove(&fid);
            }
            _ => g.fingers.clear(), // cancel: the system took the gesture
        }
        if *act != "move" {
            g.log.push_front(format!("{act:<6} #{fid}  {x:.3} {y:.3}"));
            g.log.truncate(6);
        }
        g.state.clear();
    }
}

fn stream(id: String, idx: usize, name: String, hz: u32, all: Arc<Mutex<Vec<Sensor>>>, stop: Arc<AtomicBool>) {
    let fail = |why: String| all.lock().unwrap()[idx].state = why;
    let Ok(mut s) = UnixStream::connect(socket()) else { return fail("no daemon".into()) };
    if writeln!(s, "stream {id} sensor {name} {hz}").is_err() {
        return fail("no daemon".into());
    }
    s.set_read_timeout(Some(Duration::from_millis(500))).ok();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    while !stop.load(Ordering::Relaxed) {
        line.clear();
        match r.read_line(&mut line) {
            Ok(0) => return fail("the stream ended".into()),
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(e) => return fail(e.to_string()),
        }
        let l = line.trim_end();
        if let Some(e) = l.strip_prefix("error ") {
            return fail(e.to_string());
        }
        // s NAME T v1 v2 ...
        let mut w = l.split(' ');
        if w.next() != Some("s") || w.next() != Some(name.as_str()) {
            continue;
        }
        let _t = w.next();
        let v: Vec<f64> = w.filter_map(|x| x.parse().ok()).collect();
        let mut a = all.lock().unwrap();
        let x = &mut a[idx];
        x.values = v;
        x.count += 1;
        x.last = Some(Instant::now());
        x.state.clear();
    }
}

/// Keys one by one with no echo; Ctrl-C still a signal, caught to put the terminal back.
struct Term(Option<libc::termios>);

impl Term {
    fn on() -> Term {
        // SAFETY: the terminal's settings read into our struct and set again changed.
        unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            if libc::isatty(0) == 0 || libc::tcgetattr(0, &raw mut t) != 0 {
                return Term(None);
            }
            let old = t;
            t.c_lflag &= !(libc::ICANON | libc::ECHO);
            t.c_cc[libc::VMIN] = 0;
            t.c_cc[libc::VTIME] = 0;
            libc::tcsetattr(0, libc::TCSADRAIN, &raw const t);
            print!("\x1b[?1049h\x1b[?25l");
            Term(Some(old))
        }
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        if let Some(t) = &self.0 {
            // SAFETY: the settings we saved.
            unsafe { libc::tcsetattr(0, libc::TCSADRAIN, t) };
            print!("\x1b[?25h\x1b[?1049l");
            let _ = std::io::stdout().flush();
        }
    }
}

static QUIT: AtomicBool = AtomicBool::new(false);
extern "C" fn on_signal(_: libc::c_int) {
    QUIT.store(true, Ordering::Relaxed);
}

fn size() -> (usize, usize) {
    let mut ws = libc::winsize { ws_row: 0, ws_col: 0, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: TIOCGWINSZ fills the struct we give it.
    if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &raw mut ws) } == 0 && ws.ws_col > 0 {
        (ws.ws_col as usize, ws.ws_row as usize)
    } else {
        (120, 50)
    }
}

/// At most `cols` visible characters of a line (its colour sequences kept, a terminal never wraps it).
fn fit(line: &str, cols: usize) -> String {
    let mut out = String::with_capacity(line.len());
    let (mut n, mut esc) = (0, false);
    for c in line.chars() {
        if esc {
            out.push(c);
            esc = !c.is_ascii_alphabetic();
        } else if c == '\x1b' {
            out.push(c);
            esc = true;
        } else if n < cols {
            out.push(c);
            n += 1;
        }
    }
    out + "\x1b[0m"
}

/// A key, or nothing within `ms` milliseconds.
fn key(ms: i32) -> Option<Vec<u8>> {
    let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    // SAFETY: one pollfd of ours.
    if unsafe { libc::poll(&raw mut p, 1, ms) } <= 0 {
        return None;
    }
    let mut b = [0u8; 8];
    let n = std::io::stdin().read(&mut b).ok()?;
    (n > 0).then(|| b[..n].to_vec())
}

/// The touch block, kept at the top. `win`: the app's window in pixels, for the positions in pixels.
fn touch_lines(t: &mut Touch, win: (f32, f32), now: Instant) -> Vec<String> {
    match t.window {
        Some((t0, c0)) if now.duration_since(t0) >= Duration::from_secs(1) => {
            t.rate = (t.count - c0) as f64 / now.duration_since(t0).as_secs_f64();
            t.window = Some((now, t.count));
        }
        None => t.window = Some((now, t.count)),
        _ => {}
    }
    let mut v = vec![String::new()];
    let what = if t.state.is_empty() { String::new() } else { format!("  \x1b[31m{}\x1b[0m", t.state) };
    v.push(format!(
        "\x1b[1;35mTouch\x1b[0m  {} down  \x1b[90m{} events, {:.0}/s{what}\x1b[0m",
        t.fingers.len(),
        t.count,
        t.rate
    ));
    if t.fingers.is_empty() {
        v.push("  \x1b[90mno finger on the screen\x1b[0m".into());
    }
    for (fid, (x, y, since, moves)) in &t.fingers {
        let held = since.map_or(0.0, |s| now.duration_since(s).as_secs_f64());
        v.push(format!(
            "  finger #{fid:<2} x {x:6.3}  y {y:6.3}   {:5.0} {:5.0} px   held {held:5.1} s   {moves} moves",
            x * win.0,
            y * win.1
        ));
    }
    let log: Vec<&str> = t.log.iter().map(String::as_str).collect();
    v.push(format!("  \x1b[90mlast: {}\x1b[0m", if log.is_empty() { "-".into() } else { log.join("  |  ") }));
    v
}

fn frame(model: &str, id: &str, hz: u32, all: &mut [Sensor], touch: &[String], scroll: &mut usize, (cols, rows): (usize, usize)) -> String {
    let now = Instant::now();
    let mut body: Vec<String> = Vec::new();
    let mut nature = None;
    let name_w = all.iter().map(|s| pretty(&s.name).chars().count()).max().unwrap_or(20).min(cols.saturating_sub(60).max(16));
    let mut live = 0;
    for s in all.iter_mut() {
        // the rate over windows of two seconds
        if now.duration_since(s.window.0) >= Duration::from_secs(2) {
            s.rate = (s.count - s.window.1) as f64 / now.duration_since(s.window.0).as_secs_f64();
            s.window = (now, s.count);
        }
        if s.last.is_some_and(|t| now.duration_since(t) < Duration::from_secs(3)) {
            live += 1;
        }
        if nature != Some(s.nature) {
            nature = Some(s.nature);
            body.push(String::new());
            body.push(format!("\x1b[1;35m{}\x1b[0m", s.nature.title()));
        }
        let n: String = pretty(&s.name).chars().take(name_w).collect();
        let vals = if s.values.is_empty() {
            String::new()
        } else {
            s.values.iter().take(s.shown.max(1)).map(|v| num(*v)).collect::<Vec<_>>().join(" ")
        };
        let age = match s.last {
            None if !s.state.is_empty() && s.state != "waiting" => format!("\x1b[31m{}\x1b[0m", s.state),
            None => format!("\x1b[90m{}\x1b[0m", if s.min_delay_us <= 0 { "on a change" } else { "waiting" }),
            Some(t) => {
                let a = now.duration_since(t).as_secs_f64();
                let rate = if s.rate > 0.0 { format!("{:5.1}/s", s.rate) } else { "      ".into() };
                if a < 1.0 { rate } else { format!("{rate} \x1b[90m{a:.0} s ago\x1b[0m") }
            }
        };
        body.push(format!("  {n:<name_w$}  {vals:<39} \x1b[90m{:<5}\x1b[0m {age}", s.unit));
    }
    let head = format!(
        "\x1b[1m{model}\x1b[0m \x1b[90m{id}\x1b[0m  {} sensors, {live} reporting now, asked at {hz} Hz   \x1b[90mq quit  j/k scroll\x1b[0m",
        all.len()
    );
    let room = rows.saturating_sub(1 + touch.len()).max(1);
    *scroll = (*scroll).min(body.len().saturating_sub(room));
    let mut out = String::from("\x1b[?2026h\x1b[H");
    out += &fit(&head, cols);
    out += "\x1b[K";
    for l in touch.iter().chain(body.iter().skip(*scroll).take(room)) {
        out += "\r\n";
        out += &fit(l, cols);
        out += "\x1b[K";
    }
    out += "\x1b[J\x1b[?2026l";
    out
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut id = None;
    let mut hz = 10u32;
    let mut i = 0;
    while i < a.len() {
        match a[i].as_str() {
            "--hz" if i + 1 < a.len() => {
                hz = a[i + 1].parse().unwrap_or(10).clamp(1, 200);
                i += 1;
            }
            "--version" => {
                println!("carbonian-sensors {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-h" | "--help" => {
                println!("usage: carbonian-sensors [ID] [--hz N]   every sensor of a device on the cable, live (q quits)");
                return;
            }
            "--version" => {
                println!("carbonian-sensors {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            x if id.is_none() && !x.starts_with('-') => id = Some(x.to_string()),
            x => {
                eprintln!("carbonian-sensors: unknown argument {x}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    // the device
    let devices = match ask("list") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("carbonian-sensors: {e}");
            std::process::exit(1);
        }
    };
    let pick = devices.iter().filter_map(|l| l.strip_prefix("device ")).find(|l| {
        let w: Vec<&str> = l.split(' ').collect();
        id.as_deref().map_or_else(|| l.contains("sensors"), |want| w.first() == Some(&want))
    });
    let Some(line) = pick else {
        eprintln!("carbonian-sensors: {}", id.map_or("no device with sensors on the cable".into(), |i| format!("no device {i}")));
        std::process::exit(1);
    };
    let w: Vec<&str> = line.split(' ').collect();
    let (id, model) = (w[0].to_string(), w.get(1).copied().unwrap_or("?").to_string());
    // the app's window now (`hello ID MODEL WxH ...`), for the touches in pixels
    let win = ask(&format!("ctl {id} hello"))
        .ok()
        .and_then(|l| l.first().and_then(|h| h.split(' ').nth(3)).and_then(|s| s.split_once('x')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
        .unwrap_or((1.0f32, 1.0f32));
    // its sensors: `sensor NAME VENDOR TYPE MIN_DELAY_US [MAX_RANGE] RESOLUTION`
    let info = ask(&format!("ctl {id} info")).unwrap_or_else(|e| {
        eprintln!("carbonian-sensors: {e}");
        std::process::exit(1);
    });
    let now = Instant::now();
    let mut list: Vec<Sensor> = info
        .iter()
        .filter_map(|l| l.strip_prefix("sensor "))
        .filter_map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            let ty = f.get(2)?.parse().ok()?;
            let (nature, unit, shown) = kind(ty, f[0]);
            Some(Sensor {
                name: f[0].to_string(),
                ty,
                min_delay_us: f.get(3).and_then(|x| x.parse().ok()).unwrap_or(0),
                nature,
                unit,
                shown,
                values: Vec::new(),
                count: 0,
                last: None,
                rate: 0.0,
                window: (now, 0),
                state: "waiting".into(),
            })
        })
        .collect();
    if list.is_empty() {
        eprintln!("carbonian-sensors: {model} lists no sensors");
        std::process::exit(1);
    }
    list.sort_by(|x, y| (x.nature, x.ty, &x.name).cmp(&(y.nature, y.ty, &y.name)));
    let names: Vec<String> = list.iter().map(|s| s.name.clone()).collect();
    let all = Arc::new(Mutex::new(list));
    let stop = Arc::new(AtomicBool::new(false));
    // one stream each, in parallel
    let threads: Vec<_> = names
        .into_iter()
        .enumerate()
        .map(|(idx, name)| {
            let (id, all, stop) = (id.clone(), all.clone(), stop.clone());
            std::thread::Builder::new().name("sensor".into()).stack_size(64 << 10).spawn(move || stream(id, idx, name, hz, all, stop))
        })
        .collect();
    // the touches: switched on on the device, read in a thread of their own
    let touch = Arc::new(Mutex::new(Touch::default()));
    if let Err(e) = ask(&format!("ctl {id} touch on")) {
        touch.lock().unwrap().state = e;
    }
    let touch_thread = {
        let (id, t, stop) = (id.clone(), touch.clone(), stop.clone());
        std::thread::Builder::new().name("touch".into()).stack_size(64 << 10).spawn(move || touches(id, t, stop))
    };
    // SAFETY: a handler that only sets an atomic.
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGHUP, on_signal as *const () as libc::sighandler_t);
    }
    let term = Term::on();
    let mut scroll = 0usize;
    let mut out = std::io::stdout();
    while !QUIT.load(Ordering::Relaxed) {
        let (cols, rows) = size();
        let tl = touch_lines(&mut touch.lock().unwrap(), win, Instant::now());
        let text = frame(&model, &id, hz, &mut all.lock().unwrap(), &tl, &mut scroll, (cols, rows));
        if out.write_all(text.as_bytes()).and_then(|()| out.flush()).is_err() {
            break;
        }
        if let Some(k) = key(200) {
            match k.as_slice() {
                b"q" | b"Q" | b"\x1b" => break,
                b"j" | b"\x1b[B" => scroll += 1,
                b"k" | b"\x1b[A" => scroll = scroll.saturating_sub(1),
                b" " | b"\x1b[6~" => scroll += rows / 2,
                b"\x1b[5~" => scroll = scroll.saturating_sub(rows / 2),
                b"g" => scroll = 0,
                b"G" => scroll = usize::MAX / 2,
                _ => {}
            }
        }
    }
    drop(term);
    stop.store(true, Ordering::Relaxed);
    // the touches off again, unless the device is a screen of the shell now (its daemon needs them)
    let screen = std::process::Command::new("carbonian-ctl")
        .args(["screen", "list"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.split(' ').nth(1) == Some(id.as_str())));
    if !screen {
        let _ = ask(&format!("ctl {id} touch off"));
    }
    if let Ok(t) = touch_thread {
        let _ = t.join();
    }
    for t in threads.into_iter().flatten() {
        let _ = t.join();
    }
}
