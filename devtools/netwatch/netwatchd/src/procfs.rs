//! Which process owns a socket: /proc/net/{tcp,udp}{,6} (port -> inode, uid), then
//! /proc/*/fd (inode -> pid), then /proc/PID (name, command line with secrets masked).

use std::collections::HashMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::unix::fs::MetadataExt;
use std::sync::{LazyLock, Mutex};

use regex::Regex;

use crate::json::Json;
use crate::sys;

/// An address of /proc/net (hex, host byte order per 32-bit word) as text; an IPv4-mapped
/// IPv6 address is given as IPv4.
pub fn hex_ip(h: &str) -> Option<String> {
    let b: Vec<u8> = (0..h.len())
        .step_by(2)
        .map(|i| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()))
        .collect::<Option<_>>()?;
    match b.len() {
        4 => Some(Ipv4Addr::new(b[3], b[2], b[1], b[0]).to_string()),
        16 => {
            let mut w = [0u8; 16];
            for (i, chunk) in b.chunks(4).enumerate() {
                for (j, x) in chunk.iter().rev().enumerate() {
                    w[i * 4 + j] = *x;
                }
            }
            let a = Ipv6Addr::from(w);
            Some(
                a.to_ipv4_mapped()
                    .map_or_else(|| a.to_string(), |v4| v4.to_string()),
            )
        }
        _ => None,
    }
}

pub fn norm_ip(s: &str) -> String {
    match s.parse::<IpAddr>() {
        Ok(IpAddr::V6(a)) => a
            .to_ipv4_mapped()
            .map_or_else(|| a.to_string(), |v4| v4.to_string()),
        Ok(a) => a.to_string(),
        Err(_) => s.to_string(),
    }
}

fn split_addr(s: &str) -> Option<(&str, u16)> {
    let (h, p) = s.split_once(':')?;
    Some((h, u16::from_str_radix(p, 16).ok()?))
}

/// (inode, uid) of the local socket with that source port; an exact match of the remote
/// end wins, otherwise the first socket bound to that port. None when it is gone.
pub fn find_socket(
    proto: &str,
    ver: u8,
    src: &str,
    sport: u16,
    dst: Option<&str>,
    dport: Option<u16>,
) -> Option<(u64, u32)> {
    let names: &[&str] = match (proto, ver) {
        ("tcp", 6) => &["tcp6"],
        ("tcp", _) => &["tcp", "tcp6"],
        (_, 6) => &["udp6"],
        _ => &["udp", "udp6"],
    };
    let src = norm_ip(src);
    let dst = dst.map(norm_ip);
    let mut best = None;
    for n in names {
        let Ok(text) = fs::read_to_string(format!("/proc/net/{n}")) else {
            continue;
        };
        for ln in text.lines().skip(1) {
            let p: Vec<&str> = ln.split_whitespace().collect();
            if p.len() < 10 {
                continue;
            }
            let Some((lh, lp)) = split_addr(p[1]) else {
                continue;
            };
            if lp != sport {
                continue;
            }
            let Ok(inode) = p[9].parse::<u64>() else {
                continue;
            };
            if inode == 0 {
                continue;
            }
            let Some(lip) = hex_ip(lh) else { continue };
            if lip != src && lip != "0.0.0.0" && lip != "::" {
                continue;
            }
            let Ok(uid) = p[7].parse::<u32>() else {
                continue;
            };
            let cand = (inode, uid);
            if let (Some(dst), Some(dport), Some((rh, rp))) = (&dst, dport, split_addr(p[2]))
                && hex_ip(rh).as_deref() == Some(dst.as_str())
                && rp == dport
            {
                return Some(cand);
            }
            best = best.or(Some(cand));
        }
    }
    best
}

fn pids() -> Vec<u32> {
    let Ok(rd) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    rd.filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok())
        .collect()
}

/// The process holding a socket inode; young processes first (likelier makers of a new socket).
pub fn pid_for_inode(inode: u64) -> Option<u32> {
    let want = format!("socket:[{inode}]");
    let mut all = pids();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.into_iter().find(|pid| {
        fs::read_dir(format!("/proc/{pid}/fd")).is_ok_and(|fds| {
            fds.filter_map(Result::ok)
                .any(|fd| fs::read_link(fd.path()).is_ok_and(|t| t.as_os_str() == want.as_str()))
        })
    })
}

