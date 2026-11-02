//! What plays now (any MPRIS player: Spotatui, a browser, mpv), its progress, and the keys: space play/pause, n next,
//! p previous (when the pane has the keyboard). Every second while shown; nothing asked while hidden.

use crate::common::{read_keys, run, Cbreak, Painter, Panel, A, B, D, R};
use serde_json::Value;

const IFACE: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";

#[derive(Debug, Clone)]
struct Now {
    name: String,
    status: String,
    pos: f64,
    meta: serde_json::Map<String, Value>,
}

fn players() -> Vec<String> {
    run("busctl", &["--user", "list", "--no-legend"], 3, None)
        .lines()
        .filter(|l| l.starts_with("org.mpris.MediaPlayer2."))
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect()
}

fn read(name: &str) -> Option<Now> {
    let out = run("busctl", &["--user", "--json=short", "get-property", name, PATH, IFACE, "PlaybackStatus", "Position", "Metadata"], 3, None);
    let vals: Vec<Value> = out.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str(l).ok()).collect();
    let status = vals.first().and_then(|v| v["data"].as_str()).unwrap_or("Stopped").to_string();
    let pos = vals.get(1).and_then(|v| v["data"].as_f64()).unwrap_or(0.0);
    let mut meta = serde_json::Map::new();
    if let Some(m) = vals.get(2).and_then(|v| v["data"].as_object()) {
        for (k, v) in m {
            meta.insert(k.clone(), v["data"].clone());
        }
    }
    (!vals.is_empty()).then(|| Now { name: name.into(), status, pos, meta })
}

/// The one playing, else the first one there.
fn pick() -> Option<Now> {
    let mut best = None;
    for name in players() {
        let Some(n) = read(&name) else { continue };
        if n.status == "Playing" {
            return Some(n);
        }
        best = best.or(Some(n));
    }
    best
}

fn fmt(us: f64) -> String {
    let s = (us / 1_000_000.0) as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn draw(p: &mut Painter, full: bool, cur: Option<&Now>) {
    let (cols, rows) = crate::common::size((60, 8));
    let w = cols.saturating_sub(4).max(10);
    let mut out: Vec<String> = Vec::new();
    let title = cur.and_then(|c| c.meta.get("xesam:title")).and_then(Value::as_str).unwrap_or("");
    match cur {
        Some(c) if !title.is_empty() => {
            let artist = c.meta.get("xesam:artist").and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            let album = c.meta.get("xesam:album").and_then(Value::as_str).unwrap_or("");
            let length = c.meta.get("mpris:length").and_then(Value::as_f64).unwrap_or(0.0);
            let icon = if c.status == "Playing" { "▶" } else { "⏸" };
            out.push(String::new());
            out.push(format!("  {A}{icon}{R} {B}{}{R}", crate::common::cut(title, w.saturating_sub(3))));
            let mut second = format!("    {}", crate::common::cut(&artist, w.saturating_sub(4)));
            if !album.is_empty() {
                second += &crate::common::cut(&format!(" {D}· {album}{R}"), w + 8);
            }
            out.push(second);
            out.push(String::new());
            let bar = w.saturating_sub(14).max(8);
            let fill = if length > 0.0 { ((bar as f64 * c.pos / length) as usize).min(bar) } else { 0 };
            out.push(format!("  {D}{:>5}{R} {A}{}{R}{D}{}{R} {D}{}{R}", fmt(c.pos), "━".repeat(fill), "─".repeat(bar - fill), fmt(length)));
        }
        _ => {
            out.push(String::new());
            out.push(format!("  {D}nothing playing{R}"));
            out.push(format!("  {D}Spotatui, a browser or mpv show up here{R}"));
        }
    }
    out.push(format!("  {D}space play/pause  ·  n next  ·  p previous{R}"));
    out.truncate(rows);
    p.paint(&out, full);
}

fn command(cur: Option<&Now>, what: &str) {
    if let Some(c) = cur {
        run("busctl", &["--user", "call", &c.name, PATH, IFACE, what], 3, None);
    }
}

pub fn main(once: bool) {
    let mut p = Painter::default();
    if once {
        draw(&mut p, false, pick().as_ref());
        return;
    }
    let mut panel = Panel::new("widgets");
    let _keys = Cbreak::on();
    loop {
        if !panel.shown() {
            // nobody sees it: no D-Bus questions, asleep until the widgets are shown
            if panel.wait(1.0, true) {
                read_keys();
            }
            continue;
        }
        let cur = pick();
        let full = panel.take_resized();
        draw(&mut p, full, cur.as_ref());
        if panel.wait(1.0, true) {
            let k = read_keys();
            if k.contains(' ') {
                command(cur.as_ref(), "PlayPause");
            } else if k.contains('n') {
                command(cur.as_ref(), "Next");
            } else if k.contains('p') {
                command(cur.as_ref(), "Previous");
            }
        }
    }
}
