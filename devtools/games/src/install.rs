//! Games in the library folder (games.conf `library`, ~/steamapps), in Steam's layout:
//!
//!   ~/steamapps/common/<installdir>/                     the game, where SteamCMD puts it (force_install_dir)
//!   ~/steamapps/common/<installdir>/steamapps/appmanifest_<appid>.acf   SteamCMD's own record of it
//!   ~/steamapps/appmanifest_<appid>.acf -> common/<installdir>/steamapps/appmanifest_<appid>.acf
//!
//! The link puts each manifest where Steam looks for it, without moving SteamCMD's: its next `app_update`
//! finds its record and only downloads what changed.

use crate::conf::Conf;
use crate::library::Game;
use crate::steamcmd;
use crate::vdf;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// What the library folder says of a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Absent,
    /// Fully installed: its size on disk and Steam's build id.
    Installed { bytes: u64, build: String },
    /// Started but not finished (a stopped or failed download): `install` again resumes it.
    Partial,
}

#[must_use]
pub fn game_dir(conf: &Conf, game: &Game) -> PathBuf {
    if game.local.is_some() {
        return PathBuf::from(&game.installdir);   // outside the library: games.conf names the folder
    }
    conf.library.join("common").join(&game.installdir)
}

fn manifest_link(conf: &Conf, appid: u32) -> PathBuf {
    conf.library.join(format!("appmanifest_{appid}.acf"))
}

fn manifest_relative(game: &Game) -> PathBuf {
    Path::new("common").join(&game.installdir).join(format!("steamapps/appmanifest_{}.acf", game.appid))
}

#[must_use]
pub fn state(conf: &Conf, game: &Game) -> State {
    if let Some(version) = &game.local {
        let dir = game_dir(conf, game);
        let program = game.launch.first().map_or(PathBuf::new(), |l| dir.join(l.executable.trim_start_matches(['/', '.']).trim_start_matches('/')));
        return if program.is_file() {
            State::Installed { bytes: crate::local::folder_size(&dir), build: version.clone() }
        } else {
            State::Absent
        };
    }
    let path = conf.library.join(manifest_relative(game));
    let Ok(text) = fs::read_to_string(&path) else {
        return if game_dir(conf, game).exists() { State::Partial } else { State::Absent };
    };
    let Ok(doc) = vdf::parse(&text) else { return State::Partial };
    let Some(app) = doc.get("AppState") else { return State::Partial };
    // StateFlags is a bit set; 4 = fully installed, anything else beside it = an update or a download pending.
    match app.text("StateFlags") {
        Some("4") => State::Installed {
            bytes: app.text("SizeOnDisk").and_then(|s| s.parse().ok()).unwrap_or(0),
            build: app.text("buildid").unwrap_or("").to_owned(),
        },
        _ => State::Partial,
    }
}

/// SteamCMD's download progress: "Update state (0x61) downloading, progress: 45.12 (1234 / 5678)".
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub what: String,
    pub percent: f32,
    pub done: u64,
    pub total: u64,
}

#[must_use]
pub fn progress(line: &str) -> Option<Progress> {
    let rest = line.trim().strip_prefix("Update state (")?;
    let (_, rest) = rest.split_once(") ")?;
    let (what, rest) = rest.split_once(", progress: ")?;
    let (pct, rest) = rest.split_once(" (")?;
    let (done, total) = rest.trim_end_matches(')').split_once(" / ")?;
    Some(Progress {
        what: what.trim().to_owned(),
        percent: pct.trim().parse().ok()?,
        done: done.trim().parse().ok()?,
        total: total.trim().parse().ok()?,
    })
}

