//! What the launcher lists: every application (.desktop files: its name and how to start it, with a
//! Nerd Font glyph by its icon or category) and every command on the PATH (executable files only, none
//! from an sbin, none that launcher.conf hides). Built once, then kept: at each opening only the
//! directories (and the two launcher.conf files) are looked at again, and a directory whose time
//! changed is read again alone.

use nucleo_matcher::Utf32String;
use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The glyph before a command's name (a shell prompt).
pub const CMD_GLYPH: char = '\u{f489}';

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    App,
    Cmd,
}

#[derive(Debug)]
pub struct Item {
    pub kind: Kind,
    pub glyph: char,
    /// What is shown and matched: an app's Name, a command's file name.
    pub name: String,
    /// The shell line that starts it: an app's Exec (field codes removed), a command's name.
    pub run: String,
    /// `name` for the matcher.
    pub key: Utf32String,
}

/// An application read from a .desktop file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub exec: String,
    pub glyph: char,
}

/// A directory and what was read from it, with its time then (None: it was not there).
#[derive(Debug)]
struct Dir<T> {
    path: PathBuf,
    mtime: Option<SystemTime>,
    entries: Vec<T>,
}

#[derive(Debug)]
pub struct Index {
    apps: Vec<Dir<App>>,
    cmds: Vec<Dir<String>>,
    confs: Vec<(PathBuf, Option<SystemTime>)>,
    hidden: HashSet<String>,
    pub items: Vec<Item>,
    /// `$XDG_CACHE_HOME/carbonian/launcher.cache`: the directories as last read.
    cache: Option<PathBuf>,
}

#[derive(Debug)]
enum Entries {
    Apps(Vec<App>),
    Cmds(Vec<String>),
}

type Cached = std::collections::HashMap<(Kind, PathBuf), (Option<SystemTime>, Entries)>;

/// The cache file read back; empty when it is missing or not understood.
fn load_cache(path: &Path) -> Cached {
    let mut m = Cached::new();
    let Ok(text) = fs::read_to_string(path) else {
        return m;
    };
    let mut lines = text.lines();
    if lines.next() != Some("carbonian-launcher-cache 1") {
        return m;
    }
    let mut cur: Option<(Kind, PathBuf, Option<SystemTime>, Entries)> = None;
    let finish = |m: &mut Cached, cur: Option<(Kind, PathBuf, Option<SystemTime>, Entries)>| {
        if let Some((k, p, t, e)) = cur {
            m.insert((k, p), (t, e));
        }
    };
    for line in lines {
        if let Some(rest) = line.strip_prefix("dir\t") {
            finish(&mut m, cur.take());
            let mut f = rest.splitn(3, '\t');
            let (Some(kind), Some(time), Some(p)) = (f.next(), f.next(), f.next()) else {
                return Cached::new();
            };
            let t = time.split_once('.').and_then(|(s, n)| {
                Some(
                    SystemTime::UNIX_EPOCH
                        + std::time::Duration::new(s.parse().ok()?, n.parse().ok()?),
                )
            });
            cur = match kind {
                "app" => Some((Kind::App, PathBuf::from(p), t, Entries::Apps(Vec::new()))),
                "cmd" => Some((Kind::Cmd, PathBuf::from(p), t, Entries::Cmds(Vec::new()))),
                _ => return Cached::new(),
            };
        } else if let Some(rest) = line.strip_prefix('\t') {
            match &mut cur {
                Some((_, _, _, Entries::Apps(v))) => {
                    let f: Vec<&str> = rest.split('\t').collect();
                    let [name, exec, glyph] = f[..] else {
                        return Cached::new();
                    };
                    v.push(App {
                        name: name.to_string(),
                        exec: exec.to_string(),
                        glyph: glyph.chars().next().unwrap_or(CMD_GLYPH),
                    });
                }
                Some((_, _, _, Entries::Cmds(v))) => v.push(rest.to_string()),
                None => return Cached::new(),
            }
        } else {
            return Cached::new();
        }
    }
    finish(&mut m, cur);
    m
}

fn mtime(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn env_dir(var: &str, home_rel: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(home_rel),
    }
}

/// The PATH's directories, with /usr/games added when it is not there (as carbonian-launch did), and
/// without those of an sbin (daemons).
#[must_use]
pub fn path_dirs(path: &str) -> Vec<PathBuf> {
    let mut v: Vec<&str> = path.split(':').collect();
    if !v.contains(&"/usr/games") {
        v.push("/usr/games");
    }
    let mut seen = HashSet::new();
    v.into_iter()
        .filter(|d| !d.is_empty() && !d.ends_with("/sbin") && *d != "sbin" && seen.insert(*d))
        .map(PathBuf::from)
        .collect()
}

