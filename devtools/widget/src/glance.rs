//! The machine at a glance, in a few lines and no graphs (the hardware monitor is for that): the battery, the
//! temperature, the memory, the disk, the uptime. Every 5 s while shown.

use crate::common::{first, Painter, Panel, A, B, BAD, D, R, WARN};

fn battery() -> Option<(i64, String, String)> {
    let mut dirs: Vec<_> = std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|e| e.path()).collect();
    dirs.sort();
    for b in dirs.into_iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("BAT"))) {
        let f = |n: &str| first(&b.join(n).to_string_lossy());
        let Ok(cap) = f("capacity").parse::<i64>() else { continue };
        let status = f("status").to_lowercase();
        let num = |n: &str| f(n).parse::<f64>().unwrap_or(0.0);
        let (now, full, power) = (num("energy_now"), num("energy_full"), num("power_now"));
        let mut left = String::new();
        if power > 0.0 && (status == "discharging" || status == "charging") {
            let hours = if status == "discharging" { now / power } else { (full - now) / power };
            left = format!("{}h {:02}m", hours as i64, (hours * 60.0) as i64 % 60);
        }
        return Some((cap, status, left));
    }
    None
}

fn temperature() -> Option<i64> {
    let mut best = None;
    for z in std::fs::read_dir("/sys/class/thermal").ok()?.flatten() {
        let p = z.path();
        if !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("thermal_zone")) {
            continue;
        }
        let t = first(&p.join("temp").to_string_lossy());
        let kind = first(&p.join("type").to_string_lossy());
        if let Ok(v) = t.parse::<i64>()
            && (kind.contains("pkg") || kind.contains("cpu") || kind.contains("core") || best.is_none()) {
                best = Some(v / 1000);
            }
    }
    best
}

fn memory() -> (f64, f64) {
    let mut total = 0.0;
    let mut avail = 0.0;
    for line in first("/proc/meminfo").lines() {
        let mut w = line.split_whitespace();
        let (k, v) = (w.next().unwrap_or(""), w.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0));
        match k {
            "MemTotal:" => total = v,
            "MemAvailable:" => avail = v,
            _ => {}
        }
    }
    ((total - avail) / 1024.0 / 1024.0, total / 1024.0 / 1024.0)
}

fn uptime() -> String {
    let s = first("/proc/uptime").split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as u64;
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    format!("{}{h}h {m:02}m", if d > 0 { format!("{d}d ") } else { String::new() })
}

fn bar(frac: f64, width: usize, colour: &str) -> String {
    let n = ((frac * width as f64).round().max(0.0) as usize).min(width);
    format!("{colour}{}{R}{D}{}{R}", "━".repeat(n), "─".repeat(width - n))
}

fn draw(p: &mut Painter, full: bool) {
    let (cols, rows) = crate::common::size((50, 8));
    let w = cols.saturating_sub(36).clamp(8, 28);
    let mut lines = vec![String::new()];
    let mut row = |label: &str, frac: f64, text: String, colour: &str| {
        lines.push(format!("  {D}{label:<9}{R}{}  {text}", bar(frac, w, colour)));
    };
    if let Some((cap, status, left)) = battery() {
        let colour = if cap < 15 { BAD } else if cap < 30 { WARN } else { A };
        let extra: Vec<&str> = [status.as_str(), left.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
        row("battery", cap as f64 / 100.0, format!("{B}{cap}%{R} {D}{}{R}", extra.join(" ")), colour);
    }
    if let Some(t) = temperature() {
        let colour = if t >= 85 { BAD } else if t >= 75 { WARN } else { A };
        row("temp", (t - 30) as f64 / 65.0, format!("{B}{t}°C{R}"), colour);
    }
    let (used, total) = memory();
    row("memory", if total > 0.0 { used / total } else { 0.0 }, format!("{B}{used:.1}{R} {D}/ {total:.1} GiB{R}"), A);
    // SAFETY: statvfs fills our struct.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c"/".as_ptr(), &raw mut st) } == 0 {
        // u64::from: the fields are 32 bits on the Pi, 64 on the others (a no-op there)
        #[allow(clippy::useless_conversion)]
        let size = u64::from(st.f_frsize) as f64;
        #[allow(clippy::useless_conversion)]
        let (all, free) = (u64::from(st.f_blocks) as f64 * size, u64::from(st.f_bfree) as f64 * size);
        let used_b = all - free;
        let gib = 1024.0 * 1024.0 * 1024.0;
        row("disk", if all > 0.0 { used_b / all } else { 0.0 }, format!("{B}{:.0}{R} {D}/ {:.0} GiB{R}", used_b / gib, all / gib), A);
    }
    let load = first("/proc/loadavg").split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    lines.push(format!("  {D}{:<9}{R}{}   {D}load{R} {load:.2}", "uptime", uptime()));
    lines.truncate(rows);
    p.paint(&lines, full);
}

pub fn main(once: bool) {
    let mut panel = Panel::new("widgets");
    let mut p = Painter::default();
    loop {
        if once || panel.shown() {
            let full = panel.take_resized();
            draw(&mut p, full);
        }
        if once {
            return;
        }
        panel.wait(5.0, false);
    }
}
