// The apps that can be opened: the desktop files of $XDG_DATA_HOME and $XDG_DATA_DIRS (the first of an id wins),
// those of Type=Application that are neither NoDisplay nor Hidden
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug)]
pub struct App {
    pub name: String,
    pub file: PathBuf,
    exec: String,
}

impl App {
    // Exec without its field codes (%f, %U, ...): what to run with nothing to open
    pub fn command(&self) -> String {
        let mut out = String::new();
        let mut it = self.exec.chars().peekable();
        while let Some(c) = it.next() {
            if c == '%' {
                if it.next() == Some('%') {
                    out.push('%');
                }
            } else {
                out.push(c);
            }
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

fn dirs() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let data_home = std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| format!("{home}/.local/share"));
    let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    std::iter::once(data_home.as_str())
        .chain(data_dirs.split(':'))
        .filter(|d| !d.is_empty())
        .map(|d| PathBuf::from(d).join("applications"))
        .collect()
}

fn parse(text: &str) -> Option<(String, String)> {
    let (mut name, mut exec, mut app, mut hidden, mut main) = (None, None, false, false, false);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            main = line == "[Desktop Entry]";
            continue;
        }
        if !main {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "Name" => name = Some(v.trim().to_string()),
            "Exec" => exec = Some(v.trim().to_string()),
            "Type" => app = v.trim() == "Application",
            "NoDisplay" | "Hidden" if v.trim() == "true" => hidden = true,
            _ => {}
        }
    }
    if !app || hidden { None } else { Some((name?, exec?)) }
}

pub fn all() -> BTreeMap<String, App> {
    let mut apps = BTreeMap::new();
    let mut seen = std::collections::HashSet::new();
    for dir in dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let file = e.path();
            let Some(id) = file.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".desktop")).map(String::from) else { continue };
            if !seen.insert(id.clone()) {
                continue;   // an earlier directory's file of the same id hides this one
            }
            if let Some((name, exec)) = std::fs::read_to_string(&file).ok().as_deref().and_then(parse) {
                apps.insert(id, App { name, file, exec });
            }
        }
    }
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_entry() {
        let t = "[Desktop Entry]\nType=Application\nName=Firefox\nExec=firefox %u\n[Desktop Action new]\nName=New\n";
        assert_eq!(parse(t), Some(("Firefox".into(), "firefox %u".into())));
        assert_eq!(parse("[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true\n"), None);
        let a = App { name: String::new(), file: PathBuf::new(), exec: "code --new-window %F 100%%".into() };
        assert_eq!(a.command(), "code --new-window 100%");
    }
}
