//! Carbonian's quick settings: the panel carbonian-quick shows over the status line's right end (Super+A, Ctrl+Alt+A, a
//! click on the system figures in the status line). Tiles toggle, sliders slide, Enter on a tile with more (Wi-Fi,
//! Bluetooth, sound) opens its own terminal app in this pane; on Wi-Fi a click or Enter opens carbonian-net, and the
//! right button or w turns the radio on or off. Each part asks the system through the usual tools and says so when one
//! is missing (nmcli, rfkill, bluetoothctl, wpctl, brightnessctl, powerprofilesctl, tmux, carbonian-palette, the
//! compositor's control socket). Keys: arrows or hjkl move, Enter or space act, Left/Right on a slider change it, q or
//! Escape closes the panel. The mouse works too. It was Python with curses; this draws a grid of cells itself.

use crate::common::{have, read_keys, run, run_opt, size, unblock_for, Cbreak, Painter, Panel};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

// ---- the screen: cells with a colour (the terminal's ANSI number), bold, reverse ----

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Attr {
    fg: Option<u8>,
    bold: bool,
    rev: bool,
}

/// curses' colour pairs as the Python panel set them: 1 bright magenta, 2 magenta, 3 and 4 grey, 7 white, 8 red.
fn pair(n: u8) -> Attr {
    let fg = match n {
        1 => Some(13),
        2 => Some(5),
        3 | 4 => Some(8),
        7 => Some(7),
        8 => Some(1),
        _ => None,
    };
    Attr { fg, bold: false, rev: false }
}

fn bold(a: Attr) -> Attr {
    Attr { bold: true, ..a }
}

fn rev(a: Attr) -> Attr {
    Attr { rev: true, ..a }
}

#[derive(Debug)]
struct Screen {
    w: usize,
    h: usize,
    cells: Vec<(char, Attr)>,
}

impl Screen {
    fn new(w: usize, h: usize) -> Screen {
        Screen { w, h, cells: vec![(' ', Attr::default()); w * h] }
    }

    fn put(&mut self, y: i64, x: i64, text: &str, a: Attr) {
        if y < 0 || y as usize >= self.h {
            return;
        }
        for (k, c) in text.chars().enumerate() {
            let xx = x + k as i64;
            if xx >= 0 && (xx as usize) < self.w {
                self.cells[y as usize * self.w + xx as usize] = (c, a);
            }
        }
    }

    fn lines(&self) -> Vec<String> {
        (0..self.h)
            .map(|y| {
                let mut s = String::new();
                let mut cur = Attr::default();
                for x in 0..self.w {
                    let (c, a) = self.cells[y * self.w + x];
                    if a != cur {
                        s += "\x1b[0";
                        if a.bold {
                            s += ";1";
                        }
                        if a.rev {
                            s += ";7";
                        }
                        if let Some(f) = a.fg {
                            let _ = write!(s, ";{}", if f < 8 { 30 + f } else { 90 + f - 8 });
                        }
                        s += "m";
                        cur = a;
                    }
                    s.push(c);
                }
                s + "\x1b[0m"
            })
            .collect()
    }
}

// ---- the system, read ----

