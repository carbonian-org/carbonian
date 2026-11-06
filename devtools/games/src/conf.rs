//! games.conf (docs/configuration.md): /etc/carbonian/games.conf, then ~/.config/carbonian/games.conf, which
//! wins; one `key value` per line, `#` comments. A bad line is reported and skipped, never fatal.
//!
//!   account NAME      the Steam account SteamCMD logs in as (default: the one SteamCMD remembers)
//!   library DIR       where games go, in Steam's layout: DIR/common/<game>, DIR/appmanifest_<appid>.acf
//!                     (default ~/steamapps)
//!   steamcmd PATH     SteamCMD on the system, as given (default: none; SteamCMD runs in the runtime below,
//!                     ~/.local/share/Steam/steamcmd/steamcmd.sh: the system needs no i386 libraries)
//!   runtime DIR       the Steam Linux Runtime it runs in (default <library>/common/SteamLinuxRuntime_sniper)
//!   window WxH        the size of the X screen a game marked x11 gets, a window (default: half the area of
//!                     the shell's active monitor, each side x 0.707; no fullscreen for now: the shell's
//!                     Alt+Tab cannot leave a fullscreen window yet)
//!
//! And per game (APPID as `list` shows it), as Steam's launch options:
//!   x11 APPID         the game needs X: it runs inside an Xwayland of its own (a window), closed with the game
//!   env APPID NAME=VALUE    one more environment variable (repeatable)
//!   args APPID ARGS   arguments after its own (split at spaces, "quotes" keep one)
//!
//! And games outside Steam (APPID in the three lines above may be their ID instead):
//!   local ID "Name" DIR PROGRAM [ARGS]   a game in DIR (PROGRAM is relative to it), listed and run like the others
//!   version ID TEXT                      its version, shown where a Steam game shows its build

use crate::local::{self, LocalGame};
use crate::vdf;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const SYSTEM: &str = "/etc/carbonian/games.conf";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conf {
    pub account: Option<String>,
    pub library: PathBuf,
    pub steamcmd: Option<PathBuf>,
    pub runtime: Option<PathBuf>,
    pub games: HashMap<u32, GameConf>,
    /// Games outside Steam, in the order the file names them.
    pub local: Vec<LocalGame>,
    /// The X screen of an x11 game: a window this size (None: half the monitor's area).
    pub window: Option<(u32, u32)>,
}

/// One game's launch options.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameConf {
    pub x11: bool,
    pub env: Vec<(String, String)>,
    pub args: String,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).filter(|x| !x.is_empty()).map_or_else(|| home().join(fallback), PathBuf::from)
}

/// ~/.local/share/Steam: SteamCMD's own home (its binary, updated by itself, and the login it keeps).
#[must_use]
pub fn steam_home() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("Steam")
}

/// ~/.cache/carbonian/games: what SteamCMD said last (the account's games), and its scripts.
#[must_use]
pub fn cache_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join("carbonian/games")
}

#[must_use]
pub fn user_path() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("carbonian/games.conf")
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
        Conf { account: None, library: home().join("steamapps"), steamcmd: None, runtime: None, games: HashMap::new(), local: Vec::new(), window: None }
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
                ("steamcmd", v) => self.steamcmd = Some(expand(v)),
                ("runtime", v) => self.runtime = Some(expand(v)),
                ("window", v) => match v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
                    Some((w, h)) if (320..=16384).contains(&w) && (200..=16384).contains(&h) => self.window = Some((w, h)),
                    _ => problems.push(bad("window: WxH, e.g. 1920x1080")),
                },
                ("local", v) => match local::words(v).as_slice() {
                    [id, name, dir, program, args @ ..] if local::valid_id(id) => {
                        self.local.retain(|g| &g.id != id);
                        self.local.push(LocalGame {
                            id: id.clone(),
                            name: name.clone(),
                            dir: expand(dir),
                            program: program.clone(),
                            args: args.join(" "),
                            version: String::new(),
                        });
                    }
                    _ => problems.push(bad("local: ID \"Name\" DIR PROGRAM [ARGS] (ID: letters, digits, - and _)")),
                },
                ("version", v) => match v.split_once(char::is_whitespace) {
                    Some((id, text)) if self.local.iter().any(|g| g.id == id) => {
                        if let Some(g) = self.local.iter_mut().find(|g| g.id == id) {
                            text.trim().clone_into(&mut g.version);
                        }
                    }
                    _ => problems.push(bad("version: ID TEXT, after the `local` line of that ID")),
                },
                ("x11" | "env" | "args", v) => {
                    let (id, rest) = v.split_once(char::is_whitespace).map_or((v, ""), |(a, b)| (a, b.trim()));
                    let Some(id) = id.parse::<u32>().ok().or_else(|| local::valid_id(id).then(|| local::appid(id))) else {
                        problems.push(bad(&format!("{key}: {id:?} is not an appid or a local ID")));
                        continue;
                    };
                    let g = self.games.entry(id).or_default();
                    match key {
                        "x11" if rest.is_empty() => g.x11 = true,
                        "x11" => problems.push(bad("x11: only the appid")),
                        "env" => match rest.split_once('=') {
                            Some((n, val)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
                                g.env.push((n.to_owned(), val.to_owned()));
                            }
                            _ => problems.push(bad("env: APPID NAME=VALUE")),
                        },
                        _ => rest.clone_into(&mut g.args),
                    }
                }
                _ => problems.push(bad(&format!("unknown key {key:?}"))),
            }
        }
    }

    /// The Steam Linux Runtime SteamCMD runs in.
    #[must_use]
    pub fn runtime_dir(&self) -> PathBuf {
        self.runtime.clone().unwrap_or_else(|| self.library.join("common/SteamLinuxRuntime_sniper"))
    }

    /// The account: games.conf's, else the one SteamCMD remembers (its config.vdf, after a `login`). SteamCMD keeps it in its own home, which depends on how it
    /// runs: Steam's data directory (`~/.local/share/Steam`) outside the runtime, `~/Steam` inside the Steam Linux Runtime's container (where `carbonian-games login`
    /// runs it), so both are looked at.
    #[must_use]
    pub fn account(&self) -> Option<String> {
        if self.account.is_some() {
            return self.account.clone();
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut homes = std::iter::once(steam_home()).chain(home.map(|h| h.join("Steam")));
        homes.find_map(|h| remembered_account(&h))
    }
}