impl Index {
    /// The places to read, from the environment: `XDG_DATA_HOME`'s applications first (the user's
    /// wins over /usr/local's and /usr's), then the PATH, then the two launcher.conf files.
    #[must_use]
    pub fn from_env() -> Index {
        let apps = vec![
            env_dir("XDG_DATA_HOME", ".local/share").join("applications"),
            PathBuf::from("/usr/local/share/applications"),
            PathBuf::from("/usr/share/applications"),
        ];
        let path = std::env::var("PATH").unwrap_or_default();
        let confs = vec![
            PathBuf::from("/etc/carbonian/launcher.conf"),
            env_dir("XDG_CONFIG_HOME", ".config").join("carbonian/launcher.conf"),
        ];
        let cache = env_dir("XDG_CACHE_HOME", ".cache").join("carbonian/launcher.cache");
        Index::new(apps, path_dirs(&path), confs, Some(cache))
    }

    /// The list of these directories and files; with a cache file, the directories whose time is the
    /// one the cache has are taken from it, not read (a start in a few milliseconds, not a stat of every
    /// command).
    #[must_use]
    pub fn new(
        apps: Vec<PathBuf>,
        cmds: Vec<PathBuf>,
        confs: Vec<PathBuf>,
        cache: Option<PathBuf>,
    ) -> Index {
        let mut idx = Index {
            apps: apps
                .into_iter()
                .map(|path| Dir {
                    path,
                    mtime: None,
                    entries: Vec::new(),
                })
                .collect(),
            cmds: cmds
                .into_iter()
                .map(|path| Dir {
                    path,
                    mtime: None,
                    entries: Vec::new(),
                })
                .collect(),
            confs: confs.into_iter().map(|p| (p, None)).collect(),
            hidden: HashSet::new(),
            items: Vec::new(),
            cache,
        };
        idx.read_all();
        idx
    }

    fn read_all(&mut self) {
        let mut cached = self.cache.as_deref().map(load_cache).unwrap_or_default();
        let mut read = false;
        for d in &mut self.apps {
            d.mtime = mtime(&d.path);
            match cached.remove(&(Kind::App, d.path.clone())) {
                Some((t, Entries::Apps(e))) if t == d.mtime => d.entries = e,
                _ => {
                    d.entries = read_apps(&d.path);
                    read = true;
                }
            }
        }
        for d in &mut self.cmds {
            d.mtime = mtime(&d.path);
            match cached.remove(&(Kind::Cmd, d.path.clone())) {
                Some((t, Entries::Cmds(e))) if t == d.mtime => d.entries = e,
                _ => {
                    d.entries = read_cmds(&d.path);
                    read = true;
                }
            }
        }
        for c in &mut self.confs {
            c.1 = mtime(&c.0);
        }
        self.hidden = read_hidden(self.confs.iter().map(|c| c.0.as_path()));
        self.build();
        if read {
            self.save_cache();
        }
    }

    /// The directories' times and entries, for the next start (written whole, then renamed).
    fn save_cache(&self) {
        use std::fmt::Write as _;
        let Some(path) = &self.cache else { return };
        let mut s = String::from("carbonian-launcher-cache 1\n");
        let time = |t: Option<SystemTime>| {
            t.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map_or("-".to_string(), |d| {
                    format!("{}.{:09}", d.as_secs(), d.subsec_nanos())
                })
        };
        let clean = |p: &Path| {
            p.to_str()
                .filter(|s| !s.contains(['\t', '\n']))
                .map(str::to_string)
        };
        for d in &self.apps {
            let Some(p) = clean(&d.path) else { continue };
            let _ = writeln!(s, "dir\tapp\t{}\t{p}", time(d.mtime));
            for a in d
                .entries
                .iter()
                .filter(|a| !(a.name.contains(['\t', '\n']) || a.exec.contains(['\t', '\n'])))
            {
                let _ = writeln!(s, "\t{}\t{}\t{}", a.name, a.exec, a.glyph);
            }
        }
        for d in &self.cmds {
            let Some(p) = clean(&d.path) else { continue };
            let _ = writeln!(s, "dir\tcmd\t{}\t{p}", time(d.mtime));
            for c in &d.entries {
                let _ = writeln!(s, "\t{c}");
            }
        }
        let Some(parent) = path.parent() else { return };
        let tmp = path.with_extension(format!("tmp{}", std::process::id()));
        if fs::create_dir_all(parent).is_ok()
            && fs::write(&tmp, s).is_ok()
            && fs::rename(&tmp, path).is_err()
        {
            let _ = fs::remove_file(&tmp);
        }
    }

