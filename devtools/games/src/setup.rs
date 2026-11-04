//! `setup`: what carbonian-games needs and does not find, fetched from Valve's public downloads, and nothing
//! that is already there touched (an existing SteamCMD keeps its files and its login):
//!   SteamCMD     steamcmd_linux.tar.gz into ~/.local/share/Steam/steamcmd (it updates itself from then on)
//!   the runtime  SteamLinuxRuntime_sniper.tar.xz (checked against Valve's SHA256SUMS) into the library's
//!                common/, where an `update` of the runtime finds it (it is a Steam app: 1628350)
//! `login`: SteamCMD, in the runtime, asking for the password and Steam Guard on this terminal itself; this
//! program never sees them. SteamCMD keeps the login; every other command uses it.

use crate::conf::{self, Conf};
use crate::steamcmd;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

const STEAMCMD_URL: &str = "https://steamcdn-a.akamaihd.net/client/installer/steamcmd_linux.tar.gz";
const RUNTIME_BASE: &str = "https://repo.steampowered.com/steamrt3/images/latest-container-runtime-depot";
const RUNTIME_FILE: &str = "SteamLinuxRuntime_sniper.tar.xz";

fn sh(cmd: &mut Command, what: &str) -> Result<(), String> {
    let st = cmd.stdin(Stdio::null()).status().map_err(|e| format!("{what}: {e}"))?;
    if st.success() { Ok(()) } else { Err(format!("{what}: {st}")) }
}

fn fetch(url: &str, to: &Path) -> Result<(), String> {
    sh(Command::new("curl").args(["-fL", "--progress-bar", "-o"]).arg(to).arg(url), &format!("curl {url}"))
}

/// # Errors
/// A download or an unpacking that failed, or a runtime whose checksum is not Valve's.
pub fn setup(conf: &Conf) -> Result<(), String> {
    let home = conf::steam_home();
    let sc = home.join("steamcmd");
    if sc.join("steamcmd.sh").is_file() {
        println!("SteamCMD     {} (there: kept as it is)", sc.display());
    } else {
        fs::create_dir_all(&sc).map_err(|e| format!("{}: {e}", sc.display()))?;
        let tgz = sc.join(".steamcmd_linux.tar.gz");
        println!("SteamCMD     {STEAMCMD_URL}");
        fetch(STEAMCMD_URL, &tgz)?;
        sh(Command::new("tar").arg("-xzf").arg(&tgz).arg("-C").arg(&sc), "tar (SteamCMD)")?;
        let _ = fs::remove_file(&tgz);
        println!("SteamCMD     {} (it updates itself on its first run)", sc.display());
    }
    let rt = conf.runtime_dir();
    if rt.join("run").is_file() {
        println!("runtime      {} (there: kept as it is)", rt.display());
    } else {
        let parent = rt.parent().ok_or("the runtime directory has no parent")?;
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        let txz = parent.join(format!(".{RUNTIME_FILE}"));
        println!("runtime      {RUNTIME_BASE}/{RUNTIME_FILE}");
        fetch(&format!("{RUNTIME_BASE}/{RUNTIME_FILE}"), &txz)?;
        let sums = Command::new("curl")
            .args(["-fsSL", &format!("{RUNTIME_BASE}/SHA256SUMS")])
            .output()
            .map_err(|e| format!("curl SHA256SUMS: {e}"))?;
        let want = String::from_utf8_lossy(&sums.stdout)
            .lines()
            .find(|l| l.ends_with(RUNTIME_FILE))
            .and_then(|l| l.split_whitespace().next().map(str::to_owned))
            .ok_or("Valve's SHA256SUMS does not list the runtime")?;
        let got = Command::new("sha256sum").arg(&txz).output().map_err(|e| format!("sha256sum: {e}"))?;
        let got = String::from_utf8_lossy(&got.stdout).split_whitespace().next().unwrap_or("").to_owned();
        if got != want {
            let _ = fs::remove_file(&txz);
            return Err(format!("the runtime's sha256 is {got}, Valve's SHA256SUMS says {want}: not unpacked"));
        }
        sh(Command::new("tar").arg("-xJf").arg(&txz).arg("-C").arg(parent), "tar (runtime)")?;
        let _ = fs::remove_file(&txz);
        if !rt.join("run").is_file() {
            return Err(format!("the runtime unpacked, but {} has no `run`", rt.display()));
        }
        println!("runtime      {} (sha256 checked)", rt.display());
    }
    match conf.account() {
        Some(a) => println!("login        {a} (SteamCMD keeps it)"),
        None => println!("login        none yet: carbonian-games login ACCOUNT"),
    }
    Ok(())
}

/// SteamCMD's own login, on this terminal: it asks for the password and the Steam Guard code itself.
///
/// # Errors
/// No account named, no SteamCMD (setup), or SteamCMD failing.
pub fn login(conf: &Conf, account: Option<&str>) -> Result<(), String> {
    let account = account.map(str::to_owned).or_else(|| conf.account()).ok_or("usage: login ACCOUNT")?;
    if !account.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("{account:?}: an account name is letters, digits and _"));
    }
    println!("SteamCMD asks for {account}'s password and Steam Guard code itself; carbonian-games never sees them.");
    let st = login_command(conf, &account)?.status().map_err(|e| format!("SteamCMD: {e}"))?;
    if st.success() { Ok(()) } else { Err(format!("SteamCMD ended with {st}")) }
}

/// SteamCMD logging `account` in. It runs in the Steam Linux Runtime, a container whose launcher (pressure-vessel) does not hand the terminal on unless it is
/// asked to: SteamCMD's input was then not a terminal, it read the end of it at the `password:` prompt, and the login failed with "Invalid Password" before the
/// user could type anything. `PRESSURE_VESSEL_TERMINAL=tty` makes the input a terminal. Only here: the other commands read SteamCMD's output through a pipe,
/// which `tty` would take to the terminal.
fn login_command(conf: &Conf, account: &str) -> Result<std::process::Command, String> {
    let mut c = steamcmd::command(conf)?;
    c.args(["+login", account, "+quit"]).env("PRESSURE_VESSEL_TERMINAL", "tty");
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn the_login_gets_a_terminal_in_the_runtime() {
        let conf = Conf { steamcmd: Some("/bin/true".into()), ..Conf::default() };
        let c = login_command(&conf, "someone").unwrap();
        let env: Vec<_> = c.get_envs().collect();
        assert!(env.contains(&(OsStr::new("PRESSURE_VESSEL_TERMINAL"), Some(OsStr::new("tty")))));
        let args: Vec<_> = c.get_args().collect();
        assert_eq!(args, ["+login", "someone", "+quit"]);
    }

    #[test]
    fn other_commands_keep_their_output_in_a_pipe() {
        let conf = Conf { steamcmd: Some("/bin/true".into()), ..Conf::default() };
        let c = steamcmd::command(&conf).unwrap();
        assert!(c.get_envs().all(|(k, _)| k != OsStr::new("PRESSURE_VESSEL_TERMINAL")));
    }
}
