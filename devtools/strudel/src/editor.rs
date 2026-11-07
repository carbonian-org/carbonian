//! The text being edited: lines, a cursor, undo. No terminal in here (tui.rs draws it), so it is tested.

#[derive(Clone, Debug)]
pub struct Editor {
    pub lines: Vec<String>,
    /// The cursor: a line, and a position in characters (not bytes) within it.
    pub row: usize,
    pub col: usize,
    undo: Vec<(Vec<String>, usize, usize)>,
    pub dirty: bool,
    /// Where a selection started (the cursor is its other end); None when nothing is selected.
    pub anchor: Option<(usize, usize)>,
}

impl Editor {
    #[must_use]
    pub fn new(text: &str) -> Editor {
        let mut lines: Vec<String> = text.split('\n').map(|l| l.trim_end_matches('\r').to_owned()).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        Editor { lines, row: 0, col: 0, undo: Vec::new(), dirty: false, anchor: None }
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
        self.delete_selection();
        self.snapshot();
        let b = self.byte_at(self.row, self.col);
        self.lines[self.row].insert(b, c);
        self.col += 1;
    }

    /// Enter: splits the line, and the new one starts with the indentation of the one above.
    pub fn newline(&mut self) {
        self.delete_selection();
        self.snapshot();
        let b = self.byte_at(self.row, self.col);
        let rest = self.lines[self.row].split_off(b);
        let indent: String = self.lines[self.row].chars().take_while(|c| *c == ' ').collect();
        self.row += 1;
        self.col = indent.chars().count();
        self.lines.insert(self.row, format!("{indent}{rest}"));
    }

    pub fn backspace(&mut self) {
        if self.delete_selection() {
            return;
        }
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
        if self.delete_selection() {
            return;
        }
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

    // ---- moving (each with `select`: true keeps or starts a selection, false drops it)

    fn begin_move(&mut self, select: bool) {
        if select {
            if self.anchor.is_none() {
                self.anchor = Some((self.row, self.col));
            }
        } else {
            self.anchor = None;
        }
    }

    pub fn left(&mut self, select: bool) {
        self.begin_move(select);
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.len(self.row);
        }
    }

