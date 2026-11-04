//! steam.conf (docs/configuration.md): /etc/carbonian/steam.conf, then ~/.config/carbonian/steam.conf, which
//! wins; one `key value` per line, `#` comments. A bad line is reported and skipped, never fatal.
//!
//!   account NAME      the Steam account SteamCMD logs in as (default: the one SteamCMD remembers)
//!   library DIR       where games go, in Steam's layout: DIR/common/<game>, DIR/appmanifest_<appid>.acf
//!                     (default ~/steamapps)
//!   steamcmd PATH     SteamCMD (default /usr/games/steamcmd)

use crate::vdf;
use std::fs;
use std::path::{Path, PathBuf};

pub const SYSTEM: &str = "/etc/carbonian/steam.conf";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conf {
    pub account: Option<String>,
    pub library: PathBuf,
    pub steamcmd: PathBuf,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).filter(|x| !x.is_empty()).map_or_else(|| home().join(fallback), PathBuf::from)
}

/// ~/.cache/carbonian/steam: what SteamCMD said last (the account's games), and its scripts.
#[must_use]
pub fn cache_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join("carbonian/steam")
}

#[must_use]
pub fn user_path() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("carbonian/steam.conf")
}

/// `~/x` and `$HOME/x` as paths under the home directory.
fn expand(v: &str) -> PathBuf {
    if let Some(rest) = v.strip_prefix("~/").or_else(|| v.strip_prefix("$HOME/")) {
        home().join(rest)
    } else if v == "~" {
        home()
    } else {
        PathBuf::from(v)
    }
}

impl Default for Conf {
    fn default() -> Conf {
        Conf { account: None, library: home().join("steamapps"), steamcmd: PathBuf::from("/usr/games/steamcmd") }
    }
}

impl Conf {
    /// The system file, then the user's; problems go to `problems` as "file:line: what".
    #[must_use]
    pub fn load(problems: &mut Vec<String>) -> Conf {
        let mut conf = Conf::default();
        for path in [PathBuf::from(SYSTEM), user_path()] {
            if let Ok(text) = fs::read_to_string(&path) {
                conf.apply(&path, &text, problems);
            }
        }
        conf
    }

    fn apply(&mut self, path: &Path, text: &str, problems: &mut Vec<String>) {
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once(char::is_whitespace).map_or((line, ""), |(k, v)| (k, v.trim()));
            let bad = |what: &str| format!("{}:{}: {what}", path.display(), n + 1);
            match (key, value) {
                (_, "") => problems.push(bad(&format!("{key}: no value"))),
                ("account", v) if v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
                    self.account = Some(v.to_owned());
                }
                ("account", _) => problems.push(bad("account: letters, digits and _ only")),
                ("library", v) => self.library = expand(v),
                ("steamcmd", v) => self.steamcmd = expand(v),
                _ => problems.push(bad(&format!("unknown key {key:?}"))),
            }
        }
    }

    /// The account: steam.conf's, else the one SteamCMD remembers (its config.vdf, after a `login` by hand).
    #[must_use]
    pub fn account(&self) -> Option<String> {
        if self.account.is_some() {
            return self.account.clone();
        }
        let text = fs::read_to_string(home().join(".local/share/Steam/config/config.vdf")).ok()?;
        let doc = vdf::parse(&text).ok()?;
        let accounts = doc.path("InstallConfigStore/Software/Valve/Steam/Accounts")?;
        accounts.pairs().first().map(|(name, _)| name.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_problems() {
        let mut c = Conf::default();
        let mut p = Vec::new();
        c.apply(
            Path::new("steam.conf"),
            "# c\naccount someone_1\nlibrary /games/steam\nlibrary\ncolour red\naccount a b\n",
            &mut p,
        );
        assert_eq!(c.account.as_deref(), Some("someone_1"));
        assert_eq!(c.library, Path::new("/games/steam"));
        assert_eq!(
            p,
            [
                "steam.conf:4: library: no value",
                "steam.conf:5: unknown key \"colour\"",
                "steam.conf:6: account: letters, digits and _ only"
            ]
        );
    }
}
