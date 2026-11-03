//! deck.conf (docs/configuration.md): /etc/carbonian/deck.conf, then ~/.config/carbonian/deck.conf, one
//! `key value` per line. Settings: the user's line wins. Keys: when the user's file has any `key` line,
//! its keys are the whole deck (the system's layout is a starting point, not merged into the user's).
//! And the palette, /var/lib/carbonian/palette/palette (`name=#rrggbb`), which colours every key.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

pub const SYSTEM: &str = "/etc/carbonian/deck.conf";
pub const PALETTE: &str = "/var/lib/carbonian/palette/palette";

/// One key of the deck.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Key {
    pub label: String,
    pub program: String,
    /// A palette name (accent, color1...) or #rrggbb: the glyph's and the pressed key's colour.
    pub color: Option<String>,
    /// `key N on PATH`: while PATH exists the key shows `label-on` and `color-on` instead (a state the key's
    /// program toggles: the voice core's mute is a file).
    pub on: Option<String>,
    pub label_on: Option<String>,
    pub color_on: Option<String>,
}

impl Key {
    /// Whether its `on` file is there now.
    pub fn lit(&self) -> bool {
        self.on.as_ref().is_some_and(|p| std::path::Path::new(&expand(p)).exists())
    }

    /// The key as it shows now: its `-on` look while lit.
    pub fn shown(&self) -> Key {
        let mut k = self.clone();
        if self.lit() {
            if let Some(l) = &self.label_on {
                k.label.clone_from(l);
            }
            if self.color_on.is_some() {
                k.color.clone_from(&self.color_on);
            }
        }
        k
    }
}

/// ~/ is the home
fn expand(p: &str) -> String {
    match p.strip_prefix("~/") {
        Some(rest) => format!("{}/{rest}", std::env::var("HOME").unwrap_or_default()),
        None => p.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conf {
    pub idle: Duration,
    pub brightness: u8,
    pub idle_brightness: u8,
    pub font: String,
    pub symbols: String,
    /// The labels' text, in pixels (a key is 72 or 96 pixels square).
    pub font_size: u32,
    /// By key number, from 1 (the top left key).
    pub keys: HashMap<usize, Key>,
}

impl Default for Conf {
    fn default() -> Conf {
        Conf {
            idle: Duration::from_secs(600),
            brightness: 70,
            idle_brightness: 10,
            font: "JetBrains Mono:bold".into(),
            symbols: "Symbols Nerd Font Mono".into(),
            font_size: 15,
            keys: HashMap::new(),
        }
    }
}

/// The user's file: `$XDG_CONFIG_HOME/carbonian/deck.conf` or `~/.config/carbonian/deck.conf`.
pub fn user_path() -> Option<PathBuf> {
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|x| !x.is_empty()) {
        return Some(PathBuf::from(x).join("carbonian/deck.conf"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/carbonian/deck.conf"))
}

/// "10min", "30s", "1h", "0": a duration (0 is never).
fn duration(v: &str) -> Option<Duration> {
    let split = v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len());
    let (n, unit) = v.split_at(split);
    let n: u64 = n.parse().ok()?;
    let secs = match unit {
        "" | "s" => n,
        "min" | "m" => n * 60,
        "h" => n * 3600,
        "ms" => return Some(Duration::from_millis(n)),
        _ => return None,
    };
    Some(Duration::from_secs(secs))
}

/// "70%" or "70".
fn percent(v: &str) -> Option<u8> {
    v.trim_end_matches('%')
        .parse::<u8>()
        .ok()
        .filter(|p| *p <= 100)
}

/// "16px" or "16".
fn pixels(v: &str) -> Option<u32> {
    v.trim_end_matches("px")
        .parse::<u32>()
        .ok()
        .filter(|p| (6..=64).contains(p))
}

/// Reads one file into `conf`; its keys go into `keys` (the caller decides whose keys win).
fn read(path: &str, conf: &mut Conf, keys: &mut HashMap<usize, Key>, problems: &mut Vec<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line
            .split_once(char::is_whitespace)
            .map_or((line, ""), |(k, v)| (k, v.trim()));
        let ok = match k {
            "idle" => duration(v).map(|d| conf.idle = d).is_some(),
            "brightness" => percent(v).map(|p| conf.brightness = p).is_some(),
            "idle-brightness" => percent(v).map(|p| conf.idle_brightness = p).is_some(),
            "font" if !v.is_empty() => {
                conf.font = v.into();
                true
            }
            "symbols" if !v.is_empty() => {
                conf.symbols = v.into();
                true
            }
            "font-size" => pixels(v).map(|p| conf.font_size = p).is_some(),
            "key" => key_line(v, keys),
            _ => false,
        };
        if !ok {
            problems.push(format!("{path}:{}: not understood: {line}", n + 1));
        }
    }
}

/// `key N label TEXT`, `key N program COMMAND`, `key N color NAME`, `key N on PATH`, `key N label-on TEXT`,
/// `key N color-on NAME`, `key N none`.
fn key_line(v: &str, keys: &mut HashMap<usize, Key>) -> bool {
    let mut it = v.splitn(3, char::is_whitespace);
    let (Some(n), Some(field)) = (it.next(), it.next()) else {
        return false;
    };
    let Ok(n) = n.parse::<usize>() else {
        return false;
    };
    if n == 0 {
        return false;
    }
    let rest = it.next().unwrap_or("").trim().to_string();
    if field == "none" {
        keys.remove(&n);
        return true;
    }
    let key = keys.entry(n).or_default();
    match field {
        "label" => key.label = rest.replace("\\n", "\n"),
        "program" => key.program = rest,
        "color" if !rest.is_empty() => key.color = Some(rest),
        "on" if !rest.is_empty() => key.on = Some(rest),
        "label-on" => key.label_on = Some(rest.replace("\\n", "\n")),
        "color-on" if !rest.is_empty() => key.color_on = Some(rest),
        _ => return false,
    }
    true
}

/// The configuration, and what in it could not be read.
pub fn load() -> (Conf, Vec<String>) {
    let mut conf = Conf::default();
    let mut problems = Vec::new();
    let mut system_keys = HashMap::new();
    read(SYSTEM, &mut conf, &mut system_keys, &mut problems);
    let mut user_keys = HashMap::new();
    if let Some(p) = user_path() {
        read(
            &p.to_string_lossy(),
            &mut conf,
            &mut user_keys,
            &mut problems,
        );
    }
    conf.keys = if user_keys.is_empty() {
        system_keys
    } else {
        user_keys
    };
    (conf, problems)
}

/// The palette's colours by name; a missing palette leaves the built-in greys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette(HashMap<String, [u8; 3]>);

pub fn hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

impl Palette {
    pub fn load() -> Palette {
        let mut m = HashMap::new();
        if let Ok(text) = fs::read_to_string(PALETTE) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=')
                    && let Some(c) = hex(v.trim())
                {
                    m.insert(k.trim().to_string(), c);
                }
            }
        }
        Palette(m)
    }

    /// A colour by palette name or #rrggbb, else `fallback`.
    pub fn get(&self, name: &str, fallback: [u8; 3]) -> [u8; 3] {
        hex(name)
            .or_else(|| self.0.get(name).copied())
            .unwrap_or(fallback)
    }
}

