//! The user's tasks (Taskwarrior), as a list in the house style: the selected one in the accent, what is due on the
//! right. Keys, with the pane in focus: j k / arrows move, space or x done, a add (Taskwarrior syntax: "call Ana
//! due:tomorrow +work"), D delete (asks), v the full VIT if installed, r refresh. Taskwarrior asks to create ~/.taskrc
//! the first time: it is made quietly, with the 16-colour theme.

use crate::common::{have, read_keys, run, strftime, tm_of, today, unblock_for, Cbreak, Painter, Panel, A, B, BAD, D, R, REV, WARN};
use serde_json::Value;

fn rc() -> String {
    std::env::var("TASKRC").unwrap_or_else(|_| format!("{}/.taskrc", std::env::var("HOME").unwrap_or_default()))
}

fn task(args: &[&str], input: Option<&str>) -> String {
    let mut all = vec!["rc.confirmation=no", "rc.verbose=nothing", "rc.json.array=on"];
    all.extend_from_slice(args);
    run("task", &all, 10, input)
}

fn setup() {
    let rc = rc();
    if !std::path::Path::new(&rc).exists() {
        task(&["version"], Some("yes\n"));
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&rc).ok();
        if let Some(f) = f.as_mut() {
            use std::io::Write;
            let _ = f.write_all(b"\n# colours of the tasks: 16 colours, so the palette decides them\ninclude /usr/share/taskwarrior/dark-16.theme\n");
        }
    }
}

fn load() -> Vec<Value> {
    let mut items: Vec<Value> = serde_json::from_str(&task(&["status:pending", "export"], None)).unwrap_or_default();
    items.sort_by(|a, b| {
        let u = |t: &Value| t["urgency"].as_f64().unwrap_or(0.0);
        u(b).total_cmp(&u(a))
    });
    items
}

/// "overdue", "today", "tomorrow" or the day, and its colour.
fn due_text(t: &Value) -> (String, &'static str) {
    let Some(d) = t["due"].as_str() else { return (String::new(), D) };
    // 20261102T150000Z, UTC: the local day of it
    let n = |r: std::ops::Range<usize>| d.get(r).and_then(|s| s.parse::<i64>().ok());
    let (Some(y), Some(mo), Some(da), Some(h), Some(mi), Some(s)) = (n(0..4), n(4..6), n(6..8), n(9..11), n(11..13), n(13..15)) else {
        return (String::new(), D);
    };
    let secs = crate::common::days_from_civil(y, mo, da) * 86400 + h * 3600 + mi * 60 + s;
    let tm = crate::common::local(secs);
    let day = crate::common::days_from_civil(i64::from(tm.tm_year) + 1900, i64::from(tm.tm_mon) + 1, i64::from(tm.tm_mday));
    match day - today() {
        n if n < 0 => ("overdue".into(), BAD),
        0 => ("today".into(), WARN),
        1 => ("tomorrow".into(), D),
        _ => (strftime("%a %d", &tm_of(day)), D),
    }
}

fn line_for(t: &Value, width: usize, selected: bool) -> String {
    let mark = if t["priority"].as_str() == Some("H") { format!("{A}{B}!{R}") } else if t.get("start").is_some() { "●".into() } else { "○".into() };
    let (when, colour) = due_text(t);
    let mut extra: Vec<String> = t["project"].as_str().map(|p| vec![p.to_string()]).unwrap_or_default();
    if let Some(tags) = t["tags"].as_array() {
        extra.extend(tags.iter().filter_map(Value::as_str).map(|g| format!("+{g}")));
    }
    let extra = extra.join(" ");
    let meta = if !extra.is_empty() && !when.is_empty() { format!("{extra}  {when}") } else { format!("{extra}{when}") };
    let mut desc = t["description"].as_str().unwrap_or("").to_string();
    let mlen = meta.chars().count();
    let room = width as i64 - 6 - if mlen > 0 { mlen as i64 + 2 } else { 0 };
    if desc.chars().count() as i64 > room && room > 1 {
        desc = format!("{}…", crate::common::cut(&desc, room as usize - 1));
    }
    let gap = " ".repeat((width as i64 - 6 - desc.chars().count() as i64 - mlen as i64).max(1) as usize);
    let body = format!("  {mark} {desc}{gap}");
    if selected {
        return format!("{REV}{body}{meta} {R}");
    }
    let lead = if !extra.is_empty() && !when.is_empty() { format!("{extra}  ") } else { extra };
    format!("{body}{D}{lead}{R}{colour}{when}{R}")
}

#[derive(Debug)]
struct State {
    items: Vec<Value>,
    sel: usize,
    top: usize,
    footer: String,
}