fn sysfs(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// The entries of a directory whose names start so, sorted.
fn glob(dir: &str, prefix: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|r| r.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(prefix)).map(|e| e.path().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// The soft block of every radio (of one kind: wlan, bluetooth), from /sys/class/rfkill: true blocked.
fn rfkill_soft(kind: Option<&str>) -> Vec<bool> {
    glob("/sys/class/rfkill", "rfkill")
        .into_iter()
        .filter(|d| kind.is_none_or(|k| sysfs(&format!("{d}/type")).as_deref() == Some(k)))
        .filter_map(|d| sysfs(&format!("{d}/soft")).map(|v| v == "1"))
        .collect()
}

fn config(name: &str) -> String {
    let base = std::env::var("XDG_CONFIG_HOME").ok().filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    format!("{base}/carbonian/{name}")
}

/// carbonian-ctl without the process: a line on the compositor's control socket; its answer when it is "ok ...".
fn ctl(args: &str) -> Option<String> {
    let path = std::env::var("CARBONIAN_SHELL_SOCK").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
        let dir = std::env::var("XDG_RUNTIME_DIR").ok().filter(|s| !s.is_empty());
        // SAFETY: getuid cannot fail.
        format!("{}/carbonian-shell.sock", dir.unwrap_or_else(|| format!("/run/user/{}", unsafe { libc::getuid() })))
    });
    let mut s = UnixStream::connect(path).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    s.write_all(format!("{args}\n").as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    let out = out.trim().to_string();
    out.starts_with("ok").then_some(out)
}

/// A tile's state: on or off, a word or two, and what a selector needs to take its next value.
#[derive(Clone, Debug, Default)]
struct St {
    on: bool,
    detail: String,
    names: Vec<String>,
    current: String,
}

#[allow(clippy::unnecessary_wraps)] // the readers answer Option: none is "unavailable"
fn st(on: bool, detail: impl Into<String>) -> Option<St> {
    Some(St { on, detail: detail.into(), ..St::default() })
}

/// A slider's state.
#[derive(Clone, Copy, Debug)]
struct Sl {
    value: i64,
    muted: bool,
}

/// What changes only when the user (or a daemon) changes it, asked again every so many seconds.
#[derive(Debug, Default)]
struct Slow {
    cache: HashMap<String, (Instant, Option<String>)>,
    wifi_links: Vec<Option<String>>,
    wifi_last: Option<(Instant, St)>,
}

impl Slow {
    fn get(&mut self, key: &str, secs: u64, f: impl FnOnce() -> Option<String>) -> Option<String> {
        if let Some((t, v)) = self.cache.get(key)
            && t.elapsed() <= Duration::from_secs(secs) {
                return v.clone();
            }
        let v = f();
        self.cache.insert(key.into(), (Instant::now(), v.clone()));
        v
    }

    fn forget(&mut self, keys: &[&str]) {
        for k in keys {
            self.cache.remove(*k);
        }
    }
}

fn wifi(slow: &mut Slow) -> Option<St> {
    if !have("nmcli") {
        return None;
    }
    // the radio and the link from /sys (no process); the connection's name is nmcli's, asked again only when the link
    // changes or every 30 s: the device's state, not the networks in range (empty for a moment whenever a scan runs)
    let soft = rfkill_soft(Some("wlan"));
    let enabled = soft.is_empty() || !soft.iter().all(|&b| b);
    let links: Vec<Option<String>> = glob("/sys/class/net", "wl").iter().map(|d| sysfs(&format!("{d}/operstate"))).collect();
    let ask = || run_opt("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"], 3, None);
    let has = |s: &str| links.iter().any(|l| l.as_deref() == Some(s));
    let dev = if !enabled {
        Some(String::new())
    } else if has("up") {
        if slow.wifi_links != links {
            slow.forget(&["wifi_name"]);
        }
        slow.wifi_links.clone_from(&links);
        slow.get("wifi_name", 30, ask)
    } else if has("dormant") {
        ask()
    } else {
        Some(String::new())
    };
    let Some(dev) = dev else {
        // NetworkManager busy or slow: what was known a moment ago
        if let Some((t, v)) = &slow.wifi_last
            && t.elapsed() < Duration::from_secs(10) {
                return Some(v.clone());
            }
        return st(enabled, "");
    };
    let mut detail = if enabled { "not connected".to_string() } else { String::new() };
    for line in dev.lines() {
        let f: Vec<&str> = line.splitn(4, ':').collect();
        if f.len() == 4 && f[1] == "wifi" {
            if f[2].starts_with("connected") && !f[3].is_empty() {
                detail = f[3].replace("\\:", ":");
                break;
            }
            if f[2].starts_with("connecting") {
                detail = "connecting\u{2026}".into();
            }
        }
    }
    let res = St { on: enabled, detail: detail.clone(), ..St::default() };
    if enabled && !matches!(detail.as_str(), "not connected" | "connecting\u{2026}" | "") {
        slow.wifi_last = Some((Instant::now(), res.clone()));
    } else if enabled && detail == "not connected"
        && let Some((t, v)) = &slow.wifi_last
            && t.elapsed() < Duration::from_secs(4) {
                return Some(v.clone()); // a drop shorter than a few seconds is not shown as one
            }
    Some(res)
}

fn bluetooth() -> Option<St> {
    if !have("bluetoothctl") {
        return None;
    }
    let out = run("bluetoothctl", &["show"], 2, None);
    if out.is_empty() {
        return st(false, "no adapter");
    }
    let dev = run("bluetoothctl", &["devices", "Connected"], 2, None);
    let name = dev.lines().find_map(|l| l.splitn(3, ' ').nth(2)).unwrap_or("");
    st(out.contains("Powered: yes"), name)
}

fn airplane() -> Option<St> {
    if !std::path::Path::new("/sys/class/rfkill").is_dir() {
        return None;
    }
    let soft = rfkill_soft(None);
    st(!soft.is_empty() && soft.iter().all(|&b| b), "")
}

fn power_mode(slow: &mut Slow) -> Option<St> {
    if !have("powerprofilesctl") {
        return None;
    }
    // the kernel's platform profile where there is one (no process); else the daemon's, asked every 30 s
    let mode = match sysfs("/sys/firmware/acpi/platform_profile") {
        Some(raw) => match raw.as_str() { "low-power" | "quiet" => "power-saver".into(), _ => raw },
        None => slow.get("power_mode", 30, || run_opt("powerprofilesctl", &["get"], 3, None)).unwrap_or_default(),
    };
    st(mode != "balanced", mode)
}

const DGPU_MODES: [&str; 3] = ["auto", "always", "never"];

/// Which apps the launcher starts on the dedicated GPU: auto (the performance power mode), always, never.
fn dgpu() -> Option<St> {
    if !std::path::Path::new("/dev/dri/other-gpu").exists() {
        return None;
    }
    let mut mode = "auto".to_string();
    let home = std::env::var("HOME").unwrap_or_default();
    for f in ["/etc/carbonian/power.conf".to_string(), format!("{home}/.config/carbonian/power.conf")] {
        for line in std::fs::read_to_string(f).unwrap_or_default().lines() {
            let w: Vec<&str> = line.split_whitespace().collect();
            if w.len() > 1 && w[0] == "dgpu" && DGPU_MODES.contains(&w[1]) {
                mode = w[1].into();
            }
        }
    }
    if let Some(w) = std::fs::read_to_string(config("dgpu")).ok().and_then(|s| s.split_whitespace().next().map(String::from))
        && DGPU_MODES.contains(&w.as_str()) {
            mode = w;
        }
    let detail = match mode.as_str() { "auto" => "with performance", "always" => "always", _ => "never" };
    Some(St { on: mode != "never", detail: detail.into(), current: mode, ..St::default() })
}

