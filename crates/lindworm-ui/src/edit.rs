use std::ops::Range;

/// Spaces for one step of indentation.
const INDENT: &str = "    ";

/// Text with a cursor, a selection and undo steps. Places are counted in bytes
/// and always lie between two characters.
#[derive(Clone, Default, Debug)]
pub struct TextEdit {
    text: String,
    cursor: usize,
    /// The other end of the selection. Equal to the cursor if there is none.
    anchor: usize,
    /// The column that moving up and down tries to stay in.
    column: Option<usize>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}

#[derive(Clone, Debug)]
struct Change {
    at: usize,
    removed: String,
    added: String,
    /// Whether it was typed letter by letter, so that the next one belongs to it.
    typed: bool,
}

/// A key that means something in a text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Backspace,
    Delete,
    Enter,
    Tab,
}

impl TextEdit {
    /// The cursor starts at the beginning.
    pub fn new(text: impl Into<String>) -> TextEdit {
        TextEdit { text: text.into(), ..TextEdit::default() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    /// Moves the cursor. `select` keeps the other end of the selection.
    pub fn move_to(&mut self, place: usize, select: bool) {
        let place = self.text.floor_char_boundary(place);
        self.cursor = place;
        if !select {
            self.anchor = place;
        }
        self.column = None;
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.move_to(range.start, false);
        self.move_to(range.end, true);
    }

    pub fn select_word(&mut self, place: usize) {
        self.select(self.word_at(place));
    }

    /// The letters around a place that belong together. Right behind a word, that
    /// is still the word.
    pub fn word_at(&self, place: usize) -> Range<usize> {
        let mut place = self.text.floor_char_boundary(place);
        let kind = |letter: Option<char>| letter.map(is_word_letter);
        let mut after = kind(self.text[place..].chars().next());
        let last = self.text[..place].chars().next_back();
        if after != Some(true) && kind(last) == Some(true) {
            place -= last.map_or(0, char::len_utf8);
            after = Some(true);
        }
        let same = |letter: &(usize, char)| kind(Some(letter.1)) == after;
        let length = |(_, letter): (usize, char)| letter.len_utf8();
        let before = self.text[..place].char_indices().rev().take_while(same);
        let start = place - before.map(length).sum::<usize>();
        let end =
            place + self.text[place..].char_indices().take_while(same).map(length).sum::<usize>();
        start..end
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Replaces the selection, or inserts at the cursor.
    pub fn insert(&mut self, new: &str) {
        self.replace(self.selection(), new);
    }

    /// Replaces any part of the text and puts the cursor behind it.
    pub fn replace(&mut self, range: Range<usize>, new: &str) {
        if range.is_empty() && new.is_empty() {
            return;
        }
        let removed = self.text[range.clone()].to_owned();
        self.text.replace_range(range.clone(), new);
        self.redo.clear();
        // Letters typed in a row are undone together, word by word.
        let typed = removed.is_empty() && new.chars().count() == 1;
        let continues = self.undo.last_mut().filter(|last| {
            typed
                && last.typed
                && last.at + last.added.len() == range.start
                && !(new.starts_with(char::is_whitespace) || last.added.ends_with('\n'))
        });
        match continues {
            Some(last) => last.added.push_str(new),
            None => {
                let added = new.to_owned();
                self.undo.push(Change { at: range.start, removed, added, typed });
            }
        }
        self.move_to(range.start + new.len(), false);
    }

    /// Returns whether there was something to undo.
    pub fn undo(&mut self) -> bool {
        let Some(change) = self.undo.pop() else { return false };
        let Change { at, removed, added, .. } = &change;
        self.text.replace_range(*at..at + added.len(), removed);
        self.move_to(at + removed.len(), false);
        self.redo.push(change);
        true
    }

    /// Returns whether there was something to redo.
    pub fn redo(&mut self) -> bool {
        let Some(change) = self.redo.pop() else { return false };
        let Change { at, removed, added, .. } = &change;
        self.text.replace_range(*at..at + removed.len(), added);
        self.move_to(at + added.len(), false);
        self.undo.push(change);
        true
    }

    /// Handles a key in a text with one line. Enter and Tab do nothing.
    pub fn press(&mut self, key: Key, select: bool, by_word: bool) {
        let selection = self.selection();
        let has_selection = !selection.is_empty();
        match key {
            Key::Left if has_selection && !select => self.move_to(selection.start, false),
            Key::Right if has_selection && !select => self.move_to(selection.end, false),
            Key::Left => self.move_to(self.before(by_word), select),
            Key::Right => self.move_to(self.after(by_word), select),
            Key::Home | Key::Up | Key::PageUp => self.move_to(0, select),
            Key::End | Key::Down | Key::PageDown => self.move_to(self.text.len(), select),
            Key::Backspace | Key::Delete if has_selection => self.replace(selection, ""),
            Key::Backspace => self.replace(self.before(by_word)..self.cursor, ""),
            Key::Delete => self.replace(self.cursor..self.after(by_word), ""),
            Key::Enter | Key::Tab => {}
        }
    }

    /// Handles a key in a text with many lines. `page` is how many lines are
    /// visible.
    pub fn press_in_lines(&mut self, key: Key, select: bool, by_word: bool, page: usize) {
        match key {
            Key::Up => self.move_lines(-1, select),
            Key::Down => self.move_lines(1, select),
            Key::PageUp => self.move_lines(-(page as isize), select),
            Key::PageDown => self.move_lines(page as isize, select),
            Key::Home => {
                let line = self.line_at(self.cursor);
                let text = &self.text[line.clone()];
                let first_letter = line.start + text.len() - text.trim_start().len();
                let place = if self.cursor == first_letter { line.start } else { first_letter };
                self.move_to(place, select);
            }
            Key::End => self.move_to(self.line_at(self.cursor).end, select),
            Key::Enter => {
                let start = self.selection().start;
                let before = &self.text[self.line_at(start).start..start];
                let mut indent = before[..before.len() - before.trim_start().len()].to_owned();
                if before.trim_end().ends_with(['{', '(', '[']) {
                    indent.push_str(INDENT);
                }
                self.insert(&format!("\n{indent}"));
            }
            Key::Tab if self.selected().contains('\n') || select => self.indent_lines(select),
            Key::Tab => self.insert(INDENT),
            Key::Backspace if self.selection().is_empty() && !by_word => {
                let before = &self.text[self.line_at(self.cursor).start..self.cursor];
                let is_indent = !before.is_empty() && before.chars().all(|letter| letter == ' ');
                let length = if is_indent { (before.len() - 1) % INDENT.len() + 1 } else { 0 };
                match length {
                    0 => self.press(key, select, by_word),
                    _ => self.replace(self.cursor - length..self.cursor, ""),
                }
            }
            _ => self.press(key, select, by_word),
        }
    }

    /// Adds or removes a step of indentation on every selected line.
    fn indent_lines(&mut self, remove: bool) {
        self.change_lines(|line| {
            if remove {
                let spaces = line.len() - line.trim_start_matches(' ').len();
                line[spaces.min(INDENT.len())..].to_owned()
            } else if line.is_empty() {
                String::new()
            } else {
                format!("{INDENT}{line}")
            }
        });
    }

    /// Changes every selected line. A selection then holds all of them. A cursor
    /// without one stays at its letter.
    fn change_lines(&mut self, change: impl Fn(&str) -> String) {
        let range = self.selected_lines();
        let old = &self.text[range.clone()];
        let new = old.split('\n').map(change).collect::<Vec<String>>().join("\n");
        let has_selection = !self.selection().is_empty();
        let moved = new.len() as isize - old.len() as isize;
        let cursor = self.cursor;
        self.replace(range.clone(), &new);
        if has_selection {
            self.select(range.start..range.start + new.len());
        } else {
            self.move_to(cursor.saturating_add_signed(moved).max(range.start), false);
        }
    }

    /// From the start of the first selected line to the end of the last one. A
    /// line of which only the start is reached does not count.
    fn selected_lines(&self) -> Range<usize> {
        let selection = self.selection();
        let mut end = selection.end;
        if end > selection.start && self.text[..end].ends_with('\n') {
            end -= 1;
        }
        self.line_at(selection.start).start..self.line_at(end).end
    }

    /// Replaces a part of the text. The cursor and the other end of the selection
    /// move along by `moved` bytes.
    fn replace_lines(&mut self, range: Range<usize>, new: &str, moved: isize) {
        let (cursor, anchor) = (self.cursor, self.anchor);
        self.replace(range, new);
        let follow = |place: usize| place.saturating_add_signed(moved);
        self.move_to(follow(anchor), false);
        self.move_to(follow(cursor), true);
    }

    /// Puts `mark` in front of the selected lines, or takes it away if all of
    /// them have it.
    pub fn comment_lines(&mut self, mark: &str) {
        let range = self.selected_lines();
        let old = self.text[range].to_owned();
        let has_text = |line: &&str| !line.trim().is_empty();
        let indent = |line: &str| line.len() - line.trim_start().len();
        let removes = old.lines().filter(has_text).all(|line| line.trim_start().starts_with(mark))
            && old.lines().any(|line| has_text(&line));
        let depth = old.lines().filter(has_text).map(indent).min().unwrap_or(0);
        self.change_lines(|line| {
            if line.trim().is_empty() {
                return line.to_owned();
            }
            if !removes {
                return format!("{}{mark} {}", &line[..depth], &line[depth..]);
            }
            let (spaces, rest) = line.split_at(indent(line));
            let rest = rest.strip_prefix(mark).unwrap_or(rest);
            format!("{spaces}{}", rest.strip_prefix(' ').unwrap_or(rest))
        });
    }

    /// Swaps the selected lines with the one above or below.
    pub fn shift_lines(&mut self, up: bool) {
        let range = self.selected_lines();
        if up && range.start > 0 {
            let above = self.line_at(range.start - 1);
            let new = format!("{}\n{}", &self.text[range.clone()], &self.text[above.clone()]);
            let moved = above.start as isize - range.start as isize;
            self.replace_lines(above.start..range.end, &new, moved);
        } else if !up && range.end < self.text.len() {
            let below = self.line_at(range.end + 1);
            let new = format!("{}\n{}", &self.text[below.clone()], &self.text[range.clone()]);
            let moved = below.len() as isize + 1;
            self.replace_lines(range.start..below.end, &new, moved);
        }
    }

    /// Repeats the selected lines below.
    pub fn duplicate_lines(&mut self) {
        let range = self.selected_lines();
        let new = format!("\n{}", &self.text[range.clone()]);
        self.replace_lines(range.end..range.end, &new, new.len() as isize);
    }

    /// The line that a place is in, without its line break.
    pub fn line_at(&self, place: usize) -> Range<usize> {
        let start = self.text[..place].rfind('\n').map_or(0, |at| at + 1);
        let end = self.text[place..].find('\n').map_or(self.text.len(), |at| place + at);
        start..end
    }

    fn move_lines(&mut self, lines: isize, select: bool) {
        let mut line = self.line_at(self.cursor);
        let here = self.text[line.start..self.cursor].chars().count();
        let column = self.column.unwrap_or(here);
        for _ in 0..lines.unsigned_abs() {
            line = match lines {
                ..0 if line.start > 0 => self.line_at(line.start - 1),
                0.. if line.end < self.text.len() => self.line_at(line.end + 1),
                _ => break,
            };
        }
        let text = &self.text[line.clone()];
        let place = text.char_indices().nth(column).map_or(line.end, |(at, _)| line.start + at);
        self.move_to(place, select);
        self.column = Some(column);
    }

    fn before(&self, by_word: bool) -> usize {
        let text = &self.text[..self.cursor];
        if by_word {
            let trimmed = text.trim_end();
            let word = trimmed.trim_end_matches(is_word_letter);
            return if word.len() < trimmed.len() { word.len() } else { last_start(trimmed) };
        }
        last_start(text)
    }

    fn after(&self, by_word: bool) -> usize {
        let text = &self.text[self.cursor..];
        let next = |text: &str| text.chars().next().map_or(0, char::len_utf8);
        if by_word {
            let trimmed = text.trim_start();
            let rest = trimmed.trim_start_matches(is_word_letter);
            let word = trimmed.len() - rest.len();
            let length = if word > 0 { word } else { next(trimmed) };
            return self.cursor + text.len() - trimmed.len() + length;
        }
        self.cursor + next(text)
    }
}

/// Whether a character belongs to a word, such as a name in code.
fn is_word_letter(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

/// Where the last character starts.
fn last_start(text: &str) -> usize {
    text.char_indices().next_back().map_or(0, |(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> TextEdit {
        let mut edit = TextEdit::new(text.replace('|', ""));
        edit.move_to(text.find('|').unwrap(), false);
        edit
    }

    fn shown(edit: &TextEdit) -> String {
        let mut text = edit.text().to_owned();
        text.insert(edit.cursor(), '|');
        text
    }

    #[test]
    fn moving_and_deleting_respects_letters_and_words() {
        let press = |text: &str, key, by_word| {
            let mut edit = at(text);
            edit.press(key, false, by_word);
            shown(&edit)
        };
        assert_eq!(press("blå| måne", Key::Backspace, false), "bl| måne");
        assert_eq!(press("bl|å", Key::Right, false), "blå|");
        assert_eq!(press("one two_b|", Key::Left, true), "one |two_b");
        assert_eq!(press("one| two_b.x", Key::Right, true), "one two_b|.x");
        assert_eq!(press("a.|", Key::Backspace, true), "a|");
        assert_eq!(press("|", Key::Backspace, true), "|");
        assert_eq!(press("a|", Key::Delete, true), "a|");
    }

    #[test]
    fn lines_can_be_commented_moved_and_repeated() {
        let change = |text: &str, change: fn(&mut TextEdit)| {
            let mut edit = at(text);
            change(&mut edit);
            let after = shown(&edit);
            edit.undo();
            assert_eq!(edit.text(), text.replace('|', ""), "one step takes it back");
            after
        };
        let comment: fn(&mut TextEdit) = |edit| edit.comment_lines("//");
        assert_eq!(change("a\n    b|c\n", comment), "a\n    // b|c\n");
        assert_eq!(change("a\n    // b|c\n", comment), "a\n    b|c\n");
        assert_eq!(change("a\nb|", |edit| edit.shift_lines(true)), "b|\na");
        assert_eq!(change("a|\nblå\nc", |edit| edit.shift_lines(false)), "blå\na|\nc");
        assert_eq!(change("a\nb|c", |edit| edit.duplicate_lines()), "a\nbc\nb|c");
        assert_eq!(change("|a", |edit| edit.shift_lines(true)), "|a");

        // The last line is not meant if only its start is selected.
        let mut edit = TextEdit::new("  a\n\n    b\nc");
        edit.select(0..11);
        edit.comment_lines("//");
        assert_eq!(edit.text(), "  // a\n\n  //   b\nc");
        edit.comment_lines("//");
        assert_eq!(edit.text(), "  a\n\n    b\nc");
    }

    #[test]
    fn typing_is_undone_word_by_word() {
        let mut edit = TextEdit::new("");
        "one two".chars().for_each(|letter| edit.insert(&letter.to_string()));
        edit.undo();
        assert_eq!(edit.text(), "one");
        edit.undo();
        assert_eq!(edit.text(), "");
        assert!(!edit.undo());
        assert!(edit.redo() && edit.redo() && !edit.redo());
        assert_eq!(shown(&edit), "one two|");
        edit.undo();
        edit.insert("!");
        assert!(!edit.redo(), "a new change forgets what was undone");
        assert_eq!(edit.text(), "one!");

        edit.insert(" pasted");
        edit.insert("s");
        edit.undo();
        assert_eq!(edit.text(), "one! pasted", "a paste is a step of its own");
    }

    #[test]
    fn enter_and_tab_keep_code_tidy() {
        let press = |text: &str, key, shift| {
            let mut edit = at(text);
            edit.press_in_lines(key, shift, false, 10);
            shown(&edit)
        };
        assert_eq!(press("    if x {|", Key::Enter, false), "    if x {\n        |");
        assert_eq!(press("    let a;|", Key::Enter, false), "    let a;\n    |");
        assert_eq!(press("        |", Key::Backspace, false), "    |");
        assert_eq!(press("      |x", Key::Backspace, false), "    |x");
        assert_eq!(press("        a|", Key::Tab, true), "    a|");
        assert_eq!(press("    a|b", Key::Home, false), "    |ab");
        assert_eq!(press("    |ab", Key::Home, false), "|    ab");

        // Without a selection, nothing gets selected.
        let mut edit = at("        ab|c");
        edit.press_in_lines(Key::Tab, true, false, 10);
        assert_eq!((shown(&edit).as_str(), edit.selected()), ("    ab|c", ""));

        // A line of which only the start is selected is not meant.
        let mut edit = TextEdit::new("a\nb\nc");
        edit.select(0..4);
        edit.press_in_lines(Key::Tab, false, false, 10);
        assert_eq!((edit.text(), edit.selected()), ("    a\n    b\nc", "    a\n    b"));

        let mut edit = TextEdit::new("a\n\n  b");
        edit.select_all();
        edit.press_in_lines(Key::Tab, false, false, 10);
        assert_eq!(edit.text(), "    a\n\n      b");
        edit.press_in_lines(Key::Tab, true, false, 10);
        assert_eq!(edit.text(), "a\n\n  b");
    }

    #[test]
    fn up_and_down_remember_the_column() {
        let mut edit = at("long line|\nx\nlong again");
        edit.press_in_lines(Key::Down, false, false, 10);
        assert_eq!(shown(&edit), "long line\nx|\nlong again");
        edit.press_in_lines(Key::Down, false, false, 10);
        assert_eq!(shown(&edit), "long line\nx\nlong agai|n");
        edit.press_in_lines(Key::PageUp, false, false, 10);
        assert_eq!(shown(&edit), "long line|\nx\nlong again");
    }

    #[test]
    fn double_click_selects_a_word() {
        let mut edit = TextEdit::new("let moon_x = 1;");
        edit.select_word(6);
        assert_eq!(edit.selected(), "moon_x");
        edit.select_word(15);
        assert_eq!(edit.selected(), "");
    }

    #[test]
    fn the_end_of_a_word_belongs_to_it() {
        let edit = TextEdit::new("fn fly(x: å) ");
        let word = |place| &edit.text()[edit.word_at(place)];
        assert_eq!([0, 2, 3, 6].map(word), ["fn", "fn", "fly", "fly"]);
        assert_eq!(word(edit.text().len() - 2), "å");
    }
}
