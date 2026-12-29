//! A field for a text with several lines, as high as the text needs.

use std::ops::Range;

use lindworm_app::CursorIcon;
use lindworm_draw::Color;

use crate::ui::Typing;
use crate::{Id, Key, ROW, Rect, Style, TextEdit, Ui};

/// The distance from one row to the next.
const STEP: f32 = 18.0;
const SIDE: f32 = 8.0;

impl Ui {
    /// How high the field is for a text, or for what is typed there at the moment.
    pub fn lines_height(&mut self, id: Id, width: f32, text: &str) -> f32 {
        let typed = self.typing.as_ref().filter(|typing| typing.id == id);
        let typed = typed.map(|typing| typing.edit.text().to_owned());
        let rows = self.rows(typed.as_deref().unwrap_or(text), width - 2.0 * SIDE);
        ROW + (rows.len() - 1) as f32 * STEP
    }

    /// Like [`Ui::text_field`], for a text with several lines. Enter ends it too, and with
    /// Shift it starts a new line. `rect` is as high as [`Ui::lines_height`].
    pub fn lines_field(&mut self, id: Id, rect: Rect, text: &str, hint: &str) -> Option<String> {
        let ends = self.input.key(Key::Enter) && !self.input.shift;
        let typed = self.typed_text(id, rect, text, ends);
        match &typed {
            Some(typed) => self.draw_rows(rect, typed, hint),
            None => self.draw_rows_or_typing(id, rect, text, hint),
        }
        typed.filter(|new| new != text)
    }

    /// Where the rows of a text start and end. A line that is too long goes on in the next
    /// row, after a space if it has one.
    fn rows(&mut self, text: &str, width: f32) -> Vec<Range<usize>> {
        let width = width * self.scale();
        let mut rows = Vec::new();
        let mut start = 0;
        for line in text.split('\n') {
            let end = start + line.len();
            while let Some(part) = self.first_row(&text[start..end], width) {
                rows.push(start..start + part);
                start += part;
            }
            rows.push(start..end);
            start = end + 1;
        }
        rows
    }

    /// How much of a line is in its first row, if there is not enough room for all of it.
    fn first_row(&mut self, line: &str, width: f32) -> Option<usize> {
        let laid = self.lay_out(line, Style::Body);
        if laid.width <= width {
            return None;
        }
        let ends = line.char_indices().map(|(place, letter)| (place, place + letter.len_utf8()));
        let fits = |place: usize| laid.position_of(place) <= width;
        let spaces = ends.clone().filter(|(place, _)| line[*place..].starts_with(' '));
        // A space at the end of a row needs no room.
        let word = spaces.take_while(|(space, _)| fits(*space)).last();
        let letter = ends.clone().take_while(|(_, end)| fits(*end)).last();
        let end = word.or(letter).or(ends.clone().next())?.1;
        (end < line.len()).then_some(end)
    }

    fn draw_rows(&mut self, rect: Rect, text: &str, hint: &str) {
        if text.is_empty() {
            return self.draw_field(rect, "", hint);
        }
        self.round(rect, self.theme.field);
        let rows = self.rows(text, rect.width - 2.0 * SIDE);
        for (number, row) in rows.into_iter().enumerate() {
            let line = self.lay_out(&text[row], Style::Body);
            let color = self.theme.text;
            self.draw_line(&line, rect.left + SIDE, middle(rect, number), Style::Body, color);
        }
    }

    fn draw_rows_or_typing(&mut self, id: Id, rect: Rect, text: &str, hint: &str) {
        if self.hovers(rect) {
            self.cursor = CursorIcon::Text;
        }
        if !self.is_typing_in(id) {
            return self.draw_rows(rect, text, hint);
        }
        let Some(mut typing) = self.typing.take() else { return };
        let width = rect.width - 2.0 * SIDE;
        self.edit_rows(&mut typing.edit, width);
        self.draw_rows(rect, typing.edit.text(), hint);
        self.push(
            self.shape(rect, Color::CLEAR).rounded(self.theme.corner).bordered(1.5, self.accent),
        );
        let rows = self.rows(typing.edit.text(), width);
        self.draw_selection(rect, &typing.edit, &rows);

        let drag = Id::new("select text").with(id);
        if self.drags(drag, rect) {
            let number = ((self.input.mouse[1] - rect.top - (ROW - STEP) / 2.0) / STEP).max(0.0);
            let row = rows[(number as usize).min(rows.len() - 1)].clone();
            let place = self.place_in(&typing.edit, row, self.input.mouse[0] - rect.left - SIDE);
            let is_moved = self.drag_distance().iter().any(|distance| distance.abs() > 2.0);
            if self.input.double_clicked {
                typing.edit.select_word(place);
            } else if self.input.clicked {
                // The click that started typing keeps a short text selected.
                if !typing.drawn || rows.len() > 1 {
                    typing.edit.move_to(place, self.input.shift);
                }
            } else if is_moved {
                typing.edit.move_to(place, true);
            }
        }
        self.typing = Some(Typing { id, drawn: true, ..typing });
    }

