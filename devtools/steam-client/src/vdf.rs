//! Valve's text `KeyValues` ("VDF"): what steamcmd's `app_info_print` prints and what an `appmanifest_*.acf` holds.
//!
//! ```text
//! "427520"
//! {
//!     "common" { "name" "Factorio"  "oslist" "windows,macos,linux" }
//! }
//! ```
//!
//! A document is a sequence of `"key" value` pairs where a value is a quoted string or a `{ ... }` block of
//! more pairs. Keys repeat in the wild and keep their order, so a block is a list, not a map. Escapes inside
//! quotes: `\"` `\\` `\n` `\t`. `//` starts a comment to the end of the line. Unquoted tokens are accepted
//! (old files have them).

use std::fmt;

/// A value: text, or a block of pairs in file order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Text(String),
    Block(Vec<(String, Node)>),
}

/// Where and why the text is not VDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub what: &'static str,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.what)
    }
}

impl std::error::Error for Error {}

impl Node {
    /// The first value under `key` (keys compare without case, as Steam does).
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Block(pairs) => pairs.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Node::Text(_) => None,
        }
    }

    /// The node at a `/`-separated path, e.g. `"config/launch"`.
    #[must_use]
    pub fn path(&self, path: &str) -> Option<&Node> {
        path.split('/').filter(|s| !s.is_empty()).try_fold(self, |n, k| n.get(k))
    }

    /// The text at a path, if the path ends at text.
    #[must_use]
    pub fn text(&self, path: &str) -> Option<&str> {
        match self.path(path)? {
            Node::Text(s) => Some(s),
            Node::Block(_) => None,
        }
    }

    /// The pairs of a block (empty for text).
    #[must_use]
    pub fn pairs(&self) -> &[(String, Node)] {
        match self {
            Node::Block(p) => p,
            Node::Text(_) => &[],
        }
    }
}

/// Parses a whole document: its top-level pairs, as one block.
///
/// # Errors
/// An unclosed quote or block, a `}` with no block open, or a key with no value.
pub fn parse(src: &str) -> Result<Node, Error> {
    let mut p = Parser { s: src.as_bytes(), i: 0, line: 1 };
    let pairs = p.pairs(false)?;
    Ok(Node::Block(pairs))
}

/// Parses one `"key" value` pair at the start of `src` (after spaces and comments) and says how many bytes it took:
/// for a pair inside other text, like each app in steamcmd's output.
///
/// # Errors
/// As [`parse`], and when `src` does not start with a key and a value.
pub fn parse_one(src: &str) -> Result<((String, Node), usize), Error> {
    let mut p = Parser { s: src.as_bytes(), i: 0, line: 1 };
    let Tok::Str(key) = p.token()? else { return Err(p.err("no key")) };
    let value = match p.token()? {
        Tok::Str(v) => Node::Text(v),
        Tok::Open => Node::Block(p.pairs(true)?),
        Tok::Close | Tok::End => return Err(p.err("key with no value")),
    };
    Ok(((key, value), p.i))
}

/// Writes a document in Steam's own layout (tabs, keys and values quoted), the inverse of [`parse`].
#[must_use]
pub fn write(root: &Node) -> String {
    let mut out = String::new();
    write_pairs(root.pairs(), 0, &mut out);
    out
}

fn write_pairs(pairs: &[(String, Node)], depth: usize, out: &mut String) {
    for (k, v) in pairs {
        indent(depth, out);
        quote(k, out);
        match v {
            Node::Text(s) => {
                out.push_str("\t\t");
                quote(s, out);
                out.push('\n');
            }
            Node::Block(inner) => {
                out.push('\n');
                indent(depth, out);
                out.push_str("{\n");
                write_pairs(inner, depth + 1, out);
                indent(depth, out);
                out.push_str("}\n");
            }
        }
    }
}

fn indent(depth: usize, out: &mut String) {
    for _ in 0..depth {
        out.push('\t');
    }
}

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    line: usize,
}

enum Tok {
    Str(String),
    Open,
    Close,
    End,
}