    pub fn right(&mut self, select: bool) {
        self.begin_move(select);
        if self.col < self.len(self.row) {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
    }

    pub fn up(&mut self, n: usize, select: bool) {
        self.begin_move(select);
        self.row = self.row.saturating_sub(n);
        self.col = self.col.min(self.len(self.row));
    }

    pub fn down(&mut self, n: usize, select: bool) {
        self.begin_move(select);
        self.row = (self.row + n).min(self.lines.len() - 1);
        self.col = self.col.min(self.len(self.row));
    }

    /// Home goes to the first character that is not a space; again, to the very start.
    pub fn home(&mut self, select: bool) {
        self.begin_move(select);
        let first = self.lines[self.row].chars().take_while(|c| *c == ' ').count();
        self.col = if self.col == first || first == self.len(self.row) { 0 } else { first };
    }

    pub fn end(&mut self, select: bool) {
        self.begin_move(select);
        self.col = self.len(self.row);
    }

    pub fn doc_start(&mut self, select: bool) {
        self.begin_move(select);
        (self.row, self.col) = (0, 0);
    }

    pub fn doc_end(&mut self, select: bool) {
        self.begin_move(select);
        self.row = self.lines.len() - 1;
        self.col = self.len(self.row);
    }

    /// A character's kind for jumping over words: letters, digits and `_` together, spaces, and any other sign.
    fn kind(c: char) -> u8 {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    }

    /// Where the previous word starts (the line above when at the start of one).
    fn word_before(&self) -> (usize, usize) {
        let (mut row, mut col) = (self.row, self.col);
        if col == 0 {
            return if row == 0 { (0, 0) } else { (row - 1, self.len(row - 1)) };
        }
        let chars: Vec<char> = self.lines[row].chars().collect();
        while col > 0 && Self::kind(chars[col - 1]) == 1 {
            col -= 1;
        }
        if col > 0 {
            let k = Self::kind(chars[col - 1]);
            while col > 0 && Self::kind(chars[col - 1]) == k {
                col -= 1;
            }
        }
        row = self.row;
        (row, col)
    }

    /// Where the next word ends (the start of the next line at the end of one).
    fn word_after(&self) -> (usize, usize) {
        let len = self.len(self.row);
        if self.col >= len {
            return if self.row + 1 < self.lines.len() { (self.row + 1, 0) } else { (self.row, len) };
        }
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        let mut col = self.col;
        while col < len && Self::kind(chars[col]) == 1 {
            col += 1;
        }
        if col < len {
            let k = Self::kind(chars[col]);
            while col < len && Self::kind(chars[col]) == k {
                col += 1;
            }
        }
        (self.row, col)
    }

    pub fn word_left(&mut self, select: bool) {
        self.begin_move(select);
        (self.row, self.col) = self.word_before();
    }

    pub fn word_right(&mut self, select: bool) {
        self.begin_move(select);
        (self.row, self.col) = self.word_after();
    }

    // ---- selection

    /// The selection as two positions, the earlier first; None when empty.
    #[must_use]
    pub fn selection(&self) -> Option<((usize, usize), (usize, usize))> {
        let a = self.anchor?;
        let b = (self.row, self.col);
        match a.cmp(&b) {
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Less => Some((a, b)),
            std::cmp::Ordering::Greater => Some((b, a)),
        }
    }

    #[must_use]
    pub fn selected_text(&self) -> Option<String> {
        let ((r1, c1), (r2, c2)) = self.selection()?;
        let mut out = String::new();
        for r in r1..=r2 {
            let line: Vec<char> = self.lines[r].chars().collect();
            let from = if r == r1 { c1 } else { 0 };
            let to = if r == r2 { c2 } else { line.len() };
            out.extend(&line[from.min(line.len())..to.min(line.len())]);
            if r != r2 {
                out.push('\n');
            }
        }
        Some(out)
    }

    /// Removes the selection; true when there was one.
    pub fn delete_selection(&mut self) -> bool {
        let Some(((r1, c1), (r2, c2))) = self.selection() else {
            self.anchor = None;
            return false;
        };
        self.snapshot();
        let head: String = self.lines[r1].chars().take(c1).collect();
        let tail: String = self.lines[r2].chars().skip(c2).collect();
        self.lines.splice(r1..=r2, [format!("{head}{tail}")]);
        (self.row, self.col) = (r1, c1);
        self.anchor = None;
        true
    }

    pub fn select_all(&mut self) {
        self.anchor = Some((0, 0));
        self.row = self.lines.len() - 1;
        self.col = self.len(self.row);
    }

    /// Text typed or pasted: a selection is replaced; newlines split lines (no indent added, it is a paste).
    pub fn insert_str(&mut self, text: &str) {
        self.delete_selection();
        self.snapshot();
        let text = text.replace('\r', "");
        let mut parts = text.split('\n');
        let first = parts.next().unwrap_or("");
        let b = self.byte_at(self.row, self.col);
        let rest = self.lines[self.row].split_off(b);
        self.lines[self.row].push_str(first);
        self.col += first.chars().count();
        for p in parts {
            self.row += 1;
            self.lines.insert(self.row, p.to_owned());
            self.col = p.chars().count();
        }
        self.lines[self.row].push_str(&rest);
    }

    // ---- deleting and lines

    pub fn delete_word_back(&mut self) {
        if self.delete_selection() {
            return;
        }
        let (r, c) = self.word_before();
        self.anchor = Some((r, c));
        self.delete_selection();
    }

    pub fn delete_word_forward(&mut self) {
        if self.delete_selection() {
            return;
        }
        let (r, c) = self.word_after();
        self.anchor = Some((r, c));
        self.delete_selection();
    }

    /// Cuts the rest of the line (the line break too when nothing is left of it).
    pub fn kill_line(&mut self) {
        self.anchor = None;
        if self.col >= self.len(self.row) {
            self.delete();
            return;
        }
        self.snapshot();
        let b = self.byte_at(self.row, self.col);
        self.lines[self.row].truncate(b);
    }

    pub fn duplicate_line(&mut self) {
        self.snapshot();
        let line = self.lines[self.row].clone();
        self.lines.insert(self.row + 1, line);
        self.row += 1;
    }

    /// The line (or each line of the selection) swapped with the one above (`up`) or below.
    pub fn move_lines(&mut self, up: bool) {
        let (first, last) = match self.selection() {
            Some(((r1, _), (r2, _))) => (r1, r2),
            None => (self.row, self.row),
        };
        if (up && first == 0) || (!up && last + 1 >= self.lines.len()) {
            return;
        }
        self.snapshot();
        if up {
            let above = self.lines.remove(first - 1);
            self.lines.insert(last, above);
            self.row -= 1;
            if let Some((r, _)) = self.anchor.as_mut() {
                *r -= 1;
            }
        } else {
            let below = self.lines.remove(last + 1);
            self.lines.insert(first, below);
            self.row += 1;
            if let Some((r, _)) = self.anchor.as_mut() {
                *r += 1;
            }
        }
    }

    /// `//` in front of the line (or of every line of the selection) or taken off when all have it.
    pub fn toggle_comment(&mut self) {
        let (first, last) = match self.selection() {
            Some(((r1, _), (r2, _))) => (r1, r2),
            None => (self.row, self.row),
        };
        self.snapshot();
        let all = (first..=last).all(|r| self.lines[r].trim().is_empty() || self.lines[r].trim_start().starts_with("//"));
        for r in first..=last {
            let indent = self.lines[r].chars().take_while(|c| *c == ' ').count();
            if all {
                let body = &self.lines[r][indent..];
                if let Some(rest) = body.strip_prefix("// ").or_else(|| body.strip_prefix("//")) {
                    self.lines[r] = format!("{}{rest}", " ".repeat(indent));
                }
            } else if !self.lines[r].trim().is_empty() {
                self.lines[r] = format!("{}// {}", " ".repeat(indent), &self.lines[r][indent..]);
            }
        }
        self.col = self.col.min(self.len(self.row));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_enter_keep_the_indent() {
        let mut e = Editor::new("  ab");
        e.end(false);
        e.newline();
        e.insert('c');
        assert_eq!(e.text(), "  ab\n  c");
        assert_eq!((e.row, e.col), (1, 3));
    }

    #[test]
    fn backspace_joins_lines_and_undo_restores() {
        let mut e = Editor::new("ab\ncd");
        e.down(1, false);
        e.backspace();
        assert_eq!(e.text(), "abcd");
        assert_eq!((e.row, e.col), (0, 2));
        e.undo();
        assert_eq!(e.text(), "ab\ncd");
    }

    #[test]
    fn offsets_count_bytes_of_the_whole_text() {
        let mut e = Editor::new("ab\ncé d");
        e.down(1, false);
        e.end(false);
        assert_eq!(e.offset(1, 0), 3);
        assert_eq!(e.offset(1, 2), 6);
    }

    #[test]
    fn cursor_stays_inside_short_lines() {
        let mut e = Editor::new("abcdef\nab");
        e.end(false);
        e.down(1, false);
        assert_eq!(e.col, 2);
    }

    #[test]
    fn words_are_jumped_by_kind() {
        let mut e = Editor::new("s(\"bd sd\").fast(2)");
        e.word_right(false);
        assert_eq!(e.col, 1, "s");
        e.word_right(false);
        assert_eq!(e.col, 3, "(\"");
        e.word_right(false);
        assert_eq!(e.col, 5, "bd");
        e.end(false);
        for want in [17, 16, 15, 11] {
            e.word_left(false);
            assert_eq!(e.col, want);
        }
    }

    #[test]
    fn a_selection_is_replaced_by_typing_and_copied() {
        let mut e = Editor::new("hello world");
        e.word_right(true);
        assert_eq!(e.selected_text().as_deref(), Some("hello"));
        e.insert('X');
        assert_eq!(e.text(), "X world");
        e.select_all();
        assert_eq!(e.selected_text().as_deref(), Some("X world"));
        assert!(e.delete_selection());
        assert_eq!(e.text(), "");
    }

    #[test]
    fn pasted_text_keeps_its_lines_without_indent() {
        let mut e = Editor::new("  a");
        e.end(false);
        e.insert_str("b\nc");
        assert_eq!(e.text(), "  ab\nc");
        assert_eq!((e.row, e.col), (1, 1));
    }

    #[test]
    fn lines_move_duplicate_and_comment() {
        let mut e = Editor::new("one\ntwo\nthree");
        e.down(1, false);
        e.move_lines(true);
        assert_eq!(e.text(), "two\none\nthree");
        e.duplicate_line();
        assert_eq!(e.text(), "two\ntwo\none\nthree");
        e.toggle_comment();
        assert_eq!(e.lines[1], "// two");
        e.toggle_comment();
        assert_eq!(e.lines[1], "two");
    }

    #[test]
    fn deleting_a_word_and_killing_a_line() {
        let mut e = Editor::new("fast slow rev");
        e.end(false);
        e.delete_word_back();
        assert_eq!(e.text(), "fast slow ");
        e.home(false);
        e.kill_line();
        assert_eq!(e.text(), "");
    }
}