/// Every socket inode held by a process, for the start-up snapshot: inode -> pid.
pub fn socket_owners() -> HashMap<u64, u32> {
    let mut found = HashMap::new();
    for pid in pids() {
        let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        for fd in fds.filter_map(Result::ok) {
            if let Ok(t) = fs::read_link(fd.path())
                && let Some(i) = t
                    .to_str()
                    .and_then(|s| s.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok())
            {
                found.entry(i).or_insert(pid);
            }
        }
    }
    found
}

static REDACT_FLAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^--?(pass(word|wd)?|token|secret|api[-_]?key|key|auth|cookie|bearer)\n?$")
        .expect("valid regex")
});
static REDACT_KV: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(pass(?:word|wd)?|token|secret|api[-_]?key|auth|cookie|bearer|key)=\S+")
        .expect("valid regex")
});
static REDACT_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(://[^/:@\s]+):[^@/\s]+@").expect("valid regex"));

/// A command line with passwords, tokens, keys and `user:pass@` masked, at most 500 characters.
pub fn redact_cmd(args: &[String]) -> String {
    let mut out: Vec<String> = Vec::with_capacity(args.len());
    let mut hide = false;
    for a in args {
        if hide {
            out.push("***".into());
            hide = false;
            continue;
        }
        if REDACT_FLAG.is_match(a) {
            hide = true;
            out.push(a.clone());
            continue;
        }
        let a = REDACT_KV.replace_all(a, "${1}=***");
        out.push(REDACT_URL.replace_all(&a, "${1}:***@").into_owned());
    }
    out.join(" ").chars().take(500).collect()
}

static USERS: LazyLock<Mutex<HashMap<u32, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn user_name(uid: u32) -> String {
    let mut m = USERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    m.entry(uid).or_insert_with(|| sys::user_name(uid)).clone()
}

const INTERP: [&str; 11] = [
    "python", "python3", "perl", "ruby", "node", "bash", "sh", "dash", "zsh", "php", "lua",
];

fn basename(s: &str) -> &str {
    s.rsplit('/').next().unwrap_or(s)
}

/// The name, command line, uid, user, exe and parent of a process as JSON, None when gone.
pub fn proc_info(pid: u32) -> Option<Json> {
    let base = format!("/proc/{pid}/");
    let comm = fs::read_to_string(format!("{base}comm"))
        .ok()?
        .trim()
        .to_string();
    let raw = fs::read(format!("{base}cmdline")).ok()?;
    let args: Vec<String> = raw
        .split(|&b| b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let uid = fs::metadata(&base).ok()?.uid();
    let exe = fs::read_link(format!("{base}exe"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned());
    let ppid = fs::read_to_string(format!("{base}stat"))
        .ok()
        .and_then(|st| {
            st.get(st.rfind(')')? + 2..)?
                .split_whitespace()
                .nth(1)?
                .parse::<i64>()
                .ok()
        });
    let mut name = comm.clone();
    if INTERP.contains(&comm.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'))
        && args.len() > 1
    {
        if let Some(a) = args[1..].iter().find(|a| !a.starts_with('-')) {
            name = basename(a).to_string();
        }
    } else if name.is_empty()
        && let Some(a0) = args.first()
    {
        name = basename(a0).to_string();
    }
    let cmd = redact_cmd(&args);
    let mut o = Json::obj();
    o.set("pid", pid)
        .set("name", name)
        .set(
            "cmd",
            if cmd.is_empty() {
                format!("[{comm}]")
            } else {
                cmd
            },
        )
        .set("uid", uid)
        .set("user", user_name(uid))
        .set("exe", exe)
        .set("ppid", ppid);
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts() {
        let a: Vec<String> = [
            "curl",
            "--password",
            "hunter2",
            "-u",
            "a",
            "https://u:pw@h/x?token=abc&y=1",
            "API_KEY=zzz",
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        let s = redact_cmd(&a);
        for secret in ["hunter2", "pw@", "abc", "zzz"] {
            assert!(!s.contains(secret), "{s}");
        }
    }

    #[test]
    fn proc_hex() {
        assert_eq!(hex_ip("0100007F").as_deref(), Some("127.0.0.1"));
        assert_eq!(
            hex_ip("0000000000000000FFFF00000100007F").as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(
            hex_ip("00000000000000000000000001000000").as_deref(),
            Some("::1")
        );
    }

    #[test]
    fn self_is_found() {
        let me = proc_info(std::process::id()).expect("own process");
        assert_eq!(
            me.get("pid"),
            Some(&Json::Int(i64::from(std::process::id())))
        );
    }
}