impl Parser<'_> {
    fn err(&self, what: &'static str) -> Error {
        Error { line: self.line, what }
    }

    fn pairs(&mut self, nested: bool) -> Result<Vec<(String, Node)>, Error> {
        let mut out = Vec::new();
        loop {
            let key = match self.token()? {
                Tok::Str(k) => k,
                Tok::Close if nested => return Ok(out),
                Tok::Close => return Err(self.err("'}' with no block open")),
                Tok::End if nested => return Err(self.err("block not closed")),
                Tok::End => return Ok(out),
                Tok::Open => return Err(self.err("'{' where a key was expected")),
            };
            let value = match self.token()? {
                Tok::Str(v) => Node::Text(v),
                Tok::Open => Node::Block(self.pairs(true)?),
                Tok::Close | Tok::End => return Err(self.err("key with no value")),
            };
            out.push((key, value));
        }
    }

    fn skip_space(&mut self) {
        while let Some(&c) = self.s.get(self.i) {
            if c == b'\n' {
                self.line += 1;
                self.i += 1;
            } else if c.is_ascii_whitespace() {
                self.i += 1;
            } else if c == b'/' && self.s.get(self.i + 1) == Some(&b'/') {
                while self.s.get(self.i).is_some_and(|&c| c != b'\n') {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
    }

    fn token(&mut self) -> Result<Tok, Error> {
        self.skip_space();
        let Some(&c) = self.s.get(self.i) else { return Ok(Tok::End) };
        match c {
            b'{' => {
                self.i += 1;
                Ok(Tok::Open)
            }
            b'}' => {
                self.i += 1;
                Ok(Tok::Close)
            }
            b'"' => self.quoted().map(Tok::Str),
            _ => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(|&c| !c.is_ascii_whitespace() && !matches!(c, b'{' | b'}' | b'"')) {
                    self.i += 1;
                }
                Ok(Tok::Str(String::from_utf8_lossy(&self.s[start..self.i]).into_owned()))
            }
        }
    }

    fn quoted(&mut self) -> Result<String, Error> {
        let open_line = self.line;
        self.i += 1;
        let mut buf = Vec::new();
        loop {
            let Some(&c) = self.s.get(self.i) else {
                return Err(Error { line: open_line, what: "quote not closed" });
            };
            self.i += 1;
            match c {
                b'"' => return Ok(String::from_utf8_lossy(&buf).into_owned()),
                b'\\' => {
                    let e = self.s.get(self.i).copied();
                    self.i += 1;
                    match e {
                        Some(b'n') => buf.push(b'\n'),
                        Some(b't') => buf.push(b'\t'),
                        Some(b'"') => buf.push(b'"'),
                        Some(b'\\') => buf.push(b'\\'),
                        Some(o) => buf.extend_from_slice(&[b'\\', o]),
                        None => return Err(Error { line: open_line, what: "quote not closed" }),
                    }
                }
                b'\n' => {
                    self.line += 1;
                    buf.push(c);
                }
                _ => buf.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACTORIO: &str = include_str!("../tests/data/factorio.vdf");

    #[test]
    fn factorio_app_info() {
        let doc = parse(FACTORIO).unwrap();
        let app = doc.get("427520").unwrap();
        assert_eq!(app.text("common/name"), Some("Factorio"));
        assert_eq!(app.text("common/type"), Some("Game"));
        assert_eq!(app.text("common/oslist"), Some("windows,macos,linux"));
        assert_eq!(app.text("config/installdir"), Some("Factorio"));
        let linux: Vec<_> = app
            .path("config/launch")
            .unwrap()
            .pairs()
            .iter()
            .filter(|(_, l)| l.text("config/oslist") == Some("linux"))
            .map(|(id, l)| (id.as_str(), l.text("executable").unwrap()))
            .collect();
        assert_eq!(linux, [("3", "bin/x64/factorio")]);
    }

    #[test]
    fn keys_ignore_case_and_keep_order() {
        let doc = parse("\"a\" { \"X\" \"1\" \"x\" \"2\" }").unwrap();
        assert_eq!(doc.text("A/x"), Some("1"));
        assert_eq!(doc.get("a").unwrap().pairs().len(), 2);
    }

    #[test]
    fn escapes_comments_and_bare_tokens() {
        let doc = parse("// note\n\"k\" \"say \\\"hi\\\"\\n\" bare value").unwrap();
        assert_eq!(doc.text("k"), Some("say \"hi\"\n"));
        assert_eq!(doc.text("bare"), Some("value"));
    }

    #[test]
    fn errors_name_the_line() {
        assert_eq!(parse("\"a\"\n{\n\"b\" \"c\"\n").unwrap_err(), Error { line: 4, what: "block not closed" });
        assert_eq!(parse("\"a\"\n\"b").unwrap_err(), Error { line: 2, what: "quote not closed" });
        assert_eq!(parse("}").unwrap_err().what, "'}' with no block open");
        assert_eq!(parse("\"a\" }").unwrap_err().what, "key with no value");
    }

    #[test]
    fn one_pair_inside_other_text() {
        let src = "  \"7\" { \"a\" \"b\" }\nUnloading Steam API...OK";
        let ((k, v), used) = parse_one(src).unwrap();
        assert_eq!((k.as_str(), v.text("a")), ("7", Some("b")));
        assert_eq!(&src[used..], "\nUnloading Steam API...OK");
    }

    #[test]
    fn write_then_parse_is_the_same_tree() {
        let doc = parse(FACTORIO).unwrap();
        assert_eq!(parse(&write(&doc)).unwrap(), doc);
    }
}
