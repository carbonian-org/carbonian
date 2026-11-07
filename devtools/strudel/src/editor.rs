//! The text being edited: lines, a cursor, undo. No terminal in here (tui.rs draws it), so it is tested.

#[derive(Clone, Debug)]
pub struct Editor {
    pub lines: Vec<String>,
    /// The cursor: a line, and a position in characters (not bytes) within it.
    pub row: usize,
    pub col: usize,
    undo: Vec<(Vec<String>, usize, usize)>,
    pub dirty: bool,
}

impl Editor {
    #[must_use]
    pub fn new(text: &str) -> Editor {
        let mut lines: Vec<String> = text.split('\n').map(|l| l.trim_end_matches('\r').to_owned()).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        Editor { lines, row: 0, col: 0, undo: Vec::new(), dirty: false }
    }

    #[must_use]
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    fn len(&self, row: usize) -> usize {
        self.lines[row].chars().count()
    }

    fn byte_at(&self, row: usize, col: usize) -> usize {
        self.lines[row].char_indices().nth(col).map_or(self.lines[row].len(), |(b, _)| b)
    }

    /// The byte offset in `text()` of a position (for the source locations the engine reports).
    #[must_use]
    pub fn offset(&self, row: usize, col: usize) -> usize {
        self.lines[..row].iter().map(|l| l.len() + 1).sum::<usize>() + self.byte_at(row, col)
    }

    fn snapshot(&mut self) {
        if self.undo.len() >= 200 {
            self.undo.remove(0);
        }
        self.undo.push((self.lines.clone(), self.row, self.col));
        self.dirty = true;
    }

    pub fn undo(&mut self) {
        if let Some((lines, row, col)) = self.undo.pop() {
            self.lines = lines;
            self.row = row;
            self.col = col;
        }
    }

    pub fn insert(&mut self, c: char) {
        self.snapshot();
        let b = self.byte_at(self.row, self.col);
        self.lines[self.row].insert(b, c);
        self.col += 1;
    }

    /// Enter: splits the line, and the new one starts with the indentation of the one above.
    pub fn newline(&mut self) {
        self.snapshot();
        let b = self.byte_at(self.row, self.col);
        let rest = self.lines[self.row].split_off(b);
        let indent: String = self.lines[self.row].chars().take_while(|c| *c == ' ').collect();
        self.row += 1;
        self.col = indent.chars().count();
        self.lines.insert(self.row, format!("{indent}{rest}"));
    }

    pub fn backspace(&mut self) {
        if self.col == 0 && self.row == 0 {
            return;
        }
        self.snapshot();
        if self.col > 0 {
            let b = self.byte_at(self.row, self.col - 1);
            self.lines[self.row].remove(b);
            self.col -= 1;
        } else {
            let line = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.len(self.row);
            self.lines[self.row].push_str(&line);
        }
    }

    pub fn delete(&mut self) {
        if self.col < self.len(self.row) {
            self.snapshot();
            let b = self.byte_at(self.row, self.col);
            self.lines[self.row].remove(b);
        } else if self.row + 1 < self.lines.len() {
            self.snapshot();
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
        }
    }

    pub fn left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.len(self.row);
        }
    }

    pub fn right(&mut self) {
        if self.col < self.len(self.row) {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
    }

    pub fn up(&mut self, n: usize) {
        self.row = self.row.saturating_sub(n);
        self.col = self.col.min(self.len(self.row));
    }

    pub fn down(&mut self, n: usize) {
        self.row = (self.row + n).min(self.lines.len() - 1);
        self.col = self.col.min(self.len(self.row));
    }

    pub fn home(&mut self) {
        self.col = 0;
    }

    pub fn end(&mut self) {
        self.col = self.len(self.row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_enter_keep_the_indent() {
        let mut e = Editor::new("  ab");
        e.end();
        e.newline();
        e.insert('c');
        assert_eq!(e.text(), "  ab\n  c");
        assert_eq!((e.row, e.col), (1, 3));
    }

    #[test]
    fn backspace_joins_lines_and_undo_restores() {
        let mut e = Editor::new("ab\ncd");
        e.down(1);
        e.backspace();
        assert_eq!(e.text(), "abcd");
        assert_eq!((e.row, e.col), (0, 2));
        e.undo();
        assert_eq!(e.text(), "ab\ncd");
    }

    #[test]
    fn offsets_count_bytes_of_the_whole_text() {
        let mut e = Editor::new("ab\ncé d");
        e.down(1);
        e.end();
        assert_eq!(e.offset(1, 0), 3);
        assert_eq!(e.offset(1, 2), 6);
    }

    #[test]
    fn cursor_stays_inside_short_lines() {
        let mut e = Editor::new("abcdef\nab");
        e.end();
        e.down(1);
        assert_eq!(e.col, 2);
    }
}