fn vr_mode_file() -> String {
    format!("{}/carbonian-vr-mode", std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/nonexistent".into()))
}

/// The VR home's controllers on or off (vr-home.conf controllers; the home reads it at once); none while it is not running.
fn vr_controllers() -> Option<St> {
    if !std::path::Path::new(&vr_mode_file()).exists() {
        return None;
    }
    let mut on = true;
    for line in std::fs::read_to_string(config("vr-home.conf")).unwrap_or_default().lines() {
        let w: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().collect();
        if w.len() >= 2 && w[0] == "controllers" {
            on = !matches!(w[1], "off" | "no" | "false" | "0");
        }
    }
    st(on, if on { "on" } else { "off" })
}

fn bar() -> Option<St> {
    let top = std::path::Path::new(&config("bar-top")).exists(); // the file is the choice, and tmux.conf follows it
    st(top, if top { "top" } else { "bottom" })
}

/// The palettes are files (/usr/share/carbonian/palettes, /etc/carbonian/palettes: yours wins) and the choice is one
/// line in /etc/carbonian/palette.
fn palette() -> Option<St> {
    let mut found: HashMap<String, String> = HashMap::new();
    for d in ["/usr/share/carbonian/palettes", "/etc/carbonian/palettes"] {
        for f in glob(d, "") {
            if let Some(n) = f.strip_suffix(".toml").and_then(|p| p.rsplit('/').next()) {
                found.insert(n.to_string(), f.clone());
            }
        }
    }
    if found.is_empty() {
        return None;
    }
    let label = |n: &str| {
        let mut l = format!("{}{}", n[..1].to_uppercase(), &n[1..]);
        for line in sysfs(&found[n]).unwrap_or_default().lines() {
            if line.starts_with("label")
                && let Some((_, v)) = line.split_once('=') {
                    let v = v.trim().trim_matches(['"', '\'']);
                    if !v.is_empty() {
                        l = v.to_string();
                    }
                    break;
                }
        }
        l
    };
    let mut names: Vec<String> = found.keys().cloned().collect();
    names.sort();
    let cur = sysfs("/etc/carbonian/palette").filter(|s| !s.is_empty()).unwrap_or_else(|| "oliva".into());
    let detail = if found.contains_key(&cur) { label(&cur) } else { cur.clone() };
    Some(St { on: false, detail, names, current: cur })
}

fn display() -> Option<St> {
    let out = ctl("display")?;
    let words: Vec<&str> = out.split_whitespace().collect();
    let num = |key: &str| words.iter().find_map(|w| w.strip_prefix(key).and_then(|n| n.parse::<i64>().ok()));
    // the modes (extend, mirror, ...) are for the monitors: a phone or a tablet used as a screen (virtual) is counted apart and keeps its place in every mode
    let (total, virt) = (num("screens=").unwrap_or(1), num("virtual=").unwrap_or(0));
    let devices = match virt {
        0 => String::new(),
        1 => " + 1 device".to_string(),
        n => format!(" + {n} devices"),
    };
    if total - virt < 2 {
        return st(virt > 0, format!("one screen{devices}"));
    }
    let mode = words.get(1).copied().unwrap_or("");
    let label = match mode { "extend" => "extended", "mirror" => "mirrored", "internal" => "laptop only", "external" => "external only", m => m };
    st(true, format!("{label}{devices}"))
}

fn word(out: &str, n: usize) -> String {
    out.split_whitespace().nth(n).unwrap_or("").to_string()
}

fn hints() -> Option<St> {
    let on = word(&ctl("hints")?, 1) == "on";
    st(on, if on { "on Super" } else { "off" })
}

/// udev marks touchpads `ID_INPUT_TOUCHPAD`; unreadable data does not hide the tile.
fn has_touchpad() -> bool {
    let files = glob("/run/udev/data", "c13:");
    if files.is_empty() && std::fs::read_dir("/run/udev/data").is_err() {
        return true;
    }
    files.iter().any(|f| std::fs::read_to_string(f).is_ok_and(|t| t.contains("E:ID_INPUT_TOUCHPAD=1")))
}

fn touchpad() -> Option<St> {
    if !has_touchpad() {
        return None;
    }
    let on = word(&ctl("touchpad")?, 1) == "on";
    st(on, if on { "on" } else { "off" })
}

fn animations() -> Option<St> {
    let mode = word(&ctl("animations")?, 1);
    st(mode != "off", mode)
}

fn toasts() -> Option<St> {
    let out = ctl("toasts")?;
    let w: Vec<&str> = out.split_whitespace().collect();
    st(true, if w.len() > 2 { format!("{} {}", w[1], w[2]) } else { w.get(1).copied().unwrap_or("").to_string() })
}

fn night() -> Option<St> {
    let out = ctl("night")?;
    let f: Vec<&str> = out.split_whitespace().collect();
    let g = |i: usize| f.get(i).copied().unwrap_or("");
    let mode = g(1);
    let detail = match mode { "off" => "off".to_string(), "on" => format!("on, {} K", g(2)), "auto" => format!("{} to {}", g(3), g(4)), m => m.to_string() };
    st(mode != "off", detail)
}

fn simple(cmd: &str) -> Option<St> {
    let mode = word(&ctl(cmd)?, 1);
    st(mode != "off", mode)
}

fn scale() -> Option<St> {
    let v = word(&ctl("scale")?, 2);
    let pct = v.parse::<f64>().map_or(v.clone(), |f| format!("{:.0}%", f * 100.0));
    st(v != "1", pct)
}

fn awake() -> Option<St> {
    let on = word(&ctl("idle")?, 1) == "off";
    st(on, if on { "on" } else { "off" })
}

fn dnd() -> Option<St> {
    let on = word(&ctl("dnd")?, 1) == "on";
    st(on, if on { "on" } else { "off" })
}

fn volume() -> Option<Sl> {
    if !have("wpctl") {
        return None;
    }
    let out = run_opt("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"], 3, None).filter(|s| !s.is_empty())?;
    let v: f64 = out.split_whitespace().nth(1)?.parse().ok()?;
    Some(Sl { value: (v * 100.0).round() as i64, muted: out.contains("MUTED") })
}

