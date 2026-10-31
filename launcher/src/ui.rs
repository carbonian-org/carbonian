//! Drawing the picker, as fzf drew it for carbonian-launch (`--layout=reverse --info=hidden
//! --header-first`): the header (`apps, commands · =sum · ?web · >run`, or a sum's answer) in colour 8,
//! the prompt line, then the list; the selected row with the pointer `▌` in 13 and its text bold in 15,
//! the others in 7; matched letters in 5 (13 on the selected row). Only the terminal's ANSI colours,
//! so the palette applies as it does to every panel.

use std::fmt::Write;

pub const HINT: &str = " apps, commands · =sum · ?web · >run";
const PROMPT: &str = "  ";
const POINTER: char = '▌';

/// A character's width in cells: 0 for combining marks, 2 for the wide East Asian ranges and emoji.
#[must_use]
pub fn width(c: char) -> usize {
    let u = c as u32;
    if u < 0x300 {
        return usize::from(u >= 0x20);
    }
    if matches!(u, 0x300..=0x36f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x200b..=0x200f | 0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f)
    {
        return 0;
    }
    if matches!(u, 0x1100..=0x115f | 0x2e80..=0x303e | 0x3041..=0x33ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xa000..=0xa4cf | 0xac00..=0xd7a3
        | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x1f300..=0x1f64f | 0x1f900..=0x1f9ff | 0x20000..=0x3fffd)
    {
        return 2;
    }
    1
}

/// One row of the list: the glyph, two spaces, the name; `hl` are the matched characters of the name.
pub fn row(out: &mut String, glyph: char, name: &str, hl: &[u32], selected: bool, cols: usize) {
    let (text, mark) = if selected {
        ("\x1b[0;1;97m", "\x1b[0;1;95m")
    } else {
        ("\x1b[0;37m", "\x1b[0;35m")
    };
    if selected {
        let _ = write!(out, "\x1b[0;95m{POINTER} ");
    } else {
        out.push_str("\x1b[0m  ");
    }
    let mut used = 2;
    out.push_str(text);
    let mut room = cols.saturating_sub(used);
    if room >= 3 {
        out.push(glyph);
        out.push_str("  ");
        used += 3;
        room -= 3;
    }
    let total: usize = name.chars().map(width).sum();
    let cut = total > room;
    let limit = if cut { room.saturating_sub(2) } else { room };
    let mut w = 0;
    let mut lit = false;
    let mut h = hl.iter().peekable();
    for (i, c) in name.chars().enumerate() {
        let cw = width(c);
        if w + cw > limit {
            break;
        }
        let on = h.peek().is_some_and(|&&x| x as usize == i);
        if on {
            h.next();
        }
        if on != lit {
            out.push_str(if on { mark } else { text });
            lit = on;
        }
        out.push(c);
        w += cw;
    }
    if cut && room >= 2 {
        out.push_str(text);
        out.push_str("..");
    }
    let _ = used;
    out.push_str("\x1b[0m\x1b[K");
}

/// The header row: the hint, or what Enter would do with the query (a sum's answer, a path).
/// It starts after the two columns of the pointer, as fzf's.
pub fn header(out: &mut String, text: &str, cols: usize) {
    out.push_str("\x1b[0;90m  ");
    clip(out, text, cols.saturating_sub(2));
    out.push_str("\x1b[0m\x1b[K");
}

/// The line between the prompt and the list, across the row (fzf's separator), in colour 8.
pub fn separator(out: &mut String, cols: usize) {
    out.push_str("\x1b[0;90m");
    out.extend(std::iter::repeat_n('─', cols));
    out.push_str("\x1b[0m\x1b[K");
}

/// The prompt row; returns the column of the cursor (0-based). A query wider than the row shows its
/// end, around the cursor.
pub fn prompt(out: &mut String, query: &[char], cursor: usize, cols: usize) -> usize {
    let _ = write!(out, "\x1b[0;35m{PROMPT}\x1b[0m");
    let room = cols.saturating_sub(PROMPT.len() + 1).max(1);
    let before: usize = query[..cursor].iter().map(|&c| width(c)).sum();
    // the first character shown: enough of the start dropped that the cursor fits
    let mut start = 0;
    let mut skipped = 0;
    while before - skipped > room && start < cursor {
        skipped += width(query[start]);
        start += 1;
    }
    let mut w = 0;
    for &c in &query[start..] {
        if w + width(c) > room {
            break;
        }
        out.push(c);
        w += width(c);
    }
    out.push_str("\x1b[K");
    PROMPT.len() + before - skipped
}

fn clip(out: &mut String, s: &str, cols: usize) {
    let mut w = 0;
    for c in s.chars() {
        if w + width(c) > cols {
            break;
        }
        out.push(c);
        w += width(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(s: &str) -> String {
        // the text without escape sequences
        let mut o = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c == '\x1b' {
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                o.push(c);
            }
        }
        o
    }

    #[test]
    fn rows() {
        let mut s = String::new();
        row(&mut s, 'x', "htop", &[0, 1], true, 40);
        assert_eq!(plain(&s), "▌ x  htop");
        assert!(s.contains("\x1b[0;1;95mht\x1b[0;1;97mop"));
        let mut s = String::new();
        row(&mut s, 'x', "a-very-long-command-name", &[], false, 14);
        assert_eq!(plain(&s), "  x  a-very-..");
        let mut s = String::new();
        row(&mut s, 'x', "日本語", &[], false, 10);
        assert_eq!(plain(&s), "  x  日..");
    }

    #[test]
    fn prompt_scrolls() {
        let q: Vec<char> = "0123456789".chars().collect();
        let mut s = String::new();
        let col = prompt(&mut s, &q, 10, 8);
        assert_eq!(plain(&s), "  56789");
        assert_eq!(col, 7);
        let mut s = String::new();
        assert_eq!(prompt(&mut s, &q, 0, 8), 2);
    }
}
