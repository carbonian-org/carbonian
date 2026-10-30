//! A small JSON value that keeps the order of its keys, written like Python's
//! `json.dumps(ev, separators=(",", ":"), ensure_ascii=False)`, so a line of the Rust
//! daemon reads the same as one of the Python daemon it replaces.

use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn obj() -> Json {
        Json::Obj(Vec::new())
    }

    /// Adds or replaces a key (a replaced key keeps its place, like a Python dict).
    pub fn set(&mut self, k: &str, v: impl Into<Json>) -> &mut Json {
        if let Json::Obj(kv) = self {
            let v = v.into();
            match kv.iter_mut().find(|(key, _)| key == k) {
                Some(slot) => slot.1 = v,
                None => kv.push((k.to_string(), v)),
            }
        }
        self
    }

    /// Adds every key of another object, in its order.
    pub fn extend(&mut self, other: Json) -> &mut Json {
        if let Json::Obj(kv) = other {
            for (k, v) in kv {
                self.set(&k, v);
            }
        }
        self
    }

    pub fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Obj(kv) => kv.iter().find(|(key, _)| key == k).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn dump(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }

    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Int(n) => out.push_str(&n.to_string()),
            Json::Float(f) => {
                if f.is_finite() {
                    // Debug prints the shortest round-trip form with a ".0", like Python's repr.
                    let _ = write!(out, "{f:?}");
                } else {
                    out.push_str("null");
                }
            }
            Json::Str(s) => write_str(s, out),
            Json::Arr(a) => {
                out.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.write(out);
                }
                out.push(']');
            }
            Json::Obj(kv) => {
                out.push('{');
                for (i, (k, v)) in kv.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_str(k, out);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl From<bool> for Json {
    fn from(b: bool) -> Json {
        Json::Bool(b)
    }
}
impl From<i64> for Json {
    fn from(n: i64) -> Json {
        Json::Int(n)
    }
}
impl From<u64> for Json {
    fn from(n: u64) -> Json {
        Json::Int(n as i64)
    }
}
impl From<u32> for Json {
    fn from(n: u32) -> Json {
        Json::Int(i64::from(n))
    }
}
impl From<u16> for Json {
    fn from(n: u16) -> Json {
        Json::Int(i64::from(n))
    }
}
impl From<i32> for Json {
    fn from(n: i32) -> Json {
        Json::Int(i64::from(n))
    }
}
impl From<f64> for Json {
    fn from(f: f64) -> Json {
        Json::Float(f)
    }
}
impl From<&str> for Json {
    fn from(s: &str) -> Json {
        Json::Str(s.to_string())
    }
}
impl From<String> for Json {
    fn from(s: String) -> Json {
        Json::Str(s)
    }
}
impl From<&String> for Json {
    fn from(s: &String) -> Json {
        Json::Str(s.clone())
    }
}
impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(o: Option<T>) -> Json {
        match o {
            Some(v) => v.into(),
            None => Json::Null,
        }
    }
}
impl<T: Into<Json>> From<Vec<T>> for Json {
    fn from(v: Vec<T>) -> Json {
        Json::Arr(v.into_iter().map(Into::into).collect())
    }
}

/// A minimal reader, only for the tests' vectors (a line of `json.dumps` output).
#[cfg(test)]
pub fn parse(s: &str) -> Option<Json> {
    let b: Vec<char> = s.chars().collect();
    let mut p = 0;
    let v = parse_val(&b, &mut p)?;
    skip_ws(&b, &mut p);
    if p == b.len() { Some(v) } else { None }
}

#[cfg(test)]
fn skip_ws(b: &[char], p: &mut usize) {
    while *p < b.len() && b[*p].is_whitespace() {
        *p += 1;
    }
}

