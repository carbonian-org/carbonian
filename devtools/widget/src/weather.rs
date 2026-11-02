//! The weather (wttr.in) for the place in ~/.config/carbonian/weather, every 30 minutes: a drawing of the condition
//! with the temperature, then the next hours and the next days. Nothing is asked until a place is set (wttr.in would
//! otherwise guess it from the IP), nor while the widgets are hidden. The colours are the terminal's ANSI 0-15, so the
//! palette decides them; the drawings are ours, not wttr.in's. r asks again at once (a place just set, wttr.in back).

use crate::common::{days_from_civil, now, read_keys, run, today, weekday, Cbreak, Painter, Panel, B, D, R};
use serde_json::Value;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

const M: &str = "\x1b[35m";
const Y: &str = "\x1b[93m";
const W: &str = "\x1b[37m";
const BL: &str = "\x1b[34m";
const GR: &str = "\x1b[90m";
const BW: &str = "\x1b[97m";
const EVERY: Duration = Duration::from_mins(30);

fn place_file() -> String {
    let base = std::env::var("XDG_CONFIG_HOME").ok().filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    format!("{base}/carbonian/weather")
}

const SNOW: [i64; 20] = [179, 182, 185, 227, 230, 317, 320, 323, 326, 329, 332, 335, 338, 350, 362, 365, 368, 371, 374, 377];

/// Nerd Font weather icons (Symbols Nerd Font).
fn glyph(c: i64) -> &'static str {
    match c {
        113 => "\u{e30d}",                       // sunny
        116 => "\u{e302}",                       // partly cloudy
        119 | 122 => "\u{e312}",                 // cloudy
        143 | 248 | 260 => "\u{e313}",           // fog
        200 | 386 | 389 | 392 | 395 => "\u{e31d}", // thunder
        c if SNOW.contains(&c) => "\u{e31a}",    // snow, sleet
        _ => "\u{e318}",                         // rain, drizzle
    }
}

fn kind(c: i64, night: bool) -> &'static str {
    match c {
        113 => if night { "moon" } else { "sun" },
        116 => if night { "partn" } else { "part" },
        119 | 122 => "cloud",
        143 | 248 | 260 => "fog",
        200 | 386 | 389 | 392 | 395 => "thunder",
        c if SNOW.contains(&c) => "snow",
        302 | 308 | 314 | 356 | 359 => "heavy",
        _ => "rain",
    }
}

fn art(k: &str) -> [String; 5] {
    let s15 = " ".repeat(15);
    let a = |v: [&str; 5]| v.map(String::from);
    match k {
        "sun" => a([&format!("{Y}    \\   |   /    "), &format!("{Y}     .---.      "), &format!("{Y} ---(     )---  "), &format!("{Y}     `---'      "), &format!("{Y}    /   |   \\    ")]),
        "moon" => a([&format!("{BW}     _.._       "), &format!("{BW}   .' .-'`      "), &format!("{BW}  /  /          "), &format!("{BW}  |  |          "), &format!("{BW}  \\  '.___.;    ")]),
        "part" => a([&format!("{Y}   \\  /         "), &format!("{Y} _ /\"\"{W}.-.      "), &format!("{Y}   \\_{W}(   ).    "), &format!("{Y}   /{W}(___(__)   "), &s15]),
        "partn" => a([&format!("{BW}   _.._         "), &format!("{BW}  ' .-'{W}.-.    "), &format!("{BW}    / {W}(   ).   "), &format!("{W}     (___(__)  "), &s15]),
        "cloud" => a([&s15, &format!("{W}      .--.     "), &format!("{W}   .-(    ).   "), &format!("{W}  (___.__)__)  "), &s15]),
        "fog" => a([&s15, &format!("{GR} _ - _ - _ - _ "), &format!("{GR}  _ - _ - _ -  "), &format!("{GR} _ - _ - _ - _ "), &format!("{GR}  _ - _ - _ -  ")]),
        "heavy" => a([&format!("{W}      .-.      "), &format!("{W}     (   ).    "), &format!("{W}    (___(__)   "), &format!("{BL}    \\ \\ \\ \\    "), &format!("{BL}     \\ \\ \\ \\   ")]),
        "thunder" => a([&format!("{W}      .-.      "), &format!("{W}     (   ).    "), &format!("{W}    (___(__)   "), &format!("{Y}      /_ /_    "), &format!("{Y}       /  /    ")]),
        "snow" => a([&format!("{W}      .-.      "), &format!("{W}     (   ).    "), &format!("{W}    (___(__)   "), &format!("{BW}     *  *  *   "), &format!("{BW}    *  *  *    ")]),
        _ => a([&format!("{W}      .-.      "), &format!("{W}     (   ).    "), &format!("{W}    (___(__)   "), &format!("{BL}     ' ' ' '   "), &format!("{BL}    ' ' ' '    ")]),
    }
}

