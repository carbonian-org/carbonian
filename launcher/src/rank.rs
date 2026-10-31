//! Matching and ranking, with nucleo's matcher (Helix's): fzf's syntax (`'exact`, `^prefix`,
//! `suffix$`, `!not`, words in any order), smart case (an upper-case letter in the query makes it
//! case-sensitive), Latin letters matched without their accents. The best score first; between equal
//! scores the name typed whole, then the shorter name, then the list's own order (the apps before the
//! commands, each sorted by name), as fzf's default tiebreak.

use crate::index::Item;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

#[derive(Debug)]
pub struct Ranker {
    matcher: Matcher,
    pattern: Pattern,
    query: String,
    indices: Vec<u32>,
}

impl Default for Ranker {
    fn default() -> Self {
        Self::new()
    }
}

impl Ranker {
    #[must_use]
    pub fn new() -> Ranker {
        let mut config = Config::DEFAULT;
        // a launcher's query is typed from the start of a name: a match nearer the start wins a tie
        config.prefer_prefix = true;
        Ranker {
            matcher: Matcher::new(config),
            pattern: Pattern::default(),
            query: String::new(),
            indices: Vec::new(),
        }
    }

    /// The indices of `items` that match `query`, best first, into `out`. An empty query keeps them all,
    /// in order.
    pub fn rank(&mut self, items: &[Item], query: &str, out: &mut Vec<u32>) {
        out.clear();
        self.pattern
            .reparse(query, CaseMatching::Smart, Normalization::Smart);
        self.query.clear();
        self.query.push_str(query.trim());
        if self.pattern.atoms.is_empty() {
            out.extend(0..items.len() as u32);
            return;
        }
        let mut scored: Vec<(u32, bool, u32, u32)> = Vec::new();
        for (i, it) in items.iter().enumerate() {
            if let Some(s) = self.pattern.score(it.key.slice(..), &mut self.matcher) {
                let whole = it.name.eq_ignore_ascii_case(&self.query);
                scored.push((s, whole, it.key.len() as u32, i as u32));
            }
        }
        scored.sort_unstable_by(|a, b| {
            b.0.cmp(&a.0)
                .then(b.1.cmp(&a.1))
                .then(a.2.cmp(&b.2))
                .then(a.3.cmp(&b.3))
        });
        out.extend(scored.iter().map(|s| s.3));
    }

    /// Which characters of `key` the last query matched (sorted, each once), for the highlight.
    pub fn highlight(&mut self, key: Utf32Str<'_>) -> &[u32] {
        self.indices.clear();
        if !self.pattern.atoms.is_empty() {
            self.pattern
                .indices(key, &mut self.matcher, &mut self.indices);
            self.indices.sort_unstable();
            self.indices.dedup();
        }
        &self.indices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{CMD_GLYPH, Item, Kind};
    use nucleo_matcher::Utf32String;

    fn items(names: &[&str]) -> Vec<Item> {
        names
            .iter()
            .map(|n| Item {
                kind: Kind::Cmd,
                glyph: CMD_GLYPH,
                name: (*n).to_string(),
                run: (*n).to_string(),
                key: Utf32String::from(*n),
            })
            .collect()
    }

    fn ranked(names: &[&str], q: &str) -> Vec<String> {
        let it = items(names);
        let mut r = Ranker::new();
        let mut out = Vec::new();
        r.rank(&it, q, &mut out);
        out.iter().map(|&i| it[i as usize].name.clone()).collect()
    }

    #[test]
    fn empty_query_keeps_order() {
        assert_eq!(ranked(&["b", "a", "c"], ""), ["b", "a", "c"]);
        assert_eq!(ranked(&["b", "a", "c"], "   "), ["b", "a", "c"]);
    }

    #[test]
    fn exact_name_first() {
        // the name typed whole beats longer names with the same letters
        assert_eq!(
            ranked(&["vim.tiny", "vimdiff", "vi", "view"], "vi")[0],
            "vi"
        );
        assert_eq!(
            ranked(&["footclient", "foot"], "foot"),
            ["foot", "footclient"]
        );
        // fzf's 'exact: a substring, not scattered letters
        assert_eq!(
            ranked(&["fuzzy-ot", "foot", "afoota"], "'foot"),
            ["foot", "afoota"]
        );
    }

    #[test]
    fn prefix() {
        // ^ anchors at the start
        assert_eq!(
            ranked(&["nvtop", "top", "htop", "topgrade"], "^top"),
            ["top", "topgrade"]
        );
        // without it, the match at the start wins over one inside
        assert_eq!(ranked(&["xtopx", "topx"], "top")[0], "topx");
        // suffix$
        assert_eq!(
            ranked(&["gimp-2.10", "gimp", "gimp-console"], "gimp$"),
            ["gimp"]
        );
        // !not
        assert_eq!(
            ranked(&["git", "gitk", "git-cola"], "git !cola"),
            ["git", "gitk"]
        );
    }

    #[test]
    fn word_starts() {
        // the letters at the start of each word of the name: cd -> carbonian-dgpu, before scattered ones
        let r = ranked(&["chardet", "carbonian-dgpu", "pcmanfm-desktop"], "cd");
        assert_eq!(r[0], "carbonian-dgpu");
        let r = ranked(&["libreoffice", "lowriter", "lo-writer"], "lw");
        assert_eq!(r[0], "lo-writer");
        // and in an app's name made of words
        let r = ranked(
            &["GNU Image Manipulation Program", "Gimp Manager", "gnumeric"],
            "gim",
        );
        assert_eq!(r[0], "Gimp Manager");
    }

    #[test]
    fn smart_case() {
        // all lower case: any case matches
        assert_eq!(ranked(&["Firefox", "firefox"], "fire").len(), 2);
        // an upper-case letter: case counts
        assert_eq!(ranked(&["Firefox", "firefox"], "Fire"), ["Firefox"]);
        // accents: plain Latin letters in the query match accented ones
        assert_eq!(ranked(&["Câmera", "Calendário"], "camera"), ["Câmera"]);
    }

    #[test]
    fn paths() {
        // a slash in a name is a word boundary: the letter after it scores as a word start
        let r = ranked(&["libsd", "lib/sd"], "sd");
        assert_eq!(r[0], "lib/sd");
        assert_eq!(
            ranked(&["usr/lib/env", "usr/bin/env"], "bin/env"),
            ["usr/bin/env"]
        );
        // words in any order, each must match
        assert_eq!(
            ranked(&["carbonian-ctl", "ctl-carbonian", "carbonian"], "ctl carb").len(),
            2
        );
    }

    #[test]
    fn highlight_indices() {
        let it = items(&["carbonian-dgpu"]);
        let mut r = Ranker::new();
        let mut out = Vec::new();
        r.rank(&it, "cd", &mut out);
        assert_eq!(r.highlight(it[0].key.slice(..)), [0, 10]);
    }
}