/// Downloads (or resumes, or verifies) a game into the library folder and links its manifest.
/// `line` hears each line SteamCMD prints; `started` gets its pid.
///
/// # Errors
/// SteamCMD's, a game with no install folder, or the folder not writable.
pub fn install(
    conf: &Conf,
    game: &Game,
    line: &mut dyn FnMut(&str),
    started: &mut dyn FnMut(u32),
) -> Result<(), String> {
    if game.local.is_some() {
        return Err(format!("{} is not a Steam game: games.conf names its folder, and nothing downloads it", game.name));
    }
    if game.installdir.is_empty() || game.installdir.contains('/') || game.installdir.starts_with('.') {
        return Err(format!("{}: Steam gives no usable install folder ({:?})", game.name, game.installdir));
    }
    let dir = game_dir(conf, game);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let before = [
        "@sSteamCmdForcePlatformType linux".to_owned(),
        format!("force_install_dir \"{}\"", dir.display()),
    ];
    let mut success = false;
    let mut failure = None;
    steamcmd::run_lines(
        conf,
        &before,
        &[format!("app_update {} validate", game.appid)],
        &mut |l| {
            if l.starts_with("Success!") {
                success = true;
            } else if l.starts_with("ERROR!") {
                failure = Some(l.trim().to_owned());
            }
            line(l);
        },
        started,
    )?;
    if let Some(f) = failure {
        return Err(f);
    }
    if !success {
        return Err("SteamCMD ended without saying the game is installed".into());
    }
    link_manifest(conf, game)
}

/// Removes an installed (or partial) game: its folder under the library's common/ and the manifest link.
/// Returns the bytes freed.
///
/// # Errors
/// Not installed, or a folder name that would leave the library (refused, nothing removed).
pub fn uninstall(conf: &Conf, game: &Game) -> Result<u64, String> {
    if game.local.is_some() {
        return Err(format!("{} is not a Steam game: remove its folder and its `local` line yourself", game.name));
    }
    if game.installdir.is_empty() || game.installdir.contains('/') || game.installdir.starts_with('.') {
        return Err(format!("{}: no usable install folder ({:?})", game.name, game.installdir));
    }
    let dir = game_dir(conf, game);
    if !dir.is_dir() {
        return Err(format!("{} is not installed ({} missing)", game.name, dir.display()));
    }
    let bytes = match state(conf, game) {
        State::Installed { bytes, .. } => bytes,
        _ => 0,
    };
    fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let _ = fs::remove_file(manifest_link(conf, game.appid));
    Ok(bytes)
}

fn link_manifest(conf: &Conf, game: &Game) -> Result<(), String> {
    let link = manifest_link(conf, game.appid);
    let target = manifest_relative(game);
    if fs::read_link(&link).is_ok_and(|t| t == target) {
        return Ok(());
    }
    let _ = fs::remove_file(&link);
    std::os::unix::fs::symlink(&target, &link).map_err(|e| format!("{}: {e}", link.display()))
}

/// Half the area of the shell's active monitor (each side x sqrt(1/2), even numbers), as `carbonian-ctl
/// display` gives it ("ok extend screens=1 virtual=0 *DP-1:on@2560x1440": the `*` one); 1920x1080 without it.
#[must_use]
pub fn half_monitor() -> (u32, u32) {
    let out = std::process::Command::new("carbonian-ctl")
        .arg("display")
        .stderr(std::process::Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    monitor_of(&out).map_or((1920, 1080), |(w, h)| (half_side(w), half_side(h)))
}

fn half_side(v: u32) -> u32 {
    ((f64::from(v) * std::f64::consts::FRAC_1_SQRT_2) as u32) & !1
}

/// The active monitor's size in `carbonian-ctl display`'s answer: the `*` output, else the first one on.
fn monitor_of(out: &str) -> Option<(u32, u32)> {
    let outputs: Vec<&str> = out.split_whitespace().filter(|w| w.contains(":on@")).collect();
    let pick = outputs.iter().find(|w| w.starts_with('*')).or_else(|| outputs.first())?;
    let (w, h) = pick.split_once('@')?.1.split_once('x')?;
    Some((w.parse().ok()?, h.trim_end_matches(|c: char| !c.is_ascii_digit()).parse().ok()?))
}

/// "2.1 GB"
#[must_use]
pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u + 1 < UNITS.len() {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", UNITS[u]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_lines() {
        let p = progress(" Update state (0x61) downloading, progress: 45.12 (1234 / 5678)").unwrap();
        assert_eq!((p.what.as_str(), p.percent, p.done, p.total), ("downloading", 45.12, 1234, 5678));
        assert!(progress("Success! App '427520' fully installed.").is_none());
    }

    #[test]
    fn monitor_halves() {
        assert_eq!(monitor_of("ok extend screens=1 virtual=0 *DP-1:on@2560x1440"), Some((2560, 1440)));
        assert_eq!(monitor_of("ok extend screens=2 virtual=0 HDMI-A-1:on@1920x1080 *DP-1:on@3840x2160"), Some((3840, 2160)));
        assert_eq!(monitor_of("error: no shell"), None);
        assert_eq!((half_side(2560), half_side(1440)), (1810, 1018));
    }

    #[test]
    fn sizes() {
        assert_eq!(human(999), "999 B");
        assert_eq!(human(2_100_000_000), "2.1 GB");
    }
}