    /// Looks at the directories and launcher.conf again (one stat each) and reads again only what
    /// changed. True when the list changed.
    pub fn refresh(&mut self) -> bool {
        let mut changed = false;
        for d in &mut self.apps {
            let t = mtime(&d.path);
            if t != d.mtime {
                d.mtime = t;
                d.entries = read_apps(&d.path);
                changed = true;
            }
        }
        for d in &mut self.cmds {
            let t = mtime(&d.path);
            if t != d.mtime {
                d.mtime = t;
                d.entries = read_cmds(&d.path);
                changed = true;
            }
        }
        let mut conf_changed = false;
        for c in &mut self.confs {
            let t = mtime(&c.0);
            if t != c.1 {
                c.1 = t;
                conf_changed = true;
            }
        }
        if conf_changed {
            let h = read_hidden(self.confs.iter().map(|c| c.0.as_path()));
            if h != self.hidden {
                self.hidden = h;
                changed = true;
            }
        }
        if changed {
            self.build();
            self.save_cache();
        }
        changed
    }

    fn build(&mut self) {
        // the apps: one per name, the first directory's (the user's) winning; sorted by name
        let mut seen = HashSet::new();
        let mut apps: Vec<&App> = self
            .apps
            .iter()
            .flat_map(|d| &d.entries)
            .filter(|a| seen.insert(a.name.as_str()))
            .collect();
        apps.sort_by_cached_key(|a| (sort_key(&a.name), a.name.as_str()));
        // the commands: one per name, sorted, without the hidden ones
        let mut cmds: Vec<&str> = self
            .cmds
            .iter()
            .flat_map(|d| &d.entries)
            .map(String::as_str)
            .filter(|c| !self.hidden.contains(*c))
            .collect();
        cmds.sort_by_cached_key(|c| (sort_key(c), *c));
        cmds.dedup();
        let mut items = Vec::with_capacity(apps.len() + cmds.len());
        for a in apps {
            items.push(Item {
                kind: Kind::App,
                glyph: a.glyph,
                name: a.name.clone(),
                run: a.exec.clone(),
                key: Utf32String::from(a.name.as_str()),
            });
        }
        for c in cmds {
            items.push(Item {
                kind: Kind::Cmd,
                glyph: CMD_GLYPH,
                name: c.to_string(),
                run: c.to_string(),
                key: Utf32String::from(c),
            });
        }
        self.items = items;
    }
}

/// Sorted as `sort` does in a UTF-8 locale, near enough: letters before case, punctuation last.
fn sort_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A command's name as the launcher takes it: a letter, then letters, digits, `_`, `+` or `-`.
#[must_use]
pub fn command_name_ok(n: &str) -> bool {
    let mut c = n.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic())
        && c.all(|x| x.is_ascii_alphanumeric() || matches!(x, '_' | '+' | '-'))
}

/// The executable files of a directory (symbolic links followed; no directories), by name.
fn read_cmds(dir: &Path) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        if !command_name_ok(name) {
            continue;
        }
        // metadata follows a symbolic link (find -L); the owner's x bit (find -perm -u+x)
        if let Ok(m) = fs::metadata(e.path())
            && m.is_file()
            && m.permissions().mode() & 0o100 != 0
        {
            v.push(name.to_string());
        }
    }
    v
}

/// The apps of a directory's .desktop files, in file name order.
fn read_apps(dir: &Path) -> Vec<App> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
        .collect();
    files.sort();
    files
        .iter()
        .filter_map(|f| fs::read_to_string(f).ok())
        .filter_map(|t| parse_desktop(&t))
        .collect()
}

