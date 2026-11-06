//! Games outside Steam: a folder and a program named in games.conf, listed, started and kept beside the Steam
//! ones. They get an appid of their own (a number from the name, above every Steam one) so that `x11`, `env` and
//! `args` lines, the list and `run` treat them the same.
//!
//!   local ID "Name" DIR PROGRAM [ARGS]    DIR holds the game; PROGRAM is relative to it
//!   version ID TEXT                       the version, shown where Steam games show the build

use crate::library::{Game, Launch, Runs};

/// Local appids start here: Steam's are far below (a few millions today).
pub const BASE: u32 = 3_000_000_000;

/// A stable number for a local game's id: FNV-1a of the name, kept in `BASE..BASE + 10^9`.
#[must_use]
pub fn appid(id: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in id.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    BASE + h % 1_000_000_000
}

/// An id is a word: letters, digits, `-` and `_`.
#[must_use]
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalGame {
    pub id: String,
    pub name: String,
    pub dir: std::path::PathBuf,
    pub program: String,
    pub args: String,
    pub version: String,
}

impl LocalGame {
    /// The game as the list and `run` know it: native, one launch entry, the folder as its absolute install dir.
    #[must_use]
    pub fn game(&self) -> Game {
        Game {
            appid: appid(&self.id),
            name: self.name.clone(),
            demo: false,
            runs: Runs::Native,
            installdir: self.dir.to_string_lossy().into_owned(),
            launch: vec![Launch {
                executable: self.program.clone(),
                arguments: self.args.clone(),
                workingdir: String::new(),
                description: String::new(),
            }],
            local: Some(self.version.clone()),
        }
    }
}

/// `local` line's value split like a shell would at spaces, with "quotes" keeping one word.
#[must_use]
pub fn words(s: &str) -> Vec<String> {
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
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

/// The bytes under `dir`, to a bounded number of files (a game's folder, not a disk).
#[must_use]
pub fn folder_size(dir: &std::path::Path) -> u64 {
    let (mut total, mut seen) = (0u64, 0usize);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 200_000 {
                return total;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                stack.push(e.path());
            } else if t.is_file() {
                total += e.metadata().map_or(0, |m| m.len());
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appids_are_stable_and_above_steam() {
        assert_eq!(appid("dwarf-fortress"), appid("dwarf-fortress"));
        assert_ne!(appid("dwarf-fortress"), appid("dwarf-fortress-classic"));
        assert!(appid("x") >= BASE && appid("x") < BASE + 1_000_000_000);
    }

    #[test]
    fn words_keep_quotes() {
        assert_eq!(words(r#"df "Dwarf Fortress (classic)" ~/games/df ./df -x"#), ["df", "Dwarf Fortress (classic)", "~/games/df", "./df", "-x"]);
        assert_eq!(words("   "), Vec::<String>::new());
    }

    #[test]
    fn ids_are_words() {
        assert!(valid_id("dwarf-fortress_2"));
        assert!(!valid_id("a b"));
        assert!(!valid_id(""));
    }
}