/// The first backlight in /sys/class/backlight (what brightnessctl -c backlight reads).
fn brightness() -> Option<Sl> {
    let dirs = glob("/sys/class/backlight", "");
    if dirs.is_empty() || !have("brightnessctl") {
        return None;
    }
    let cur: f64 = sysfs(&format!("{}/brightness", dirs[0]))?.parse().ok()?;
    let top: f64 = sysfs(&format!("{}/max_brightness", dirs[0]))?.parse().ok()?;
    (top > 0.0).then(|| Sl { value: (cur * 100.0 / top).round() as i64, muted: false })
}

fn battery() -> String {
    let base = "/sys/class/power_supply";
    let Ok(rd) = std::fs::read_dir(base) else { return String::new() };
    let names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    for n in names.iter().filter(|n| n.starts_with("BAT")) {
        let (Some(cap), Some(status)) = (sysfs(&format!("{base}/{n}/capacity")), sysfs(&format!("{base}/{n}/status"))) else { continue };
        return format!("{cap}% {}", status.to_lowercase());
    }
    if names.iter().any(|n| n.starts_with("AC") || n.starts_with("ADP")) { "on mains power".into() } else { String::new() }
}

// ---- the tiles ----

const TILES: [(&str, &str, &str); 19] = [
    ("wifi", "Wi-Fi", "\u{f05a9}"),
    ("bluetooth", "Bluetooth", "\u{f00af}"),
    ("airplane", "Airplane", "\u{f001d}"),
    ("power", "Power mode", "\u{f0425}"),
    ("dgpu", "GPU", "\u{f0379}"),
    ("bar", "Status bar", "\u{f1513}"),
    ("palette", "Palette", "\u{f03d8}"),
    ("display", "Screens", "\u{f0379}"),
    ("hints", "Key hints", "\u{f030c}"),
    ("touchpad", "Touchpad", "\u{f037d}"),
    ("animations", "Animations", "\u{f0d1b}"),
    ("toasts", "Toasts", "\u{f1576}"),
    ("dnd", "Silent", "\u{f009b}"),
    ("awake", "Stay awake", "\u{f0176}"),
    ("scale", "Scale", "\u{f0349}"),
    ("night", "Night light", "\u{f0594}"),
    ("filter", "Filter", "\u{f0232}"),
    ("style", "Style", "\u{f07f4}"),
    ("vr_controllers", "VR controllers", "\u{f0297}"),
];
const SLIDERS: [(&str, &str, &str); 2] = [("volume", "volume", "\u{f057e}"), ("brightness", "brightness", "\u{f00df}")];
const COLS: usize = 3;
/// Tiles that choose among several values (Enter takes the next): not on or off, so not drawn like a tile that is off.
const SELECTORS: [&str; 6] = ["power", "dgpu", "bar", "palette", "display", "scale"];
/// Tiles whose second line is their value alone (no "on ·").
const VALUED: [&str; 15] =
    ["power", "dgpu", "bar", "palette", "display", "hints", "touchpad", "animations", "toasts", "dnd", "awake", "scale", "night", "filter", "style"];
const ACTIONS: [(&str, &str); 5] = [("more", "more"), ("logout", "log out"), ("suspend", "sleep"), ("reboot", "restart"), ("poweroff", "power off")];

/// The terminal app behind a tile, if it is installed: it runs in this pane, the panel after it.
fn more_of(key: &str) -> &'static [&'static str] {
    match key {
        "wifi" => &["carbonian-net", "nmtui-connect", "nmtui"],
        "bluetooth" => &["bluetuith", "bluetoothctl"],
        "volume" => &["wiremix", "pulsemixer", "alsamixer"],
        "display" => &["carbonian-arrange"], // the screens by drag and drop: the monitors and the devices on a cable
        _ => &[],
    }
}

#[derive(Debug, Clone, Copy)]
enum Hit {
    Tile(usize),
    Slider(usize),
    Action(usize),
}

