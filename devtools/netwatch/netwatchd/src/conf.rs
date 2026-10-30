//! netwatch.conf, the daemon's part: `interfaces`, `loopback`, `log-dir`, `keep`.
//! Same reading as `netwatchlib.read_conf`: `key value` or `key=value`, `#` comments,
//! the last line of a key wins. The daemon reads only /etc/carbonian/netwatch.conf.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

pub const CONF_SYSTEM: &str = "/etc/carbonian/netwatch.conf";
pub const DEFAULT_LOGDIR: &str = "/var/log/carbonian-netwatch";

#[derive(Clone, Debug, PartialEq)]
pub struct Conf {
    pub interfaces: Vec<String>,
    pub loopback: bool,
    pub log_dir: String,
    pub keep: f64,
}

/// `30d`, `280ms`, `2.5h`... in seconds; None when it cannot be read.
pub fn parse_duration(s: &str) -> Option<f64> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*([0-9]+(?:\.[0-9]+)?)\s*(ms|s|m|h|d|w)?\s*$").expect("valid regex")
    });
    let c = RE.captures(s)?;
    let n: f64 = c[1].parse().ok()?;
    let unit = match c.get(2).map_or("s", |m| m.as_str()) {
        "ms" => 0.001,
        "m" => 60.0,
        "h" => 3600.0,
        "d" => 86400.0,
        "w" => 604_800.0,
        _ => 1.0,
    };
    Some(n * unit)
}

/// One line to (key, value): `([A-Za-z0-9_-]+)\s*(?:=|\s)\s*(.*)$` on the stripped line.
fn split_line(ln: &str) -> Option<(String, String)> {
    let end = ln
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .unwrap_or(ln.len());
    if end == 0 {
        return None;
    }
    let (key, rest) = ln.split_at(end);
    let after = rest.trim_start();
    let value = if let Some(v) = after.strip_prefix('=') {
        v
    } else if rest.starts_with(char::is_whitespace) {
        after
    } else {
        return None;
    };
    Some((key.to_ascii_lowercase(), value.trim().to_string()))
}

/// Every key with its values in file order; a later file replaces a key, except the
/// list keys (`quiet`, `expect`), which collect.
pub fn read_conf(texts: &[String]) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for text in texts {
        let mut here: Vec<(String, Vec<String>)> = Vec::new();
        for ln in text.lines() {
            let ln = ln.trim();
            if ln.is_empty() || ln.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = split_line(ln) {
                match here.iter_mut().find(|(key, _)| *key == k) {
                    Some((_, vs)) => vs.push(v),
                    None => here.push((k, vec![v])),
                }
            }
        }
        for (k, v) in here {
            if k == "quiet" || k == "expect" {
                out.entry(k).or_default().extend(v);
            } else {
                out.insert(k, v);
            }
        }
    }
    out
}

pub fn from_text(text: &str) -> Conf {
    let raw = read_conf(&[text.to_string()]);
    let one = |k: &str, d: &str| {
        raw.get(k)
            .and_then(|v| v.last())
            .map_or_else(|| d.to_string(), Clone::clone)
    };
    let yes = |v: &str| matches!(v.to_ascii_lowercase().as_str(), "yes" | "on" | "true" | "1");
    let mut interfaces: Vec<String> = one("interfaces", "all")
        .split_whitespace()
        .map(String::from)
        .collect();
    if interfaces.is_empty() {
        interfaces = vec!["all".into()];
    }
    Conf {
        interfaces,
        loopback: yes(&one("loopback", "yes")),
        log_dir: one("log-dir", DEFAULT_LOGDIR),
        keep: parse_duration(&one("keep", "30d")).unwrap_or(30.0 * 86400.0),
    }
}

pub fn load() -> Conf {
    from_text(&std::fs::read_to_string(CONF_SYSTEM).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_like_netwatchlib() {
        let r = read_conf(&[
            "# c\nkeep 7d\nquiet a.org\nquiet b.org c.org\ninterfaces=wlp3s0\nbare\n".into(),
        ]);
        assert_eq!(r["keep"], ["7d"]);
        assert_eq!(r["quiet"], ["a.org", "b.org c.org"]);
        assert_eq!(r["interfaces"], ["wlp3s0"]);
        assert!(!r.contains_key("bare"));
        assert_eq!(parse_duration("30d"), Some(30.0 * 86400.0));
        assert_eq!(parse_duration("280ms"), Some(0.28));
        assert_eq!(parse_duration("soon"), None);
        let c = from_text("interfaces\nloopback off\nkeep = 2w\n");
        assert_eq!(c.interfaces, ["all"]);
        assert!(!c.loopback);
        assert_eq!(c.keep, 2.0 * 604_800.0);
    }
}
