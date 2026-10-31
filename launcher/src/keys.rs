//! The terminal's input made keys: fzf's default bindings, bracketed paste and the mouse (SGR).

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Key {
    Char(char),
    Paste(String),
    Enter,
    Tab,
    Abort,       // Esc, Ctrl-C, Ctrl-G, Ctrl-Q
    DeleteOrEof, // Ctrl-D
    Up,          // Up, Ctrl-K, Ctrl-P, Shift-Tab
    Down,        // Down, Ctrl-J, Ctrl-N
    PageUp,
    PageDown,
    Left,  // Left, Ctrl-B
    Right, // Right, Ctrl-F
    Home,  // Home, Ctrl-A
    End,   // End, Ctrl-E
    Backspace,
    Delete,
    WordLeft,     // Alt-B, Ctrl-Left
    WordRight,    // Alt-F, Ctrl-Right
    KillLine,     // Ctrl-U
    KillWordBack, // Ctrl-W, Alt-Backspace
    KillWordFwd,  // Alt-D
    Yank,         // Ctrl-Y
    Redraw,       // Ctrl-L
    Click(u16),   // a left press on a row (0-based)
    Wheel(bool),  // true: up
    Ignored,
}

/// Parses the keys at the start of `buf`; returns them and how many bytes were whole (an escape
/// sequence cut by the read is left for the next one, unless `last`: then a lone ESC is Escape).
#[must_use]
pub fn parse(buf: &[u8], last: bool) -> (Vec<Key>, usize) {
    let mut keys = Vec::new();
    let mut i = 0;
    while i < buf.len() {
        let b = buf[i];
        let (k, n) = match b {
            0x1b => match esc(&buf[i..], last) {
                Some(x) => x,
                None => break,
            },
            0x01 => (Key::Home, 1),
            0x02 => (Key::Left, 1),
            0x03 | 0x07 | 0x11 => (Key::Abort, 1),
            0x04 => (Key::DeleteOrEof, 1),
            0x05 => (Key::End, 1),
            0x06 => (Key::Right, 1),
            0x08 | 0x7f => (Key::Backspace, 1),
            0x09 => (Key::Tab, 1),
            0x0a | 0x0e => (Key::Down, 1),
            0x0b | 0x10 => (Key::Up, 1),
            0x0c => (Key::Redraw, 1),
            0x0d => (Key::Enter, 1),
            0x15 => (Key::KillLine, 1),
            0x17 => (Key::KillWordBack, 1),
            0x19 => (Key::Yank, 1),
            0x00..=0x1f => (Key::Ignored, 1),
            _ => {
                let len = utf8_len(b);
                if i + len > buf.len() {
                    break; // a character cut by the read
                }
                match std::str::from_utf8(&buf[i..i + len]) {
                    Ok(s) => (Key::Char(s.chars().next().unwrap_or(' ')), len),
                    Err(_) => (Key::Ignored, 1),
                }
            }
        };
        keys.push(k);
        i += n;
    }
    (keys, i)
}