#[derive(Debug)]
struct Quick {
    tiles: Vec<(&'static str, &'static str, &'static str)>,
    state: HashMap<&'static str, Option<St>>,
    sliders: HashMap<&'static str, Option<Sl>>,
    battery: String,
    read_at: Instant,
    focus: usize,
    armed: Option<&'static str>,
    pending: Option<usize>,
    hits: Vec<(i64, i64, i64, i64, Hit)>,
    slow: Slow,
    p: Painter,
    keys: Cbreak,
}

impl Quick {
    fn read(&mut self) {
        for &(key, _, _) in &self.tiles {
            let v = match key {
                "wifi" => wifi(&mut self.slow),
                "bluetooth" => bluetooth(),
                "airplane" => airplane(),
                "power" => power_mode(&mut self.slow),
                "dgpu" => dgpu(),
                "bar" => bar(),
                "palette" => palette(),
                "display" => display(),
                "hints" => hints(),
                "touchpad" => touchpad(),
                "animations" => animations(),
                "toasts" => toasts(),
                "dnd" => dnd(),
                "awake" => awake(),
                "scale" => scale(),
                "night" => night(),
                "filter" => simple("filter"),
                "style" => simple("style"),
                "vr_controllers" => vr_controllers(),
                _ => None,
            };
            self.state.insert(key, v);
        }
        self.sliders.insert("volume", volume());
        self.sliders.insert("brightness", brightness());
        self.battery = battery();
        self.read_at = Instant::now();
    }

    fn count(&self) -> usize {
        self.tiles.len() + SLIDERS.len() + ACTIONS.len()
    }

    #[allow(clippy::too_many_lines)] // the panel's one frame, top to bottom, as the Python one read
    fn draw(&mut self, full: bool) {
        let (w, h) = size((64, 32));
        let mut s = Screen::new(w, h);
        self.hits.clear();
        // one margin for everything: the tiles fill the width, a column between them, what is left split on both sides
        let usable = w as i64 - 2;
        let tw = ((usable - (COLS as i64 - 1)).div_euclid(COLS as i64)).max(14);
        let lm = (1 + (usable - (COLS as i64 * tw + COLS as i64 - 1)).div_euclid(2)).max(1);
        let fit = |text: &str, n: i64| -> String {
            let len = text.chars().count() as i64;
            if len <= n { text.to_string() } else { format!("{}…", text.chars().take((n - 1).max(0) as usize).collect::<String>()) }
        };
        for (i, &(key, title, glyph)) in self.tiles.iter().enumerate() {
            let stt = self.state.get(key).cloned().flatten();
            let y = 1 + (i / COLS) as i64 * 4;
            let x = lm + (i % COLS) as i64 * (tw + 1);
            if y + 3 > h as i64 {
                break;
            }
            let focused = self.focus == i;
            let on = stt.as_ref().is_some_and(|t| t.on);
            // three lines: the name in the top border (lit when on), the state under it; the border lilac with the keyboard
            let mut frame = if focused { bold(pair(2)) } else { pair(3) };
            let inner = "\u{2500}".repeat((tw - 2).max(0) as usize);
            s.put(y, x, &format!("\u{256d}{inner}\u{256e}"), frame);
            s.put(y + 1, x, "\u{2502}", frame);
            s.put(y + 1, x + tw - 1, "\u{2502}", frame);
            s.put(y + 2, x, &format!("\u{2570}{inner}\u{256f}"), frame);
            let selector = SELECTORS.contains(&key) && stt.is_some();
            let mut body = if on { bold(pair(1)) } else { pair(7) };
            if selector {
                body = bold(pair(7)); // its name bold in the plain colour, its value in the accent
            }
            if stt.is_none() {
                body = pair(4);
            }
            if self.pending == Some(i) {
                body = bold(rev(pair(2)));
                frame = bold(pair(2));
            }
            s.put(y, x + 1, &fit(&format!(" {glyph}  {title} "), tw - 2), body);
            let mut detail = match &stt {
                None => "unavailable".to_string(),
                Some(t) if VALUED.contains(&key) => t.detail.clone(),
                Some(t) => format!("{}{}", if on { "on" } else { "off" }, if t.detail.is_empty() { String::new() } else { format!(" \u{b7} {}", t.detail) }),
            };
            if self.pending == Some(i) {
                detail = "\u{2026}".into();
            }
            let dattr = if selector { pair(1) } else if stt.is_none() || !on { pair(4) } else { pair(7) };
            s.put(y + 1, x + 2, &fit(&detail, tw - 4), dattr);
            if !more_of(key).is_empty() && stt.is_some() {
                s.put(y, x + tw - 3, "\u{203a}", frame);
            }
            self.hits.push((y, y + 2, x, x + tw, Hit::Tile(i)));
        }
        let mut y = 1 + self.tiles.len().div_ceil(COLS) as i64 * 4;
        for (j, &(key, title, glyph)) in SLIDERS.iter().enumerate() {
            if y >= h as i64 - 2 {
                break;
            }
            let idx = self.tiles.len() + j;
            let stt = self.sliders.get(key).copied().flatten();
            let focused = self.focus == idx;
            s.put(y, lm, &format!(" {glyph} "), pair(if focused { 2 } else { 3 }));
            let mut ta = pair(7);
            ta.bold = focused;
            ta.rev = self.pending == Some(idx);
            s.put(y, lm + 4, &format!("{title:<11}"), ta);
            let bx = lm + 16; // the bar from here to the tiles' right margin
            let barw = (w as i64 - lm - 6 - bx).max(4);
            match stt {
                None => s.put(y, bx, "unavailable", pair(4)),
                Some(sl) => {
                    let fill = ((barw as f64 * sl.value as f64 / 100.0).round() as i64).clamp(0, barw);
                    s.put(y, bx, &"━".repeat(fill as usize), bold(pair(if sl.muted { 4 } else { 1 })));
                    s.put(y, bx + fill, &"─".repeat((barw - fill) as usize), pair(3));
                    s.put(y, bx + barw + 1, &if sl.muted { "mute".to_string() } else { format!("{:3}%", sl.value) }, pair(7));
                    self.hits.push((y, y, bx, bx + barw, Hit::Slider(j)));
                }
            }
            y += 2;
        }
        let y = h as i64 - 1; // the last row: the battery above, a blank row, then the actions
        if !self.battery.is_empty() {
            let t: String = format!("\u{f0079} {}", self.battery).chars().take((w as i64 - 2 * lm - 2).max(0) as usize).collect();
            s.put(y - 2, lm + 1, &t, pair(7));
        }
        let mut x = w as i64 - lm;
        for k in (0..ACTIONS.len()).rev() {
            let (key, title) = ACTIONS[k];
            let idx = self.tiles.len() + SLIDERS.len() + k;
            let text = format!(" {}{title} ", if self.armed == Some(key) { "sure? " } else { "" });
            x -= text.chars().count() as i64 + 1;
            let mut attr = if self.focus == idx { rev(pair(2)) } else { pair(3) };
            if self.armed == Some(key) {
                attr = rev(pair(8));
            }
            if x > 1 {
                s.put(y, x, &text, attr);
                self.hits.push((y, y, x, x + text.chars().count() as i64, Hit::Action(k)));
            }
        }
        self.p.paint(&s.lines(), full);
    }