/// The first account in `home`'s config/config.vdf.
fn remembered_account(home: &Path) -> Option<String> {
    let text = fs::read_to_string(home.join("config/config.vdf")).ok()?;
    let doc = vdf::parse(&text).ok()?;
    let accounts = doc.path("InstallConfigStore/Software/Valve/Steam/Accounts")?;
    accounts.pairs().first().map(|(name, _)| name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_remembered_account_is_read_from_a_steam_home() {
        let dir = std::env::temp_dir().join(format!("games-acct-{}", std::process::id()));
        fs::create_dir_all(dir.join("config")).unwrap();
        fs::write(
            dir.join("config/config.vdf"),
            "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"Accounts\"\n\t\t\t\t{\n\t\t\t\t\t\"someone_1\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"SteamID\"\t\t\"1\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n",
        )
        .unwrap();
        assert_eq!(remembered_account(&dir).as_deref(), Some("someone_1"));
        assert_eq!(remembered_account(&dir.join("nothing")), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_games_and_their_options() {
        let mut c = Conf::default();
        let mut p = Vec::new();
        c.apply(
            Path::new("s"),
            "local df \"Dwarf Fortress (classic)\" /games/df ./df -x\nversion df 0.47.05\nx11 df\nenv df A=1\nlocal bad id\nversion nope 1\n",
            &mut p,
        );
        assert_eq!(c.local.len(), 1);
        let g = c.local[0].game();
        assert_eq!((g.name.as_str(), g.installdir.as_str(), g.local.as_deref()), ("Dwarf Fortress (classic)", "/games/df", Some("0.47.05")));
        assert_eq!((g.launch[0].executable.as_str(), g.launch[0].arguments.as_str()), ("./df", "-x"));
        let own = &c.games[&g.appid];
        assert!(own.x11);
        assert_eq!(own.env, [("A".to_owned(), "1".to_owned())]);
        assert_eq!(p.len(), 2, "{p:?}");
    }

    #[test]
    fn keys_and_problems() {
        let mut c = Conf::default();
        let mut p = Vec::new();
        c.apply(
            Path::new("games.conf"),
            "# c\naccount someone_1\nlibrary /games/steam\nlibrary\ncolour red\naccount a b\n",
            &mut p,
        );
        assert_eq!(c.account.as_deref(), Some("someone_1"));
        assert_eq!(c.library, Path::new("/games/steam"));

        assert_eq!(
            p,
            [
                "games.conf:4: library: no value",
                "games.conf:5: unknown key \"colour\"",
                "games.conf:6: account: letters, digits and _ only"
            ]
        );

        let mut c2 = Conf::default();
        let mut p2 = Vec::new();
        c2.apply(Path::new("s"), "x11 427520\nenv 427520 SDL_X=1\nargs 427520 --a \"b c\"\nx11 no pe\nenv 1 =x\n", &mut p2);
        let g = &c2.games[&427_520];
        assert!(g.x11);
        assert_eq!(g.env, [("SDL_X".to_owned(), "1".to_owned())]);
        assert_eq!(g.args, "--a \"b c\"");
        assert_eq!(p2, ["s:4: x11: only the appid", "s:5: env: APPID NAME=VALUE"]);
    }
}