/// The temperature in big digits, three rows.
fn big(text: &str) -> [String; 3] {
    let dig = |c: char| -> [&str; 3] {
        match c {
            '0' => ["┌─┐", "│ │", "└─┘"], '1' => [" ╷ ", " │ ", " ╵ "], '2' => ["╶─┐", "┌─┘", "└─╴"],
            '3' => ["╶─┐", " ─┤", "╶─┘"], '4' => ["╷ ╷", "└─┤", "  ╵"], '5' => ["┌─╴", "└─┐", "╶─┘"],
            '6' => ["┌─╴", "├─┐", "└─┘"], '7' => ["╶─┐", "  │", "  ╵"], '8' => ["┌─┐", "├─┤", "└─┘"],
            '9' => ["┌─┐", "└─┤", "╶─┘"], '-' => ["   ", "───", "   "], _ => ["   ", "   ", "   "],
        }
    };
    let mut rows = [String::new(), String::new(), String::new()];
    for c in text.chars() {
        for (i, r) in rows.iter_mut().enumerate() {
            *r += dig(c)[i];
            *r += " ";
        }
    }
    rows
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => "?".into(),
        other => other.to_string(),
    }
}

fn num(v: &Value) -> i64 {
    v.as_str().and_then(|x| x.parse().ok()).or_else(|| v.as_i64()).unwrap_or(0)
}

fn date_of(v: &Value) -> Option<i64> {
    let d = v.as_str()?;
    let mut p = d.split('-').map(|x| x.parse::<i64>().ok());
    Some(days_from_civil(p.next()??, p.next()??, p.next()??))
}