    fn draw_selection(&mut self, rect: Rect, edit: &TextEdit, rows: &[Range<usize>]) {
        let selection = edit.selection();
        for (number, row) in rows.iter().enumerate() {
            let line = self.lay_out(&edit.text()[row.clone()], Style::Body);
            let scale = self.scale();
            let left = |place: usize| {
                rect.left
                    + SIDE
                    + line.position_of(place.clamp(row.start, row.end) - row.start) / scale
            };
            let top = middle(rect, number) - STEP / 2.0;
            let (from, to) = (left(selection.start), left(selection.end));
            if from < to {
                let marked = Rect::new(from, top, to - from, STEP);
                self.fill(marked, self.accent.opacity(0.35));
            }
            if number == row_at(rows, edit.cursor()) {
                let cursor = Rect::new(left(edit.cursor()) - 0.75, top + 1.0, 1.5, STEP - 2.0);
                self.fill(cursor, self.accent);
            }
        }
    }

    /// Applies what the user typed.
    fn edit_rows(&mut self, edit: &mut TextEdit, width: f32) {
        self.edit_shortcuts(edit);
        let (shift, command) = (self.input.shift, self.input.command);
        for key in self.input.keys.clone() {
            let rows = self.rows(edit.text(), width);
            let number = row_at(&rows, edit.cursor());
            let row = rows[number].clone();
            let goes_on = rows.get(number + 1).is_some_and(|next| next.start == row.end);
            match key {
                Key::Enter => edit.insert("\n"),
                Key::Up if number > 0 => self.go_to_row(edit, row, rows[number - 1].clone()),
                Key::Down if number + 1 < rows.len() => {
                    self.go_to_row(edit, row, rows[number + 1].clone());
                }
                Key::Home if !command => edit.move_to(row.start, shift),
                // The place after the last letter is already in the next row.
                Key::End if !command && goes_on => {
                    let last =
                        edit.text()[row.clone()].chars().next_back().map_or(0, char::len_utf8);
                    edit.move_to(row.end - last, shift);
                }
                Key::End if !command => edit.move_to(row.end, shift),
                _ => edit.press(key, shift, command),
            }
        }
        if !self.input.text.is_empty() {
            edit.insert(&self.input.text);
        }
    }

    /// Moves the cursor up or down.
    fn go_to_row(&mut self, edit: &mut TextEdit, from: Range<usize>, to: Range<usize>) {
        let line = self.lay_out(&edit.text()[from.clone()], Style::Body);
        let distance = line.position_of(edit.cursor() - from.start) / self.scale();
        let place = self.place_in(edit, to, distance);
        edit.move_to(place, self.input.shift);
    }

    /// The place in a row that is closest to a distance from its start.
    fn place_in(&mut self, edit: &TextEdit, row: Range<usize>, distance: f32) -> usize {
        let text = &edit.text()[row.clone()];
        let line = self.lay_out(text, Style::Body);
        row.start + line.byte_at(text, distance * self.scale())
    }
}

fn row_at(rows: &[Range<usize>], place: usize) -> usize {
    rows.iter().rposition(|row| row.start <= place).expect("the first row starts at 0")
}

fn middle(rect: Rect, number: usize) -> f32 {
    rect.top + ROW / 2.0 + number as f32 * STEP
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> Ui {
        Ui::new(crate::Theme::default())
    }

    #[test]
    fn a_long_line_goes_on_in_the_next_row() {
        let mut ui = ui();
        let text = "one two three four\n\nfive";
        let rows = ui.rows(text, 60.0);
        let shown: Vec<&str> = rows.iter().map(|row| &text[row.clone()]).collect();
        assert_eq!(shown, ["one two ", "three ", "four", "", "five"]);
        // A word that is wider than the field is cut, and every row has a letter.
        assert_eq!(ui.rows("ääää", 0.1).len(), 4);
        assert_eq!(ui.rows("", 60.0).len(), 1, "an empty text has a row to type in");
    }

    #[test]
    fn the_cursor_moves_from_row_to_row() {
        let mut ui = ui();
        let mut edit = TextEdit::new("one two three\nfour");
        edit.move_to(edit.text().len(), false);
        let mut press = |key, shift| {
            ui.input = crate::Input { keys: vec![key], shift, ..crate::Input::default() };
            ui.edit_rows(&mut edit, 60.0);
            (edit.cursor(), edit.text().to_owned())
        };
        assert_eq!(press(Key::Home, false).0, 14);
        assert_eq!(press(Key::Up, false).0, 8);
        assert_eq!(press(Key::Up, false).0, 0);
        // Before the space that the row ends with.
        assert_eq!(press(Key::End, false).0, 7);
        assert_eq!(press(Key::Enter, true), (8, "one two\n three\nfour".to_owned()));
    }
}
