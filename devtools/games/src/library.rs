//! The account's games: what `refresh` asks SteamCMD and keeps in ~/.cache/carbonian/games/apps.vdf, and how
//! each one runs here (native Linux, or the Steam Deck verdict on running it through Proton).

use crate::conf::{self, Conf};
use crate::steamcmd;
use crate::vdf::{self, Node};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// How a game runs here, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Runs {
    Native,
    DeckVerified,
    DeckPlayable,
    DeckUnknown,
    DeckUnsupported,
}

impl Runs {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Runs::Native => "native Linux",
            Runs::DeckVerified => "Proton: Deck verified",
            Runs::DeckPlayable => "Proton: Deck playable",
            Runs::DeckUnknown => "Proton: unknown",
            Runs::DeckUnsupported => "Proton: Deck unsupported",
        }
    }
}

/// One way of starting a game (the Linux entries of its config/launch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub executable: String,
    pub arguments: String,
    pub workingdir: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub appid: u32,
    pub name: String,
    pub demo: bool,
    pub runs: Runs,
    pub installdir: String,
    pub launch: Vec<Launch>,
    /// A game outside Steam (games.conf `local`): its version. None for a Steam game.
    pub local: Option<String>,
}

impl Game {
    /// A game or demo from its app_info node; None for tools, DLC, soundtracks...
    #[must_use]
    pub fn from_app(appid: u32, app: &Node) -> Option<Game> {
        let kind = app.text("common/type")?.to_ascii_lowercase();
        if kind != "game" && kind != "demo" {
            return None;
        }
        let native = app.text("common/oslist").unwrap_or("").split(',').any(|o| o.trim() == "linux");
        let runs = if native {
            Runs::Native
        } else {
            match app.text("common/steam_deck_compatibility/category") {
                Some("3") => Runs::DeckVerified,
                Some("2") => Runs::DeckPlayable,
                Some("1") => Runs::DeckUnsupported,
                _ => Runs::DeckUnknown,
            }
        };
        let launch = app
            .path("config/launch")
            .map(Node::pairs)
            .unwrap_or_default()
            .iter()
            .map(|(_, l)| l)
            .filter(|l| l.text("config/oslist").is_some_and(|o| o.split(',').any(|o| o.trim() == "linux")))
            .filter(|l| l.text("config/osarch").is_none_or(|a| a == "64"))
            .filter_map(|l| {
                Some(Launch {
                    executable: l.text("executable")?.to_owned(),
                    arguments: l.text("arguments").unwrap_or("").to_owned(),
                    workingdir: l.text("workingdir").unwrap_or("").to_owned(),
                    description: l.text("description").unwrap_or("").to_owned(),
                })
            })
            .collect();
        Some(Game {
            appid,
            name: app.text("common/name").unwrap_or("?").to_owned(),
            demo: kind == "demo",
            runs,
            installdir: app.text("config/installdir").unwrap_or("").to_owned(),
            launch,
            local: None,
        })
    }
}

/// Every `"ID" { ... }` block SteamCMD printed after a `MARKER ID, ...` line (`AppID : `, `PackageID : `).
#[must_use]
pub fn sections(text: &str, marker: &str) -> Vec<(u32, Node)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(marker) {
        let after = &rest[at + marker.len()..];
        let id = after.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("");
        let line_end = after.find('\n').map_or(after.len(), |n| n + 1);
        let body = &after[line_end..];
        rest = body;
        let Ok(id) = id.parse::<u32>() else { continue };
        if let Ok(((key, node), used)) = vdf::parse_one(body)
            && key == id.to_string()
        {
            out.push((id, node));
            rest = &body[used..];
        }
    }
    out
}

/// From `licenses_print`: every appid it names, and the packages whose app list it cut ("... (196 in total)").
#[must_use]
pub fn licenses(text: &str) -> (BTreeSet<u32>, Vec<u32>) {
    let mut apps = BTreeSet::new();
    let mut cut = Vec::new();
    let mut package = None;
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("License packageID ") {
            package = p.trim_end_matches(':').trim().parse::<u32>().ok();
        } else if let Some(list) = line.trim_start().strip_prefix("- Apps") {
            let list = list.trim_start_matches([' ', '\t', ':']);
            let (ids, total) = list.split_once('(').unwrap_or((list, ""));
            let ids: Vec<u32> = ids.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            let total: usize = total.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(ids.len());
            if ids.len() < total
                && let Some(p) = package
            {
                cut.push(p);
            }
            apps.extend(ids);
        }
    }
    (apps, cut)
}