fn draw(p: &mut Painter, full: bool, s: &mut State, prompt: Option<&str>) {
    let (cols, rows) = crate::common::size((60, 14));
    let room = rows.saturating_sub(4).max(1);
    let sel = s.sel.min(s.items.len().saturating_sub(1));
    if sel < s.top {
        s.top = sel;
    }
    if sel >= s.top + room {
        s.top = sel + 1 - room;
    }
    let mut lines = vec![String::new(), format!("  {A}{B}Tasks{R}  {D}{} pending{R}", s.items.len()), String::new()];
    if s.items.is_empty() {
        lines.push(format!("  {D}nothing to do: press a to add{R}"));
    }
    for (i, t) in s.items.iter().enumerate().skip(s.top).take(room) {
        lines.push(line_for(t, cols, i == sel));
    }
    while lines.len() < rows.saturating_sub(1) {
        lines.push(String::new());
    }
    let hint = format!("  {D}a add  ·  space done  ·  j k move{}{R}", if have("vit") { "  ·  v vit" } else { "" });
    lines.push(prompt.map_or_else(|| if s.footer.is_empty() { hint } else { s.footer.clone() }, String::from));
    lines.truncate(rows);
    p.paint(&lines, full);
}

/// A line typed at the bottom (Enter takes it, Esc drops it).
fn read_line(p: &mut Painter, s: &mut State, prompt: &str) -> String {
    let mut buf = String::new();
    loop {
        draw(p, false, s, Some(&format!("  {A}{prompt}{R} {buf}█")));
        let k = read_keys();
        if k.is_empty() || k == "\r" || k == "\n" {
            return buf.trim().to_string();
        }
        if k == "\x1b" {
            return String::new();
        }
        if k == "\x7f" || k == "\x08" {
            buf.pop();
        } else if !k.starts_with('\x1b') {
            buf.extend(k.chars().filter(|c| !c.is_control()));
        }
    }
}

pub fn main(once: bool) {
    setup();
    let mut p = Painter::default();
    let mut s = State { items: load(), sel: 0, top: 0, footer: String::new() };
    if once {
        draw(&mut p, false, &mut s, None);
        return;
    }
    let mut panel = Panel::new("widgets");
    let mut keys = Cbreak::on();
    loop {
        if !panel.shown() {
            // nobody sees it: no task export, asleep until the widgets are shown
            if panel.wait(5.0, true) {
                read_keys();
            }
            if panel.shown() {
                s.items = load(); // opened: the tasks as they are now
            }
            continue;
        }
        let full = panel.take_resized();
        draw(&mut p, full, &mut s, None);
        if !panel.wait(5.0, true) {
            s.items = load(); // no key in 5 s (or the panel changed): the tasks again
            continue;
        }
        let k = read_keys();
        s.footer.clear();
        let n = s.items.len();
        let sel = s.sel.min(n.saturating_sub(1));
        match k.as_str() {
            "j" | "\x1b[B" if n > 0 => s.sel = (sel + 1).min(n - 1),
            "k" | "\x1b[A" if n > 0 => s.sel = sel.saturating_sub(1),
            " " | "x" if n > 0 => {
                if let Some(u) = s.items[sel]["uuid"].as_str() {
                    task(&[u, "done"], None);
                }
                s.items = load();
            }
            "a" => {
                let text = read_line(&mut p, &mut s, "add:");
                if !text.is_empty() {
                    let mut args = vec!["add"];
                    args.extend(text.split_whitespace());
                    task(&args, None);
                    s.items = load();
                    s.sel = 0;
                }
            }
            "D" if n > 0 => {
                let desc = crate::common::cut(s.items[sel]["description"].as_str().unwrap_or(""), 30);
                if read_line(&mut p, &mut s, &format!("delete “{desc}”? (y)")).eq_ignore_ascii_case("y") {
                    if let Some(u) = s.items[sel]["uuid"].as_str() {
                        task(&[u, "delete"], None);
                    }
                    s.items = load();
                }
            }
            "v" if have("vit") => {
                keys.pause();
                let mut cmd = std::process::Command::new("vit");
                let home = std::env::var("HOME").unwrap_or_default();
                if std::env::var_os("VIT_DIR").is_none() && !std::path::Path::new(&format!("{home}/.vit")).exists() {
                    cmd.env("VIT_DIR", "/etc/carbonian/vit");
                }
                unblock_for(&mut cmd);
                print!("\x1b[?25h\x1b[2J");
                let _ = std::io::Write::flush(&mut std::io::stdout());
                let _ = cmd.status();
                keys.resume();
                s.items = load();
                p.paint(&[], true);
            }
            "r" => s.items = load(),
            _ => {}
        }
    }
}