/// An application from a .desktop file's text: its [Desktop Entry]'s first Name and Exec (the field
/// codes such as %U taken out), or None when it has neither, or says `NoDisplay` or `Hidden`.
#[must_use]
pub fn parse_desktop(text: &str) -> Option<App> {
    let (mut name, mut exec, mut icon, mut cats) = (None, None, None, None);
    let mut main = false;
    for line in text.lines() {
        if line.starts_with('[') {
            main = line == "[Desktop Entry]";
            continue;
        }
        if !main {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k {
            "Name" if name.is_none() => name = Some(v),
            "Exec" if exec.is_none() => exec = Some(v),
            "Icon" if icon.is_none() => icon = Some(v.to_lowercase()),
            "Categories" if cats.is_none() => cats = Some(v.to_lowercase()),
            "NoDisplay" | "Hidden" if v == "true" => return None,
            _ => {}
        }
    }
    let (name, exec) = (
        name.filter(|n| !n.is_empty())?,
        exec.filter(|e| !e.is_empty())?,
    );
    Some(App {
        name: name.to_string(),
        exec: strip_field_codes(exec),
        glyph: app_glyph(icon.as_deref().unwrap_or(""), cats.as_deref().unwrap_or("")),
    })
}

/// Exec without its field codes (%f %F %u %U %d %D %n %N %i %c %k %v %m) and the space before each.
#[must_use]
pub fn strip_field_codes(exec: &str) -> String {
    let mut out = String::with_capacity(exec.len());
    let mut it = exec.chars().peekable();
    while let Some(c) = it.next() {
        if c == '%' && it.peek().is_some_and(|n| "fFuUdDnNickvm".contains(*n)) {
            it.next();
            if out.ends_with(' ') {
                out.pop();
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// A Nerd Font glyph for an app: by its icon's name first, then by its categories.
#[must_use]
pub fn app_glyph(icon: &str, categories: &str) -> char {
    let cat = |names: &[&str]| categories.split(';').any(|c| names.contains(&c));
    if icon.contains("firefox") {
        '\u{f269}'
    } else if icon.contains("chrom") {
        '\u{f268}'
    } else if ["gimp", "inkscape", "krita"]
        .iter()
        .any(|n| icon.contains(n))
    {
        '\u{f1c5}'
    } else if cat(&["webbrowser"]) {
        '\u{f0ac}'
    } else if cat(&["filemanager"]) {
        '\u{f07b}'
    } else if cat(&["terminalemulator"]) {
        '\u{f120}'
    } else if cat(&["texteditor"]) {
        '\u{f044}'
    } else if cat(&["development", "ide"]) {
        '\u{f121}'
    } else if cat(&["graphics", "photography"]) {
        '\u{f1c5}'
    } else if cat(&["video", "player", "tv"]) {
        '\u{f03d}'
    } else if cat(&["audio", "music"]) {
        '\u{f001}'
    } else if cat(&["office"]) {
        '\u{f1c2}'
    } else if cat(&["game"]) {
        '\u{f11b}'
    } else if cat(&["settings", "system"]) {
        '\u{f013}'
    } else if cat(&["network"]) {
        '\u{f0ac}'
    } else {
        '\u{f2d0}'
    }
}

/// The names the `hide` lines of the launcher.conf files leave out (a `#` ends a line).
fn read_hidden<'a>(files: impl Iterator<Item = &'a Path>) -> HashSet<String> {
    let mut h = HashSet::new();
    for f in files {
        if let Ok(t) = fs::read_to_string(f) {
            h.extend(parse_hidden(&t));
        }
    }
    h
}

/// The names of a launcher.conf's `hide NAME...` lines.
#[must_use]
pub fn parse_hidden(text: &str) -> Vec<String> {
    let mut v = Vec::new();
    for line in text.lines() {
        let mut w = line.split_whitespace();
        if w.next() == Some("hide") {
            v.extend(w.take_while(|x| !x.starts_with('#')).map(str::to_string));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry() {
        let t = "[Desktop Entry]\nName=Firefox ESR\nName[pt]=Firefox\nExec=/usr/lib/firefox-esr/firefox-esr %u\nIcon=firefox-esr\nCategories=Network;WebBrowser;\n[Desktop Action new]\nName=New Window\nExec=firefox --new-window\n";
        let a = parse_desktop(t).unwrap();
        assert_eq!(a.name, "Firefox ESR");
        assert_eq!(a.exec, "/usr/lib/firefox-esr/firefox-esr");
        assert_eq!(a.glyph, '\u{f269}');
    }

    #[test]
    fn desktop_hidden_or_incomplete() {
        assert!(parse_desktop("[Desktop Entry]\nName=X\nExec=x\nNoDisplay=true\n").is_none());
        assert!(parse_desktop("[Desktop Entry]\nName=X\nExec=x\nHidden=true\n").is_none());
        assert!(parse_desktop("[Desktop Entry]\nName=X\n").is_none());
        assert!(parse_desktop("[Other]\nName=X\nExec=x\n").is_none());
        assert!(parse_desktop("[Desktop Entry]\nName=X\nExec=x\nNoDisplay=false\n").is_some());
    }

    #[test]
    fn field_codes() {
        assert_eq!(strip_field_codes("foo %U"), "foo");
        assert_eq!(strip_field_codes("foo %f --bar %i"), "foo --bar");
        assert_eq!(strip_field_codes("echo 100%% %F"), "echo 100%%");
        assert_eq!(strip_field_codes("env A=1 b"), "env A=1 b");
    }

    #[test]
    fn glyphs() {
        assert_eq!(app_glyph("org.gimp.gimp", ";graphics;"), '\u{f1c5}');
        assert_eq!(app_glyph("foot", "system;terminalemulator;"), '\u{f120}');
        assert_eq!(app_glyph("x", "audio;video;"), '\u{f03d}');
        assert_eq!(app_glyph("", ""), '\u{f2d0}');
    }

    #[test]
    fn names_and_hide() {
        assert!(command_name_ok("g++"));
        assert!(command_name_ok("x86_64-linux-gnu-gcc"));
        assert!(!command_name_ok("[")); // test's other name
        assert!(!command_name_ok("2to3"));
        assert!(!command_name_ok("foo.sh"));
        assert_eq!(
            parse_hidden("# x\nhide GET HEAD # and\nhide POST\nhidden x\n"),
            ["GET", "HEAD", "POST"]
        );
        let d = path_dirs("/usr/local/bin:/usr/bin:/usr/sbin:/sbin:/usr/bin");
        assert_eq!(
            d,
            [
                PathBuf::from("/usr/local/bin"),
                PathBuf::from("/usr/bin"),
                PathBuf::from("/usr/games")
            ]
        );
    }

    #[test]
    fn index_dirs() {
        let base = std::env::temp_dir().join(format!("cl-index-{}", std::process::id()));
        let (a1, a2, bin, conf) = (
            base.join("a1"),
            base.join("a2"),
            base.join("bin"),
            base.join("launcher.conf"),
        );
        for d in [&a1, &a2, &bin] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(
            a1.join("x.desktop"),
            "[Desktop Entry]\nName=Zed\nExec=zed-user\n",
        )
        .unwrap();
        fs::write(
            a2.join("x.desktop"),
            "[Desktop Entry]\nName=Zed\nExec=zed-system\n",
        )
        .unwrap();
        fs::write(
            a2.join("y.desktop"),
            "[Desktop Entry]\nName=alpha\nExec=alpha %F\n",
        )
        .unwrap();
        for (n, mode) in [
            ("ls", 0o755),
            ("cat", 0o755),
            ("data", 0o644),
            ("GET", 0o755),
        ] {
            fs::write(bin.join(n), "").unwrap();
            fs::set_permissions(bin.join(n), fs::Permissions::from_mode(mode)).unwrap();
        }
        fs::create_dir_all(bin.join("subdir")).unwrap();
        fs::write(&conf, "hide GET\n").unwrap();
        let mut idx = Index::new(
            vec![a1.clone(), a2.clone()],
            vec![bin.clone()],
            vec![conf.clone()],
            Some(base.join("cache/launcher.cache")),
        );
        let names: Vec<(&str, &str)> = idx
            .items
            .iter()
            .map(|i| (i.name.as_str(), i.run.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("alpha", "alpha"),
                ("Zed", "zed-user"),
                ("cat", "cat"),
                ("ls", "ls")
            ]
        );
        assert!(!idx.refresh());
        // a new command: the directory's time moves (at a second's grain on some file systems)
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(bin.join("new"), "").unwrap();
        fs::set_permissions(bin.join("new"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(idx.refresh());
        assert!(idx.items.iter().any(|i| i.name == "new"));
        // the next start takes the directories from the cache: a file changed in place (the
        // directory's time stays) is not read again, a directory whose time moved is
        fs::write(
            a2.join("y.desktop"),
            "[Desktop Entry]\nName=beta\nExec=beta\n",
        )
        .unwrap();
        let again = |base: &Path| {
            let idx = Index::new(
                vec![a1.clone(), a2.clone()],
                vec![bin.clone()],
                vec![conf.clone()],
                Some(base.join("cache/launcher.cache")),
            );
            idx.items.iter().map(|i| i.name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(again(&base), ["alpha", "Zed", "cat", "ls", "new"]);
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(
            a2.join("z.desktop"),
            "[Desktop Entry]\nName=Gamma\nExec=g\nIcon=firefox\n",
        )
        .unwrap();
        assert_eq!(again(&base), ["beta", "Gamma", "Zed", "cat", "ls", "new"]);
        // a cache it does not understand is read as none
        fs::write(base.join("cache/launcher.cache"), "something else\n").unwrap();
        assert_eq!(again(&base), ["beta", "Gamma", "Zed", "cat", "ls", "new"]);
        fs::remove_dir_all(&base).unwrap();
    }
}
