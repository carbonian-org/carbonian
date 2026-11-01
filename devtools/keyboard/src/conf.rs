//! keyboard.conf (docs/configuration.md): /etc/carbonian/keyboard.conf, then ~/.config/carbonian/keyboard.conf,
//! which wins; one `key value` per line. The palette, /var/lib/carbonian/palette/palette, gives the colours.
//! And the state the two keys change (brightness, the Windows lock), kept in
//! ~/.local/state/carbonian/keyboard so a replug or a reboot finds it as it was left.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

pub const SYSTEM: &str = "/etc/carbonian/keyboard.conf";
pub const PALETTE: &str = "/var/lib/carbonian/palette/palette";

/// The brightness key's steps, brightest first.
pub const LEVELS: [u8; 4] = [100, 66, 33, 0];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conf {
    /// A palette name (accent, color4...) or #rrggbb: every key's colour.
    pub color: String,
    /// The Windows key's colour while it is locked.
    pub lock_color: String,
    /// The brightness when there is no saved state yet.
    pub brightness: u8,
}

impl Default for Conf {
    fn default() -> Conf {
        Conf {
            color: "accent".into(),
            lock_color: "color1".into(),
            brightness: 100,
        }
    }
}

fn home_dir(xdg: &str, fallback: &str) -> Option<PathBuf> {
    if let Some(x) = std::env::var_os(xdg).filter(|x| !x.is_empty()) {
        return Some(PathBuf::from(x));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback))
}

pub fn user_path() -> Option<PathBuf> {
    home_dir("XDG_CONFIG_HOME", ".config").map(|d| d.join("carbonian/keyboard.conf"))
}

fn state_path() -> Option<PathBuf> {
    home_dir("XDG_STATE_HOME", ".local/state").map(|d| d.join("carbonian/keyboard"))
}

/// "100%" or "100", one of the brightness key's steps (the nearest).
fn level(v: &str) -> Option<u8> {
    let p: u8 = v.trim_end_matches('%').parse().ok().filter(|p| *p <= 100)?;
    LEVELS.iter().copied().min_by_key(|l| l.abs_diff(p))
}

fn read(path: &str, conf: &mut Conf, problems: &mut Vec<String>) {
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
            "color" if !v.is_empty() => {
                conf.color = v.into();
                true
            }
            "lock-color" if !v.is_empty() => {
                conf.lock_color = v.into();
                true
            }
            "brightness" => level(v).map(|l| conf.brightness = l).is_some(),
            _ => false,
        };
        if !ok {
            problems.push(format!("{path}:{}: not understood: {line}", n + 1));
        }
    }
}

/// The configuration, and what in it could not be read.
pub fn load() -> (Conf, Vec<String>) {
    let mut conf = Conf::default();
    let mut problems = Vec::new();
    read(SYSTEM, &mut conf, &mut problems);
    if let Some(p) = user_path() {
        read(&p.to_string_lossy(), &mut conf, &mut problems);
    }
    (conf, problems)
}

/// What the brightness and lock keys left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub brightness: u8,
    pub windows_locked: bool,
}

impl State {
    pub fn load(conf: &Conf) -> State {
        let mut s = State {
            brightness: conf.brightness,
            windows_locked: false,
        };
        let Some(text) = state_path().and_then(|p| fs::read_to_string(p).ok()) else {
            return s;
        };
        for line in text.lines() {
            match line.split_once(' ') {
                Some(("brightness", v)) => s.brightness = level(v).unwrap_or(s.brightness),
                Some(("windows-lock", v)) => s.windows_locked = v.trim() == "on",
                _ => {}
            }
        }
        s
    }

    pub fn save(self) {
        let Some(p) = state_path() else { return };
        if let Some(dir) = p.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let text = format!(
            "# carbonian-keyboard's state: the brightness and Windows-lock keys (not a setting: keyboard.conf)\nbrightness {}%\nwindows-lock {}\n",
            self.brightness,
            if self.windows_locked { "on" } else { "off" }
        );
        if let Err(e) = fs::write(&p, text) {
            eprintln!("carbonian-keyboard: {}: {e}", p.display());
        }
    }

    /// The next step of the brightness key.
    pub fn next_brightness(&mut self) {
        let i = LEVELS
            .iter()
            .position(|l| *l == self.brightness)
            .unwrap_or(0);
        self.brightness = LEVELS[(i + 1) % LEVELS.len()];
    }
}

pub fn hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

/// The palette's colours by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette(HashMap<String, [u8; 3]>);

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
    fn levels() {
        assert_eq!(level("100%"), Some(100));
        assert_eq!(level("70%"), Some(66));
        assert_eq!(level("0"), Some(0));
        assert_eq!(level("150%"), None);
        let mut s = State {
            brightness: 100,
            windows_locked: false,
        };
        let seen: Vec<u8> = (0..5)
            .map(|_| {
                s.next_brightness();
                s.brightness
            })
            .collect();
        assert_eq!(seen, [66, 33, 0, 100, 66]);
    }

    #[test]
    fn colours() {
        assert_eq!(hex("#ffb000"), Some([0xff, 0xb0, 0x00]));
        let p = Palette(HashMap::from([("accent".to_string(), [1, 2, 3])]));
        assert_eq!(p.get("accent", [0; 3]), [1, 2, 3]);
        assert_eq!(p.get("#0a0b0c", [0; 3]), [10, 11, 12]);
    }
}
