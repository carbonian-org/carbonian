//! The month, today lit, the days with something planned in bold, and what comes next (calcurse's appointments and
//! events, 14 days). Every 30 s while shown.

use crate::common::{civil_from_days, days_from_civil, have, run, strftime, tm_of, today, weekday, Painter, Panel, A, B, D, R, REV};
use std::collections::BTreeMap;

const DAYS: i64 = 14;

/// {day: [(when, what)]} for the next days, from calcurse (days since 1970).
fn planned() -> BTreeMap<i64, Vec<(String, String)>> {
    let mut out: BTreeMap<i64, Vec<(String, String)>> = BTreeMap::new();
    if !have("calcurse") {
        return out;
    }
    let txt = run("calcurse", &["-Q", "--days", &DAYS.max(40).to_string()], 5, None);
    let mut day: Option<i64> = None;
    for line in txt.lines() {
        // "MM/DD/YY:" starts a day
        let b = line.as_bytes();
        if b.len() >= 9 && b[2] == b'/' && b[5] == b'/' && b[8] == b':' {
            let n = |s: &str| s.parse::<i64>().ok();
            day = match (n(&line[0..2]), n(&line[3..5]), n(&line[6..8])) {
                (Some(m), Some(d), Some(y)) if (1..=12).contains(&m) && (1..=31).contains(&d) => Some(days_from_civil(2000 + y, m, d)),
                _ => None,
            };
            continue;
        }
        let Some(dd) = day else { continue };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix(" - ") {
            // " - 14:00 -> 15:00", the message on the next line
            out.entry(dd).or_default().push((rest.split("->").next().unwrap_or("").trim().to_string(), String::new()));
        } else if let Some(rest) = line.strip_prefix(" * ") {
            out.entry(dd).or_default().push(("all day".into(), rest.trim_start_matches(['|', ' ']).trim().to_string()));
        } else if line.starts_with('\t')
            && let Some(last) = out.get_mut(&dd).and_then(|v| v.last_mut()).filter(|l| l.1.is_empty()) {
                last.1 = line.trim().to_string();
            }
    }
    out
}

/// ISO week number of a day.
fn iso_week(days: i64) -> i64 {
    let thursday = days - weekday(days) + 3;
    let (y, _, _) = civil_from_days(thursday);
    (thursday - days_from_civil(y, 1, 1)) / 7 + 1
}

fn draw(p: &mut Painter, full: bool) {
    let (cols, rows) = crate::common::size((60, 20));
    let t = today();
    let (ty, tm, _) = civil_from_days(t);
    let plan = planned();
    let marked: Vec<i64> =
        plan.keys().filter(|&&d| { let (y, m, _) = civil_from_days(d); (y, m) == (ty, tm) }).map(|&d| civil_from_days(d).2).collect();
    let pad = |s: String, w: usize| format!("{}{s}", " ".repeat(cols.saturating_sub(w) / 2));
    let mut lines = vec![String::new()];
    let title = strftime("%B %Y", &tm_of(t));
    lines.push(pad(format!("{A}{B}{title}{R}"), title.chars().count()));
    lines.push(pad(format!("{D}Wk  Mo Tu We Th Fr Sa Su{R}"), 23));
    let first = days_from_civil(ty, tm, 1);
    let mut d = first - weekday(first);
    loop {
        let mut cells = Vec::new();
        for k in 0..7 {
            let day = d + k;
            let (_, m, dn) = civil_from_days(day);
            let txt = format!("{dn:2}");
            cells.push(if m != tm {
                format!("{D}{txt}{R}")
            } else if day == t {
                format!("{REV}{txt}{R}")
            } else if marked.contains(&dn) {
                format!("{A}{B}{txt}{R}")
            } else {
                txt
            });
        }
        lines.push(pad(format!("{D}{:2}{R}  {}", iso_week(d), cells.join(" ")), 23));
        d += 7;
        if civil_from_days(d).1 != tm {
            break;
        }
    }
    lines.push(String::new());
    lines.push(format!("  {D}next {DAYS} days{R}"));
    let room = rows.saturating_sub(lines.len() + 1);
    let mut shown = 0;
    'days: for (&day, items) in &plan {
        if day < t || day > t + DAYS {
            continue;
        }
        for (when, what) in items {
            if shown >= room {
                break 'days;
            }
            let name = if day == t { "today".into() } else if day == t + 1 { "tomorrow".into() } else { strftime("%a %d", &tm_of(day)) };
            lines.push(format!("  {A}{name:<9}{R}{D}{when:<8}{R}{B}{what}{R}"));
            shown += 1;
        }
    }
    if shown == 0 {
        lines.push(format!("  {D}nothing planned (calcurse){R}"));
    }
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
        panel.wait(30.0, false);
    }
}