fn render(d: &Value, place: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (tm, _) = now();
    let hour = i64::from(tm.tm_hour);
    if let Some(cur) = d["current_condition"].get(0) {
        let night = !(6..18).contains(&hour);
        let pic = art(kind(cur.get("weatherCode").map_or(122, num), night));
        let desc = cur["weatherDesc"].get(0).map(|x| s(&x["value"])).unwrap_or_default();
        let digits = big(&s(&cur["temp_C"]));
        let right = [
            format!("{M}{B}{place}{R}"),
            format!("{D}{}{R}", desc.trim()),
            format!("{B}{M}{}{R}", digits[0]),
            format!("{B}{M}{}{R}{M}°C{R}", digits[1]),
            format!("{B}{M}{}{R}", digits[2]),
            format!("{D}feels{R} {}°  {D}humidity{R} {}%", s(&cur["FeelsLikeC"]), s(&cur["humidity"])),
            format!("{D}wind{R} {} km/h  {D}rain{R} {} mm", s(&cur["windspeedKmph"]), cur["precipMM"].as_str().unwrap_or("0")),
        ];
        out.push(String::new());
        for i in 0..right.len().max(pic.len()) {
            let left = pic.get(i).cloned().unwrap_or_else(|| " ".repeat(15));
            out.push(format!(" {left}{R}  {}{R}", right.get(i).map_or("", String::as_str)));
        }
    }
    let now_min = today() * 1440 + hour * 60 + i64::from(tm.tm_min);
    let mut hours = Vec::new();
    for day in d["weather"].as_array().into_iter().flatten().take(2) {
        let Some(date) = date_of(&day["date"]) else { continue };
        for h in day["hourly"].as_array().into_iter().flatten() {
            let hh = num(&h["time"]) / 100;
            if date * 1440 + hh * 60 > now_min {
                hours.push((hh, h));
            }
        }
    }
    out.push(String::new());
    out.push(format!(" {M}next hours{R}"));
    let cells: Vec<String> = hours.iter().take(4).map(|(hh, h)| {
        let mut g = glyph(num(&h["weatherCode"]));
        if *hh >= 18 || *hh < 6 {
            g = match g { "\u{e30d}" => "\u{e32b}", "\u{e302}" => "\u{e37e}", other => other }; // at night: the moon, not the sun
        }
        format!("{D}{hh:02}h{R} {g} {B}{}°{R}", s(&h["tempC"]))
    }).collect();
    out.push(format!(" {}", cells.join("  ")));
    out.push(String::new());
    out.push(format!(" {M}next days{R}"));
    let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    for day in d["weather"].as_array().into_iter().flatten().skip(1).take(2) {
        let Some(date) = date_of(&day["date"]) else { continue };
        let hourly = day["hourly"].as_array().cloned().unwrap_or_default();
        let noon = hourly.get(4).cloned().unwrap_or(Value::Null);
        let rain = hourly.iter().map(|h| num(&h["chanceofrain"])).max().unwrap_or(0);
        let (_, _, dn) = crate::common::civil_from_days(date);
        out.push(format!(" {D}{} {dn:02}{R}  {}  {B}{}–{}°{R}  {D}rain {rain}%{R}",
            names[weekday(date) as usize], glyph(num(&noon["weatherCode"])), s(&day["mintempC"]), s(&day["maxtempC"])));
    }
    out
}

/// wttr.in's JSON for the place (curl: the TLS stays the system's).
fn fetch(place: &str) -> Option<Value> {
    let mut q = String::new();
    for b in place.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { q.push(b as char) } else { let _ = write!(q, "%{b:02X}"); }
    }
    let url = format!("https://wttr.in/{q}?format=j1");
    let out = run("curl", &["-fsS", "-m", "15", "-A", "curl/8 carbonian-widget-weather", &url], 20, None);
    serde_json::from_str(&out).ok()
}

pub fn main(once: bool) {
    let mut panel = Panel::new("widgets");
    let mut p = Painter::default();
    // the last answer: for which place, when
    let mut got: Option<(String, Instant, Option<Value>)> = None;
    let keys = if once { None } else { Some(Cbreak::on()) };
    loop {
        let mut wait = 30.0;
        if once || panel.shown() {
            let place = std::fs::read_to_string(place_file()).ok().and_then(|t| t.lines().next().map(|l| l.trim().to_string())).unwrap_or_default();
            let lines = if place.is_empty() {
                vec![String::new(), "  No place set.".into(), String::new(), format!("  echo \"Lisbon\" > {}", place_file())]
            } else {
                let stale = got.as_ref().is_none_or(|(pl, at, d)| pl != &place || at.elapsed() >= EVERY || (d.is_none() && at.elapsed() >= Duration::from_secs(300)));
                if stale {
                    got = Some((place.clone(), Instant::now(), fetch(&place)));
                }
                let (_, at, d) = got.as_ref().expect("fetched");
                wait = EVERY.saturating_sub(at.elapsed()).as_secs_f64().max(30.0);
                let mut lines = match d {
                    Some(d) => render(d, &place),
                    None => vec![String::new(), "  Weather: offline (wttr.in did not answer).".into()],
                };
                if keys.is_some() {
                    lines.push(String::new());
                    lines.push(format!("  {D}r refresh{R}"));
                }
                lines
            };
            let full = panel.take_resized();
            p.paint(&lines, full);
        }
        if once {
            return;
        }
        // r: forget the last answer, so the next look asks wttr.in again (the place file is read again too)
        if panel.wait(wait, keys.is_some()) && read_keys().contains(['r', 'R']) {
            got = None;
        }
    }
}