fn utf8_len(b: u8) -> usize {
    match b {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
}

/// An escape sequence at the start of `s` (s[0] is ESC): the key and its length; None when it is cut.
fn esc(s: &[u8], last: bool) -> Option<(Key, usize)> {
    if s.len() == 1 {
        return last.then_some((Key::Abort, 1));
    }
    match s[1] {
        b'[' => csi(s, last),
        b'O' => {
            let k = match s.get(2)? {
                b'A' => Key::Up,
                b'B' => Key::Down,
                b'C' => Key::Right,
                b'D' => Key::Left,
                b'H' => Key::Home,
                b'F' => Key::End,
                b'M' => Key::Enter,
                _ => Key::Ignored,
            };
            Some((k, 3))
        }
        b'b' | b'B' => Some((Key::WordLeft, 2)),
        b'f' | b'F' => Some((Key::WordRight, 2)),
        b'd' | b'D' => Some((Key::KillWordFwd, 2)),
        0x7f | 0x08 => Some((Key::KillWordBack, 2)),
        0x1b => Some((Key::Abort, 1)), // ESC ESC: the first is Escape
        _ => Some((Key::Ignored, 2)),
    }
}

fn csi(s: &[u8], last: bool) -> Option<(Key, usize)> {
    // bracketed paste: ESC[200~ ... ESC[201~
    if s.starts_with(b"\x1b[200~") {
        let body = &s[6..];
        let end = body.windows(6).position(|w| w == b"\x1b[201~");
        return match end {
            Some(e) => {
                let text: String = String::from_utf8_lossy(&body[..e])
                    .chars()
                    .map(|c| {
                        if c == '\n' || c == '\r' || c == '\t' {
                            ' '
                        } else {
                            c
                        }
                    })
                    .filter(|c| !c.is_control())
                    .collect();
                Some((Key::Paste(text), 6 + e + 6))
            }
            None if last && s.len() > 4096 => Some((Key::Ignored, s.len())),
            None => None,
        };
    }
    // ESC [ params final: the final byte is 0x40..0x7e
    let end = s[2..].iter().position(|&b| (0x40..=0x7e).contains(&b));
    let Some(e) = end else {
        return if last && s.len() > 64 {
            Some((Key::Ignored, s.len()))
        } else {
            None
        };
    };
    let params = &s[2..2 + e];
    let fin = s[2 + e];
    let n = 2 + e + 1;
    if params.first() == Some(&b'<') && (fin == b'M' || fin == b'm') {
        return Some((mouse(&params[1..], fin == b'M'), n));
    }
    let p = std::str::from_utf8(params).unwrap_or("");
    let ctrl = p.ends_with(";5");
    let k = match fin {
        b'A' | b'Z' => Key::Up,
        b'B' => Key::Down,
        b'C' if ctrl => Key::WordRight,
        b'D' if ctrl => Key::WordLeft,
        b'C' => Key::Right,
        b'D' => Key::Left,
        b'H' => Key::Home,
        b'F' => Key::End,
        b'~' => match p.split(';').next().unwrap_or("") {
            "1" | "7" => Key::Home,
            "4" | "8" => Key::End,
            "3" => Key::Delete,
            "5" => Key::PageUp,
            "6" => Key::PageDown,
            _ => Key::Ignored,
        },
        _ => Key::Ignored,
    };
    Some((k, n))
}

/// An SGR mouse report's `b;x;y`: a left press on a row, or the wheel.
fn mouse(p: &[u8], press: bool) -> Key {
    let p = std::str::from_utf8(p).unwrap_or("");
    let mut it = p.split(';').map(|x| x.parse::<u16>().unwrap_or(0));
    let (b, _x, y) = (
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
    );
    match b {
        64 => Key::Wheel(true),
        65 => Key::Wheel(false),
        0 if press && y > 0 => Key::Click(y - 1),
        _ => Key::Ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let (k, n) = parse(b"ab\x1b[A\r\x7f\x1b[3~\x1bb", true);
        assert_eq!(
            k,
            [
                Key::Char('a'),
                Key::Char('b'),
                Key::Up,
                Key::Enter,
                Key::Backspace,
                Key::Delete,
                Key::WordLeft
            ]
        );
        assert_eq!(n, 13);
        assert_eq!(
            parse("ção".as_bytes(), true).0,
            [Key::Char('ç'), Key::Char('ã'), Key::Char('o')]
        );
        assert_eq!(parse(b"\x1b", true).0, [Key::Abort]);
        // cut sequences wait for the rest
        assert_eq!(parse(b"a\x1b[", false), (vec![Key::Char('a')], 1));
        assert_eq!(parse(b"\xc3", false), (vec![], 0));
        assert_eq!(
            parse(b"\x1b[200~x\ny\x1b[201~", true).0,
            [Key::Paste("x y".into())]
        );
        assert_eq!(
            parse(b"\x1b[<0;5;3M\x1b[<0;5;3m\x1b[<65;1;1M", true).0,
            [Key::Click(2), Key::Ignored, Key::Wheel(false)]
        );
        assert_eq!(
            parse(b"\x1b[1;5D\x1bOB\x1b[5~", true).0,
            [Key::WordLeft, Key::Down, Key::PageUp]
        );
    }
}