/// ~/.cache/carbonian/games/apps.vdf
#[must_use]
pub fn cache_path() -> PathBuf {
    conf::cache_dir().join("apps.vdf")
}

/// Asks SteamCMD for the account's games and keeps their app_info (games and demos only).
/// `say` hears what it is doing.
///
/// # Errors
/// SteamCMD's (see [`steamcmd::run`]), or the cache not writable.
pub fn refresh(conf: &Conf, say: &mut dyn FnMut(&str)) -> Result<Vec<Game>, String> {
    say("licenses");
    let text = steamcmd::run(conf, &["licenses_print".into()])?;
    let (mut apps, cut) = licenses(&text);
    if !cut.is_empty() {
        say(&format!("{} licenses with long app lists", cut.len()));
        let cmds: Vec<String> = cut.iter().map(|p| format!("package_info_print {p}")).collect();
        let text = steamcmd::run(conf, &cmds)?;
        for (_, pkg) in sections(&text, "PackageID : ") {
            apps.extend(pkg.get("appids").map(Node::pairs).unwrap_or_default().iter().filter_map(|(_, v)| {
                if let Node::Text(t) = v { t.parse::<u32>().ok() } else { None }
            }));
        }
    }
    say(&format!("app info of {} apps", apps.len()));
    let mut cmds = vec!["app_info_update 1".to_owned()];
    cmds.extend(apps.iter().map(|a| format!("app_info_print {a}")));
    let text = steamcmd::run(conf, &cmds)?;
    let mut kept = Vec::new();
    let mut games = Vec::new();
    for (id, node) in sections(&text, "AppID : ") {
        if let Some(g) = Game::from_app(id, &node) {
            games.push(g);
            kept.push((id.to_string(), node));
        }
    }
    let path = cache_path();
    let tmp = path.with_extension("vdf.new");
    fs::write(&tmp, vdf::write(&Node::Block(kept))).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    sort(&mut games);
    Ok(games)
}

/// The games `refresh` kept; None before the first refresh.
///
/// # Errors
/// The cache unreadable or not VDF.
pub fn load() -> Result<Option<Vec<Game>>, String> {
    let path = cache_path();
    let Ok(text) = fs::read_to_string(&path) else { return Ok(None) };
    let doc = vdf::parse(&text).map_err(|e| format!("{}: {e} (run refresh again)", path.display()))?;
    let mut games: Vec<Game> = doc
        .pairs()
        .iter()
        .filter_map(|(id, node)| Game::from_app(id.parse().ok()?, node))
        .collect();
    sort(&mut games);
    Ok(Some(games))
}

/// The Steam games the cache kept and the ones games.conf names (`local`), in the list's order.
pub fn with_local(steam: Option<Vec<Game>>, conf: &Conf) -> Option<Vec<Game>> {
    let local: Vec<Game> = conf.local.iter().map(crate::local::LocalGame::game).collect();
    if steam.is_none() && local.is_empty() {
        return None;
    }
    let mut games = steam.unwrap_or_default();
    games.extend(local);
    sort(&mut games);
    Some(games)
}

fn sort(games: &mut [Game]) {
    games.sort_by_cached_key(|g| (g.runs, g.name.to_lowercase(), g.appid));
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACTORIO: &str = include_str!("../tests/data/factorio.vdf");

    #[test]
    fn factorio_is_native_with_one_linux_launch() {
        let doc = vdf::parse(FACTORIO).unwrap();
        let g = Game::from_app(427_520, doc.get("427520").unwrap()).unwrap();
        assert_eq!((g.name.as_str(), g.runs, g.installdir.as_str()), ("Factorio", Runs::Native, "Factorio"));
        assert_eq!(g.launch.len(), 1);
        assert_eq!(g.launch[0].executable, "bin/x64/factorio");
    }

    #[test]
    fn sections_among_steamcmd_chatter() {
        let text = format!(
            "Waiting for user info...OK\nAppID : 427520, change number : 1/1, last change : x\n{FACTORIO}\
             AppID : 9, change number : 1/1\n\"9\"\n{{\n}}\nUnloading Steam API...OK\n"
        );
        let s = sections(&text, "AppID : ");
        assert_eq!(s.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [427_520, 9]);
    }

    #[test]
    fn licenses_and_cut_lists() {
        let text = "License packageID 0:\n - State   : Active\n - Apps\t: 5, 7, 8, ... (196 in total)\n\
                    License packageID 342:\n - Apps\t: 8000,  (1 in total)\n";
        let (apps, cut) = licenses(text);
        assert_eq!(apps.into_iter().collect::<Vec<_>>(), [5, 7, 8, 8000]);
        assert_eq!(cut, [0]);
    }
}