    /// What was touched shows pressed at once: the change itself takes a moment (a program is run).
    fn press(&mut self, idx: usize) {
        self.pending = Some(idx);
        self.draw(false);
    }

    /// A terminal program in this pane (the panel's own terminal), the panel after it.
    fn run_here(&mut self, prog: &str, env: Option<(&str, &str)>) {
        self.screen_off();
        let mut cmd = std::process::Command::new(prog);
        if let Some((k, v)) = env {
            cmd.env(k, v);
        }
        unblock_for(&mut cmd);
        let _ = cmd.status();
        self.screen_on();
    }

    fn screen_on(&mut self) {
        self.keys.resume();
        print!("\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1006h");
        let _ = std::io::stdout().flush();
        self.p.paint(&[], true);
    }

    fn screen_off(&mut self) {
        print!("\x1b[?1000l\x1b[?1006l\x1b[?25h\x1b[2J\x1b[?1049l");
        let _ = std::io::stdout().flush();
        self.keys.pause();
    }

    fn toggle(&mut self, key: &str) {
        self.slow.forget(&["power_mode", "wifi_name"]);
        let state = self.state.get(key).cloned().flatten();
        let on = state.as_ref().is_some_and(|s| s.on);
        let ctl_cmd = |args: &[&str]| {
            run("carbonian-ctl", args, 5, None);
        };
        match key {
            "wifi" => drop(run("nmcli", &["radio", "wifi", if on { "off" } else { "on" }], 3, None)),
            "bluetooth" => drop(run("bluetoothctl", &["power", if on { "off" } else { "on" }], 3, None)),
            "airplane" => drop(run("rfkill", &[if on { "unblock" } else { "block" }, "all"], 3, None)),
            "bar" => {
                // the status line at the top or the bottom, and the next sessions too
                let top = !on;
                run("tmux", &["set", "-g", "status-position", if top { "top" } else { "bottom" }], 3, None);
                let f = config("bar-top");
                if top {
                    if let Some(d) = std::path::Path::new(&f).parent() {
                        let _ = std::fs::create_dir_all(d);
                    }
                    let _ = std::fs::write(&f, "");
                } else {
                    let _ = std::fs::remove_file(&f);
                }
            }
            "vr_controllers" => {
                // the user's vr-home.conf: its controllers line replaced
                let f = config("vr-home.conf");
                let mut lines: Vec<String> = std::fs::read_to_string(&f).unwrap_or_default().lines()
                    .filter(|l| l.split('#').next().unwrap_or("").split_whitespace().next() != Some("controllers"))
                    .map(String::from).collect();
                lines.push(format!("controllers {}", if on { "off" } else { "on" }));
                if let Some(d) = std::path::Path::new(&f).parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let tmp = format!("{f}.new");
                if std::fs::write(&tmp, lines.join("\n") + "\n").is_ok() {
                    let _ = std::fs::rename(&tmp, &f);
                }
            }
            "night" | "filter" | "style" | "scale" | "toasts" | "animations" => ctl_cmd(&[key, "next"]),
            "awake" => ctl_cmd(&["idle", "toggle"]),
            "dnd" => ctl_cmd(&["dnd", "toggle"]),
            "hints" | "touchpad" => ctl_cmd(&[key, if on { "off" } else { "on" }]),
            "display" => ctl_cmd(&["display", "next"]),
            "palette" => {
                // the next palette, everywhere (polkit lets the seat do it)
                if let Some(st) = &state {
                    let i = st.names.iter().position(|n| *n == st.current);
                    let next = i.map_or_else(|| st.names.first().cloned(), |i| st.names.get((i + 1) % st.names.len()).cloned());
                    if let Some(n) = next {
                        run("carbonian-palette", &["set", &n], 15, None);
                    }
                }
            }
            "dgpu" => {
                if let Some(st) = &state {
                    let i = DGPU_MODES.iter().position(|m| *m == st.current).unwrap_or(0);
                    let f = config("dgpu");
                    if let Some(d) = std::path::Path::new(&f).parent() {
                        let _ = std::fs::create_dir_all(d);
                    }
                    let _ = std::fs::write(f, format!("{}\n", DGPU_MODES[(i + 1) % 3]));
                }
            }
            "power" => {
                let modes = run("powerprofilesctl", &["list"], 3, None).replace('*', " ");
                let order: Vec<&str> = ["balanced", "performance", "power-saver"].into_iter().filter(|m| modes.contains(&format!("{m}:"))).collect();
                let cur = state.as_ref().map_or("balanced".to_string(), |s| s.detail.clone());
                if !order.is_empty() {
                    let next = order.iter().position(|m| *m == cur).map_or(order[0], |i| order[(i + 1) % order.len()]);
                    run("powerprofilesctl", &["set", next], 3, None);
                }
            }
            _ => {}
        }
    }