/// How a game starts: its first Linux launch entry, from its folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Inside an Xwayland of its own (games.conf `x11 APPID`), a window this size (games.conf `window`).
    pub x11: Option<(u32, u32)>,
}

impl Plan {
    /// As a shell line, for --dry-run and the log.
    #[must_use]
    pub fn shell(&self) -> String {
        let mut s = format!("cd {} &&", sh_quote(&self.dir.display().to_string()));
        if let Some((w, h)) = self.x11 {
            let _ = write!(
                s,
                " /usr/lib/carbonian/xcontainer/xwayland :N -geometry {w}x{h} -terminate 10 & env -u WAYLAND_DISPLAY DISPLAY=:N SDL_VIDEO_DRIVER=x11 SDL_VIDEODRIVER=x11"
            );
        }
        for (k, v) in &self.env {
            let _ = write!(s, " {k}={}", sh_quote(v));
        }
        s.push(' ');
        s.push_str(&sh_quote(&self.exe.display().to_string()));
        for a in &self.args {
            s.push(' ');
            s.push_str(&sh_quote(a));
        }
        s
    }

    #[must_use]
    pub fn command(&self) -> std::process::Command {
        let mut c = std::process::Command::new(&self.exe);
        c.args(&self.args).current_dir(&self.dir).envs(self.env.iter().map(|(k, v)| (k, v)));
        c
    }
}

fn sh_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+=:,@%".contains(c)) {
        s.to_owned()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Steam's `arguments`: words split at spaces, "double quotes" keep spaces in one.
fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The plan to start an installed game.
///
/// # Errors
/// Not installed, no Linux launch entry, or the entry's program missing.
pub fn plan(conf: &Conf, game: &Game) -> Result<Plan, String> {
    if !matches!(state(conf, game), State::Installed { .. }) {
        return Err(format!("{} is not installed (install it first)", game.name));
    }
    let launch = game.launch.first().ok_or_else(|| format!("{}: Steam lists no Linux way to start it", game.name))?;
    let root = game_dir(conf, game);
    let rel = |p: &str| root.join(p.trim_start_matches(['/', '.']).replace('\\', "/"));
    let exe = rel(&launch.executable);
    if !exe.is_file() {
        return Err(format!("{}: {} is missing (install again to verify)", game.name, exe.display()));
    }
    let dir = if launch.workingdir.is_empty() { root.clone() } else { rel(&launch.workingdir) };
    let id = game.appid.to_string();
    let own = conf.games.get(&game.appid).cloned().unwrap_or_default();
    let mut args = split_args(&launch.arguments);
    args.extend(split_args(&own.args));
    // What Steam sets for a game it starts; Steamworks reads the appid from them (without them a game may
    // ask to be restarted through Steam, and quit).
    let mut env = if game.local.is_some() { Vec::new() } else { vec![("SteamAppId".into(), id.clone()), ("SteamGameId".into(), id)] };
    env.extend(own.env);
    let window = conf.window.unwrap_or_else(half_monitor);
    Ok(Plan { dir, exe, args, env, x11: own.x11.then_some(window) })
}

#[cfg(test)]
mod plan_tests {
    use super::*;

    #[test]
    fn args_and_quotes() {
        assert_eq!(split_args(r#"-a "b c" "" d"#), ["-a", "b c", "", "d"]);
        assert_eq!(split_args("  "), Vec::<String>::new());
        assert_eq!(sh_quote("bin/x64/factorio"), "bin/x64/factorio");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
    }
}