#[cfg(test)]
fn parse_val(b: &[char], p: &mut usize) -> Option<Json> {
    skip_ws(b, p);
    let c = *b.get(*p)?;
    match c {
        'n' => {
            *p += 4;
            Some(Json::Null)
        }
        't' => {
            *p += 4;
            Some(Json::Bool(true))
        }
        'f' => {
            *p += 5;
            Some(Json::Bool(false))
        }
        '"' => parse_str(b, p).map(Json::Str),
        '[' => {
            *p += 1;
            let mut a = Vec::new();
            skip_ws(b, p);
            if b.get(*p) == Some(&']') {
                *p += 1;
                return Some(Json::Arr(a));
            }
            loop {
                a.push(parse_val(b, p)?);
                skip_ws(b, p);
                match b.get(*p)? {
                    ',' => *p += 1,
                    ']' => {
                        *p += 1;
                        return Some(Json::Arr(a));
                    }
                    _ => return None,
                }
            }
        }
        '{' => {
            *p += 1;
            let mut kv = Vec::new();
            skip_ws(b, p);
            if b.get(*p) == Some(&'}') {
                *p += 1;
                return Some(Json::Obj(kv));
            }
            loop {
                skip_ws(b, p);
                let k = parse_str(b, p)?;
                skip_ws(b, p);
                if b.get(*p) != Some(&':') {
                    return None;
                }
                *p += 1;
                kv.push((k, parse_val(b, p)?));
                skip_ws(b, p);
                match b.get(*p)? {
                    ',' => *p += 1,
                    '}' => {
                        *p += 1;
                        return Some(Json::Obj(kv));
                    }
                    _ => return None,
                }
            }
        }
        _ => {
            let start = *p;
            while *p < b.len() && "+-0123456789.eE".contains(b[*p]) {
                *p += 1;
            }
            let t: String = b[start..*p].iter().collect();
            if t.contains(['.', 'e', 'E']) {
                t.parse().ok().map(Json::Float)
            } else {
                t.parse().ok().map(Json::Int)
            }
        }
    }
}

#[cfg(test)]
#[expect(clippy::many_single_char_names, reason = "a small string reader")]
fn parse_str(b: &[char], p: &mut usize) -> Option<String> {
    if b.get(*p) != Some(&'"') {
        return None;
    }
    *p += 1;
    let mut s = String::new();
    let mut pending_hi: Option<u32> = None;
    loop {
        let c = *b.get(*p)?;
        *p += 1;
        match c {
            '"' => return Some(s),
            '\\' => {
                let e = *b.get(*p)?;
                *p += 1;
                match e {
                    'n' => s.push('\n'),
                    'r' => s.push('\r'),
                    't' => s.push('\t'),
                    'b' => s.push('\u{8}'),
                    'f' => s.push('\u{c}'),
                    'u' => {
                        let h: String = b.get(*p..*p + 4)?.iter().collect();
                        *p += 4;
                        let n = u32::from_str_radix(&h, 16).ok()?;
                        if (0xD800..0xDC00).contains(&n) {
                            pending_hi = Some(n);
                        } else if let (Some(hi), true) = (pending_hi, (0xDC00..0xE000).contains(&n))
                        {
                            pending_hi = None;
                            s.push(char::from_u32(
                                0x10000 + ((hi - 0xD800) << 10) + (n - 0xDC00),
                            )?);
                        } else {
                            s.push(char::from_u32(n).unwrap_or('\u{fffd}'));
                        }
                    }
                    other => s.push(other),
                }
            }
            c => s.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dumps_like_python() {
        let mut o = Json::obj();
        o.set("a", 1i64)
            .set("b", "x\"y\n\u{1}é")
            .set("c", Json::Null)
            .set("d", 2.5)
            .set("e", 3.0);
        o.set("a", 9i64);
        assert_eq!(
            o.dump(),
            r#"{"a":9,"b":"x\"y\n\u0001é","c":null,"d":2.5,"e":3.0}"#
        );
        assert_eq!(parse(&o.dump()).unwrap(), o);
    }
}