    fn slide(key: &str, value: i64) {
        let v = value.clamp(0, 100);
        if key == "volume" {
            run("wpctl", &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &format!("{v}%")], 3, None);
        } else if key == "brightness" {
            run("brightnessctl", &["-c", "backlight", "s", &format!("{}%", v.max(1))], 3, None);
        }
    }

    fn more(&mut self, idx: usize) -> bool {
        let key = if idx < self.tiles.len() { self.tiles[idx].0 } else if idx < self.tiles.len() + SLIDERS.len() { SLIDERS[idx - self.tiles.len()].0 } else { "" };
        for prog in more_of(key) {
            if have(prog) {
                self.run_here(prog, Some(("CARBONIAN_PANEL", "quick"))); // it sleeps while this panel is hidden
                self.read();
                return true;
            }
        }
        false
    }

    fn act(&mut self, idx: usize, flip: bool) {
        let n = self.tiles.len();
        if idx < n {
            let key = self.tiles[idx].0;
            if key == "wifi" && !flip && self.more(idx) {
                return; // Wi-Fi opens its own screen; the right button (or w) turns the radio on or off
            }
            if self.state.get(key).is_some_and(Option::is_some) {
                self.press(idx);
                self.toggle(key);
            }
        } else if idx < n + SLIDERS.len() {
            if SLIDERS[idx - n].0 == "volume" {
                self.press(idx);
                run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"], 3, None);
            }
        } else {
            let key = ACTIONS[idx - n - SLIDERS.len()].0;
            if key == "more" {
                // every setting, in its own screen (carbonian-tweaks), in this pane
                if have("carbonian-tweaks") {
                    self.run_here("carbonian-tweaks", None);
                    run("carbonian-ctl", &["style", "reload"], 5, None); // the style's own settings may have changed
                }
                self.read();
                self.pending = None;
                return;
            }
            if self.armed != Some(key) {
                self.armed = Some(key); // once to arm it, again to do it
                return;
            }
            self.armed = None;
            let apart = |args: &[&str]| {
                // run apart (setsid -f): a log off ends this pane too; a sleep must not keep the panel waiting
                let mut c = std::process::Command::new("setsid");
                c.arg("-f").args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
                unblock_for(&mut c);
                let _ = c.spawn();
            };
            match key {
                "logout" => apart(&["/usr/lib/carbonian/carbonian-logout"]),
                "suspend" => apart(&["carbonian-suspend"]),
                "reboot" => drop(run("systemctl", &["reboot"], 10, None)),
                "poweroff" => drop(run("systemctl", &["poweroff"], 10, None)),
                _ => {}
            }
        }
        self.read();
        self.pending = None;
    }

    fn nudge(&mut self, idx: usize, d: i64) {
        let Some(j) = idx.checked_sub(self.tiles.len()).filter(|&j| j < SLIDERS.len()) else { return };
        let key = SLIDERS[j].0;
        if let Some(Some(sl)) = self.sliders.get_mut(key) {
            let new = (sl.value + d).clamp(0, 100);
            sl.value = new; // the bar moves at once, the system follows
            self.press(idx);
            Quick::slide(key, new);
            self.read();
            self.pending = None;
        }
    }

    fn mv(&mut self, dy: i64, dx: i64) {
        let n = self.tiles.len();
        let ns = SLIDERS.len();
        if self.focus < n {
            if dx != 0 {
                self.focus = (self.focus as i64 + dx).clamp(0, n as i64 - 1) as usize;
            } else if dy > 0 {
                self.focus = if self.focus + COLS < n { self.focus + COLS } else { n };
            } else if dy < 0 {
                self.focus = self.focus.saturating_sub(COLS);
            }
        } else if self.focus < n + ns {
            if dy > 0 {
                self.focus += 1;
            } else if dy < 0 {
                self.focus = if self.focus > n { self.focus - 1 } else { n - 1 };
            } else if dx != 0 {
                self.nudge(self.focus, 5 * dx);
            }
        } else if dx != 0 {
            self.focus = (self.focus as i64 + dx).clamp((n + ns) as i64, self.count() as i64 - 1) as usize;
        } else if dy < 0 {
            self.focus = n + ns - 1;
        }
        if self.focus >= n + ns && self.armed.is_some() && Some(ACTIONS[self.focus - n - ns].0) != self.armed {
            self.armed = None;
        }
    }