/// When the files last changed: a different answer means read them again.
pub fn stamp() -> Vec<Option<SystemTime>> {
    let mut paths = vec![PathBuf::from(SYSTEM), PathBuf::from(PALETTE)];
    if let Some(u) = user_path() {
        paths.push(u);
    }
    paths
        .iter()
        .map(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        assert_eq!(duration("10min"), Some(Duration::from_secs(600)));
        assert_eq!(duration("0"), Some(Duration::ZERO));
        assert_eq!(duration("3h"), Some(Duration::from_secs(10800)));
        assert_eq!(duration("ten"), None);
        assert_eq!(percent("70%"), Some(70));
        assert_eq!(percent("170%"), None);
        assert_eq!(pixels("16px"), Some(16));
    }

    #[test]
    fn keys() {
        let mut keys = HashMap::new();
        assert!(key_line("3 label Night\\nlight", &mut keys));
        assert!(key_line("3 program carbonian-ctl quick", &mut keys));
        assert!(key_line("3 color accent", &mut keys));
        assert_eq!(keys[&3].label, "Night\nlight");
        assert_eq!(keys[&3].program, "carbonian-ctl quick");
        assert!(key_line("3 none", &mut keys));
        assert!(keys.is_empty());
        assert!(!key_line("0 label x", &mut keys));
        assert!(!key_line("x label x", &mut keys));
    }

    #[test]
    fn colours() {
        assert_eq!(hex("#ffb000"), Some([0xff, 0xb0, 0x00]));
        assert_eq!(hex("ffb000"), None);
        let p = Palette(HashMap::from([("accent".to_string(), [1, 2, 3])]));
        assert_eq!(p.get("accent", [0; 3]), [1, 2, 3]);
        assert_eq!(p.get("#0a0b0c", [0; 3]), [10, 11, 12]);
        assert_eq!(p.get("nope", [9; 3]), [9; 3]);
    }
}
