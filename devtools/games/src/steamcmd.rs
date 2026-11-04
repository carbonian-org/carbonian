//! Talking to Steam through SteamCMD, with the login it keeps (`@NoPromptForPassword`): this program never asks
//! for, reads or passes a password. Commands go in a runscript, so a thousand `app_info_print` fit.

use crate::conf::{self, Conf};
use std::fmt::Write as _;
use std::fs;
use std::io::Read as _;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

/// Runs `commands` after logging in, and returns what SteamCMD printed (colours removed).
///
/// # Errors
/// No account, SteamCMD missing, or the saved login refused: the message says what to do.
pub fn run(conf: &Conf, commands: &[String]) -> Result<String, String> {
    let mut text = String::new();
    run_lines(conf, &[], commands, &mut |l| {
        text.push_str(l);
        text.push('\n');
    }, &mut |_| ())?;
    Ok(text)
}

/// As [`run`], but hands each line to `line` as it comes (a line ends at `\n` or `\r`: SteamCMD redraws
/// progress with `\r`), and the child's pid to `started`, so it can be stopped. `before` goes before the login
/// (`@sSteamCmdForcePlatformType linux`, `force_install_dir DIR`).
///
/// # Errors
/// As [`run`], and SteamCMD exiting with a failure.
pub fn run_lines(
    conf: &Conf,
    before: &[String],
    commands: &[String],
    line: &mut dyn FnMut(&str),
    started: &mut dyn FnMut(u32),
) -> Result<(), String> {
    let account = conf.account().ok_or_else(|| {
        "no Steam account: log in once by hand, `/usr/games/steamcmd +login YOUR_ACCOUNT +quit`, \
         or set `account NAME` in ~/.config/carbonian/games.conf"
            .to_owned()
    })?;
    let dir = conf::cache_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut script = String::from("@NoPromptForPassword 1\n");
    for c in before {
        let _ = writeln!(script, "{c}");
    }
    let _ = writeln!(script, "login {account}");
    for c in commands {
        let _ = writeln!(script, "{c}");
    }
    script.push_str("quit\n");
    // One script per run: an install and a refresh may run at once.
    let path = dir.join(format!("script-{}-{}.txt", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    fs::write(&path, script).map_err(|e| format!("{}: {e}", path.display()))?;
    let child = Command::new(&conf.steamcmd)
        .arg("+runscript")
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            let _ = fs::remove_file(&path);
            return Err(format!("{}: {e} (apt install steamcmd)", conf.steamcmd.display()));
        }
    };
    started(child.id());
    let mut login = None;
    let mut first_error = None;
    let mut buf = Vec::new();
    let mut emit = |raw: &[u8]| {
        let l = strip_ansi(&String::from_utf8_lossy(raw));
        if l.contains("Logging in user") {
            login = Some(l.trim_end().ends_with("OK"));
        }
        if first_error.is_none() && (l.contains("FAILED") || l.contains("ERROR")) {
            first_error = Some(l.trim().to_owned());
        }
        line(&l);
    };
    if let Some(mut out) = child.stdout.take() {
        let mut chunk = [0u8; 8192];
        while let Ok(n) = out.read(&mut chunk) {
            if n == 0 {
                break;
            }
            for &b in &chunk[..n] {
                if b == b'\n' || b == b'\r' {
                    if !buf.is_empty() {
                        emit(&buf);
                        buf.clear();
                    }
                } else {
                    buf.push(b);
                }
            }
        }
    }
    if !buf.is_empty() {
        emit(&buf);
    }
    let status = child.wait();
    let _ = fs::remove_file(&path);
    if login != Some(true) {
        let why = first_error.map_or(String::new(), |e| format!(" ({e})"));
        return Err(format!(
            "SteamCMD could not log in as {account} with its saved login{why}; \
             log in once by hand: /usr/games/steamcmd +login {account} +quit"
        ));
    }
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(first_error.unwrap_or_else(|| format!("steamcmd exited with {s}"))),
        Err(e) => Err(format!("steamcmd: {e}")),
    }
}

static SEQ: AtomicU32 = AtomicU32::new(0);

/// Removes terminal escapes (`ESC [ ... letter`).
#[must_use]
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_goes() {
        assert_eq!(strip_ansi("\x1b[0mLoading...\x1b[1mOK\x1b[0m"), "Loading...OK");
    }

}