    fn click(&mut self, y: i64, x: i64, right: bool) {
        let Some(&(_, _, x0, x1, hit)) = self.hits.iter().find(|(y0, y1, x0, x1, _)| *y0 <= y && y <= *y1 && *x0 <= x && x < *x1) else { return };
        match hit {
            Hit::Tile(i) => {
                self.focus = i;
                if right && self.tiles[i].0 != "wifi" && self.more(i) {
                    return;
                }
                self.act(i, right);
            }
            Hit::Slider(j) => {
                let idx = self.tiles.len() + j;
                self.focus = idx;
                let key = SLIDERS[j].0;
                let new = (((x - x0) * 100) as f64 / (x1 - x0).max(1) as f64).round().clamp(0.0, 100.0) as i64;
                if let Some(Some(sl)) = self.sliders.get_mut(key) {
                    sl.value = new;
                }
                self.press(idx);
                Quick::slide(key, new);
                self.read();
                self.pending = None;
            }
            Hit::Action(k) => {
                self.focus = self.tiles.len() + SLIDERS.len() + k;
                self.act(self.focus, false);
            }
        }
    }

    /// The keys and mouse reports of one read.
    fn input(&mut self, k: &str) {
        let mut rest = k;
        while !rest.is_empty() {
            // a mouse report (SGR): ESC [ < b ; x ; y M|m
            if let Some(body) = rest.strip_prefix("\x1b[<") {
                let end = body.find(['M', 'm']).unwrap_or(body.len());
                let parts: Vec<i64> = body[..end].split(';').filter_map(|v| v.parse().ok()).collect();
                let press = body[end..].starts_with('M');
                rest = body.get(end + 1..).unwrap_or("");
                if let [b, x, y] = parts[..] {
                    match b {
                        0 | 2 if press => self.click(y - 1, x - 1, b == 2),
                        64 => self.nudge(self.focus, 5),
                        65 => self.nudge(self.focus, -5),
                        _ => {}
                    }
                }
                continue;
            }
            let (key, len) = match rest {
                r if r.starts_with("\x1b[A") || r.starts_with("\x1bOA") => ("up", 3),
                r if r.starts_with("\x1b[B") || r.starts_with("\x1bOB") => ("down", 3),
                r if r.starts_with("\x1b[C") || r.starts_with("\x1bOC") => ("right", 3),
                r if r.starts_with("\x1b[D") || r.starts_with("\x1bOD") => ("left", 3),
                r if r.starts_with('\x1b') => ("esc", 1),
                r => (r.chars().next().map_or("", |c| match c { 'k' => "up", 'j' => "down", 'h' => "left", 'l' => "right", '\r' | '\n' | ' ' => "act", 'q' => "esc", 'o' => "o", 'w' => "w", _ => "" }), r.chars().next().map_or(1, char::len_utf8)),
            };
            rest = rest.get(len..).unwrap_or("");
            match key {
                "esc" => drop(run("carbonian-quick", &["toggle"], 5, None)),
                "up" => self.mv(-1, 0),
                "down" => self.mv(1, 0),
                "left" => self.mv(0, -1),
                "right" => self.mv(0, 1),
                "act" => self.act(self.focus, false),
                "o" => {
                    self.more(self.focus);
                }
                "w" if self.focus < self.tiles.len() && self.tiles[self.focus].0 == "wifi" => self.act(self.focus, true),
                _ => {}
            }
        }
    }
}

pub fn main(once: bool) {
    // rfkill and friends live in /usr/sbin, which a user's PATH may not have
    let path = std::env::var("PATH").unwrap_or_default();
    // SAFETY: set before any thread is started.
    unsafe { std::env::set_var("PATH", format!("{path}:/usr/sbin:/sbin")) };
    let mut tiles: Vec<_> = TILES.to_vec();
    if dgpu().is_none() {
        tiles.retain(|t| t.0 != "dgpu"); // only a machine with a second GPU has the tile
    }
    let mut q = Quick {
        tiles,
        state: HashMap::new(),
        sliders: HashMap::new(),
        battery: String::new(),
        read_at: Instant::now(),
        focus: 0,
        armed: None,
        pending: None,
        hits: Vec::new(),
        slow: Slow::default(),
        p: Painter::default(),
        keys: if once { Cbreak::none() } else { Cbreak::on() },
    };
    q.read();
    if once {
        q.draw(false);
        return;
    }
    let mut panel = Panel::new("quick");
    q.screen_on();
    let mut was_shown = true;
    loop {
        // read and draw only while the panel is on screen; hidden, asleep until the compositor says it changed (a look a
        // second on an older shell); opened, it reads at once
        let shown = panel.shown();
        if shown {
            if !was_shown || q.read_at.elapsed() > Duration::from_secs(2) {
                q.read();
            }
            let full = panel.take_resized();
            q.draw(full);
        }
        was_shown = shown;
        if panel.wait(if shown { 0.5 } else { 60.0 }, true) {
            let k = read_keys();
            if shown {
                q.input(&k); // a key for a panel nobody sees is dropped
            }
        }
    }
}
