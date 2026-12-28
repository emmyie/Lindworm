use lindworm_app::CursorIcon;
use lindworm_draw::{Color, Shape};

use crate::ui::Typing;
use crate::{Icon, Id, Key, Rect, Style, TextEdit, Theme, Ui};

/// The usual height of a row, such as in a list.
pub const ROW: f32 = 26.0;
/// How far to drag a number for one step.
const POINTS_PER_STEP: f32 = 6.0;
const SCROLLBAR: f32 = 7.0;

/// How a button looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    /// No background until the mouse is over it.
    Plain,
    /// Like [`Button::Plain`], but shown as switched on.
    On,
    Raised,
    /// What a panel or a dialog is most likely used for.
    Main,
    /// Like [`Button::Main`], for what takes something away.
    Danger,
    /// Like [`Button::Main`], for what may not do what the user expects.
    Careful,
}

pub struct Tab<'a> {
    pub icon: Option<Icon>,
    pub text: &'a str,
    /// A small number behind the text, such as how many problems there are.
    pub count: usize,
    /// Shows that something in it is not saved.
    pub is_changed: bool,
}

/// What was done with one of [`Ui::file_tabs`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabClick {
    Show(usize),
    Close(usize),
}

impl<'a> Tab<'a> {
    pub fn new(text: &'a str) -> Tab<'a> {
        Tab { icon: None, text, count: 0, is_changed: false }
    }
}

/// One line in a menu.
#[derive(Clone, Default, Debug)]
pub struct Entry {
    pub icon: Option<Icon>,
    pub text: String,
    /// Shown at the right, such as a shortcut.
    pub hint: String,
    pub disabled: bool,
    /// Draws a line above.
    pub separate: bool,
}

/// How the user changed a number.
#[derive(PartialEq, Debug)]
pub enum NumberEdit {
    Typed(String),
    /// Dragged to the right, or to the left if negative.
    Steps(i32),
    /// Dragged to a place between the smallest and the largest value, from 0 to
    /// 1. Only if the field has a `part`.
    Part(f32),
}

/// What a field for a number shows.
#[derive(Clone, Copy, Default)]
pub struct NumberField<'a> {
    pub text: &'a str,
    /// A letter in front, such as `x`.
    pub name: Option<(&'a str, Color)>,
    pub unit: &'a str,
    /// Where the number is between its limits, from 0 to 1.
    pub part: Option<f32>,
}

impl Ui {
    /// Returns whether it was clicked.
    pub fn button(&mut self, rect: Rect, look: Button, icon: Option<Icon>, text: &str) -> bool {
        let id = Id::new(("button", text, rect.left as i32, rect.top as i32));
        let hovered = self.hovers(rect);
        let glow = self.fade(id, hovered);
        let theme = &self.theme;
        let (fill, color) = match look {
            Button::Plain => (theme.raised.opacity(glow), theme.muted.mix(theme.text, glow)),
            Button::On => (self.accent.opacity(0.16 + 0.08 * glow), self.accent),
            Button::Raised => (theme.raised.mix(theme.raised_hover, glow), theme.text),
            Button::Main => {
                let bright = self.accent.mix(Color::hex(0xffffff), 0.14 * glow);
                (bright, Theme::text_on(bright))
            }
            Button::Careful => {
                (theme.warning.opacity(0.18 + 0.1 * glow), theme.warning.mix(theme.text, 0.2))
            }
            Button::Danger => {
                let red = theme.bad.mix(Color::hex(0x7a1010), 0.45 - 0.2 * glow);
                (red, Theme::text_on(red))
            }
        };
        let shape = self.shape(rect, fill).rounded(theme.corner);
        let corners = [theme.corner, theme.corner, -8.0, theme.corner];
        self.push(if look == Button::Main { Shape { corners, ..shape } } else { shape });

        let is_strong = matches!(look, Button::Main | Button::Danger | Button::Careful);
        let style = if is_strong { Style::Strong } else { Style::Body };
        let width = if text.is_empty() { 0.0 } else { self.text_width(text, style) };
        let icon_width = if icon.is_some() { 16.0 } else { 0.0 };
        let space = if width > 0.0 && icon.is_some() { 7.0 } else { 0.0 };
        let mut inside = rect.middle((icon_width + space + width).min(rect.width), rect.height);
        if let Some(icon) = icon {
            self.icon(inside.cut_left(icon_width), icon, 16.0, color);
            inside.cut_left(space);
        }
        self.text(inside, text, style, color);
        if hovered {
            self.cursor = CursorIcon::Pointer;
        }
        self.clicks(rect)
    }

    /// The width that [`Ui::button`] needs.
    pub fn button_width(&mut self, icon: Option<Icon>, text: &str) -> f32 {
        let icon_width = if icon.is_some() { 23.0 } else { 0.0 };
        self.text_width(text, Style::Strong) + icon_width + 24.0
    }

    /// A small button with only an icon, explained by `tip`.
    pub fn icon_button(&mut self, rect: Rect, icon: Icon, tip: &str, on: bool) -> bool {
        self.tip(rect, tip);
        self.button(rect, if on { Button::On } else { Button::Plain }, Some(icon), "")
    }

    /// Draws the header of a panel with tabs. Returns the space left over at the
    /// right, and which tab was clicked.
    pub fn tabs(&mut self, header: Rect, tabs: &[Tab], current: usize) -> (Rect, Option<usize>) {
        self.fill(header, self.theme.bar);
        let mut row = header;
        row.cut_left(6.0);
        let mut clicked = None;
        for (index, tab) in tabs.iter().enumerate() {
            let rect = row.cut_left(self.tab_width(tab));
            row.cut_left(2.0);
            self.draw_tab(rect, tab, index == current);
            if self.clicks(rect) {
                clicked = Some(index);
            }
        }
        (row, clicked)
    }

    /// Like [`Ui::tabs`], but every tab can be closed. If there is not enough room
    /// for all of them, they can be scrolled.
    pub fn file_tabs(
        &mut self,
        id: Id,
        header: Rect,
        tabs: &[Tab],
        current: usize,
    ) -> Option<TabClick> {
        const CLOSE: f32 = 18.0;
        self.fill(header, self.theme.bar);
        let mut area = header;
        area.cut_left(6.0);
        let widths: Vec<f32> = tabs.iter().map(|tab| self.tab_width(tab) + CLOSE).collect();
        let start = |place: usize| widths[..place].iter().sum::<f32>() + place as f32 * 2.0;
        let hidden = (start(tabs.len()) - area.width).max(0.0);
        let mut shift = self.numbers.get(&id).copied().unwrap_or(0.0);
        let shown = self.numbers.insert(id.with("current"), current as f32);
        if shown != Some(current as f32) && current < tabs.len() {
            shift = shift.min(start(current)).max(start(current) + widths[current] - area.width);
        }
        if self.hovers(area) {
            shift -= self.input.scrolled * 80.0;
        }
        shift = shift.clamp(0.0, hidden);
        self.numbers.insert(id, shift);

        let mut found = None;
        self.clipped(area, |ui| {
            for (index, tab) in tabs.iter().enumerate() {
                let left = area.left + start(index) - shift;
                let rect = Rect::new(left, area.top, widths[index], area.height);
                ui.draw_tab(rect, tab, index == current);
                let hovered = ui.hovers(rect);
                let mut close = rect;
                close.cut_right(8.0);
                let mut close = close.cut_right(CLOSE).middle(CLOSE, CLOSE);
                close.top += 2.0;
                if tab.is_changed && !ui.hovers(close) {
                    ui.push(ui.shape(close.middle(7.0, 7.0), ui.theme.warning).rounded(3.5));
                } else if hovered || index == current {
                    ui.icon_button(close, Icon::Close, "Close", false);
                }
                if ui.clicks(close) || hovered && ui.input.middle_clicked {
                    found = Some(TabClick::Close(index));
                } else if ui.clicks(rect) {
                    found = Some(TabClick::Show(index));
                }
            }
        });
        found
    }

    fn tab_width(&mut self, tab: &Tab) -> f32 {
        let icon = if tab.icon.is_some() { 21.0 } else { 0.0 };
        let count = match tab.count {
            0 => 0.0,
            count => self.text_width(&count.to_string(), Style::Small) + 7.0,
        };
        self.text_width(tab.text, Style::Body) + icon + count + 24.0
    }

    fn draw_tab(&mut self, rect: Rect, tab: &Tab, is_current: bool) {
        let hovered = self.hovers(rect);
        let id = Id::new(("tab", tab.text, rect.left as i32, rect.top as i32));
        let glow = self.fade(id, hovered);
        let theme = &self.theme;
        let color = if is_current { theme.text } else { theme.muted.mix(theme.text, glow) };
        if is_current {
            let shown = Rect { top: rect.top + 4.0, height: rect.height - 4.0, ..rect };
            let corners = [theme.corner, -9.0, 0.0, 0.0];
            self.push(Shape { corners, ..self.shape(shown, theme.panel) });
            self.fill(Rect { height: 2.0, width: shown.width - 9.0, ..shown }, self.accent);
        }
        let mut inside = rect.inset(12.0, 0.0);
        inside.top += 2.0;
        if let Some(icon) = tab.icon {
            let accent = if is_current { self.accent } else { color };
            self.icon(inside.cut_left(14.0), icon, 14.0, accent);
            inside.cut_left(7.0);
        }
        let width = self.text_width(tab.text, Style::Body);
        self.text(inside.cut_left(width), tab.text, Style::Body, color);
        if tab.count > 0 {
            inside.cut_left(7.0);
            self.text(inside, &tab.count.to_string(), Style::Small, self.theme.bad);
        }
        if hovered {
            self.cursor = CursorIcon::Pointer;
        }
    }

    /// Text that can be clicked and changed. Returns the new text after Enter or
    /// a click elsewhere.
    pub fn text_field(&mut self, id: Id, rect: Rect, text: &str, hint: &str) -> Option<String> {
        let ends = self.input.key(Key::Enter);
        let typed = self.typed_text(id, rect, text, ends);
        match &typed {
            Some(typed) => self.draw_field(rect, typed, hint),
            None => self.draw_field_or_typing(id, rect, text, hint),
        }
        typed.filter(|new| new != text)
    }

    /// Starts typing in a field after a click, and returns what was typed once that is
    /// over.
    pub(crate) fn typed_text(
        &mut self,
        id: Id,
        rect: Rect,
        text: &str,
        ends: bool,
    ) -> Option<String> {
        let before = self.next_field(id, text);
        if self.finished.as_ref().is_some_and(|typing| typing.id == id) {
            return self.finished.take().map(|typing| typing.edit.text().to_owned());
        }
        if self.clicks(rect) && !self.is_typing_in(id) {
            self.type_in(id, text);
        } else if self.is_typing_in(id) {
            let left = self.clicked_elsewhere(rect);
            let tab = self.take_tab();
            if self.input.escape {
                self.typing = None;
            } else if left || tab || ends {
                let typing = self.typing.take()?;
                if tab {
                    self.type_in_neighbor(before);
                }
                return Some(typing.edit.text().to_owned());
            }
        }
        None
    }

    /// A field that reports every letter, such as for searching. Returns whether
    /// `text` changed.
    pub fn live_field(&mut self, id: Id, rect: Rect, text: &mut String, hint: &str) -> bool {
        let before = self.next_field(id, text);
        if self.clicks(rect) && !self.is_typing_in(id) {
            self.type_in(id, text);
        } else if self.is_typing_in(id) && self.clicked_elsewhere(rect) {
            self.typing = None;
        } else if self.is_typing_in(id) && self.take_tab() {
            self.type_in_neighbor(before);
        }
        self.draw_field_or_typing(id, rect, text, hint);
        let typed = self.typing.as_ref().filter(|typing| typing.id == id);
        match typed {
            Some(typing) if typing.edit.text() != text => {
                typing.edit.text().clone_into(text);
                true
            }
            _ => false,
        }
    }

    /// Every field calls this first. Returns the one before it.
    fn next_field(&mut self, id: Id, text: &str) -> Option<(Id, String)> {
        if std::mem::take(&mut self.goes_on) {
            self.type_in(id, text);
        }
        self.last_field.replace((id, text.to_owned()))
    }

    /// Whether Tab was pressed. Menus have one field at most, so it does nothing there.
    fn take_tab(&mut self) -> bool {
        let is_pressed = self.input.key(Key::Tab) && !self.has_menu();
        if is_pressed {
            self.input.keys.retain(|key| *key != Key::Tab);
        }
        is_pressed
    }

    /// Goes on in the next field, or in the one `before` while Shift is held.
    fn type_in_neighbor(&mut self, before: Option<(Id, String)>) {
        if !self.input.shift {
            self.goes_on = true;
        } else if let Some((id, text)) = before {
            self.type_in(id, &text);
        }
    }

    /// Whether a click ends typing in the field at `rect`. The click that started
    /// it, for example on a button, does not.
    fn clicked_elsewhere(&self, rect: Rect) -> bool {
        let is_new = self.typing.as_ref().is_some_and(|typing| typing.drawn);
        self.input.clicked && !is_new && !self.hovers(rect)
    }

    pub fn is_typing_in(&self, id: Id) -> bool {
        self.typing.as_ref().is_some_and(|typing| typing.id == id)
    }

    pub(crate) fn draw_field(&mut self, rect: Rect, text: &str, hint: &str) {
        self.round(rect, self.theme.field);
        let (text, color) =
            if text.is_empty() { (hint, self.theme.faint) } else { (text, self.theme.text) };
        self.text(rect.inset(8.0, 0.0), text, Style::Body, color);
    }

    fn draw_field_or_typing(&mut self, id: Id, rect: Rect, text: &str, hint: &str) {
        if self.hovers(rect) {
            self.cursor = CursorIcon::Text;
        }
        if !self.is_typing_in(id) {
            return self.draw_field(rect, text, hint);
        }
        let Some(mut typing) = self.typing.take() else { return };
        self.edit_text(&mut typing.edit);
        let is_empty = typing.edit.text().is_empty();
        self.draw_field(rect, "", if is_empty { hint } else { "" });
        self.push(
            self.shape(rect, Color::CLEAR).rounded(self.theme.corner).bordered(1.5, self.accent),
        );
        let inside = rect.inset(8.0, 0.0);
        let line = self.lay_out(typing.edit.text(), Style::Body);
        let place = |ui: &Ui, byte| line.position_of(byte) / ui.scale;
        // Keep the cursor visible in text that is wider than the field.
        let shift = (place(self, typing.edit.cursor()) - inside.width).max(0.0);
        let start = inside.left - shift;
        self.clipped(rect.inset(4.0, 0.0), |ui| {
            let selection = typing.edit.selection();
            let (from, to) = (place(ui, selection.start), place(ui, selection.end));
            let marked = Rect { left: start + from, width: to - from, ..rect.inset(0.0, 4.0) };
            ui.fill(marked, ui.accent.opacity(0.35));
            ui.draw_line(&line, start, rect.center()[1], Style::Body, ui.theme.text);
            let cursor = start + place(ui, typing.edit.cursor());
            ui.fill(Rect { left: cursor - 0.75, width: 1.5, ..rect.inset(0.0, 5.0) }, ui.accent);
        });

        let drag = Id::new("select text").with(id);
        if self.drags(drag, rect) {
            let distance = (self.input.mouse[0] - start) * self.scale;
            let place = line.byte_at(typing.edit.text(), distance);
            if self.input.double_clicked {
                typing.edit.select_word(place);
            } else if self.input.clicked {
                // The click that started typing keeps everything selected.
                if !typing.drawn {
                    typing.edit.move_to(place, self.input.shift);
                }
            } else if self.drag_distance()[0].abs() > 2.0 {
                typing.edit.move_to(place, true);
            }
        }
        self.typing = Some(Typing { id, drawn: true, ..typing });
    }

    /// Applies what the user typed to a text with one line.
    fn edit_text(&mut self, edit: &mut TextEdit) {
        self.edit_shortcuts(edit);
        for key in self.input.keys.clone() {
            edit.press(key, self.input.shift, self.input.command);
        }
        if !self.input.text.is_empty() {
            edit.insert(&self.input.text);
        }
    }

    /// Select all, copy, cut, paste, undo and redo.
    pub fn edit_shortcuts(&mut self, edit: &mut TextEdit) {
        if !self.input.command {
            return;
        }
        for letter in self.input.letters.clone() {
            match letter {
                'a' => edit.select_all(),
                'c' | 'x' if !edit.selected().is_empty() => {
                    self.copy(edit.selected());
                    if letter == 'x' {
                        edit.insert("");
                    }
                }
                'v' => {
                    let text = self.paste();
                    edit.insert(&text);
                }
                'z' if !self.input.shift => _ = edit.undo(),
                'z' | 'y' => _ = edit.redo(),
                _ => {}
            }
        }
    }

    /// Like [`Ui::text_field`], but dragging sideways changes the number.
    pub fn number_field(&mut self, id: Id, rect: Rect, number: NumberField) -> Option<NumberEdit> {
        let finished = self.finished.as_ref().is_some_and(|typing| typing.id == id);
        if self.is_typing_in(id) || finished || self.goes_on {
            return self.text_field(id, rect, number.text, "").map(NumberEdit::Typed);
        }
        self.next_field(id, number.text);
        let hovered = self.hovers(rect);
        let glow = self.fade(id, hovered || self.is_dragging(id));
        if hovered || self.is_dragging(id) {
            self.cursor = CursorIcon::EwResize;
        }
        let theme = &self.theme;
        let (corner, border) = (theme.corner, theme.raised_hover.opacity(glow));
        self.push(self.shape(rect, theme.field).rounded(corner).bordered(1.0, border));
        if let Some(part) = number.part {
            let filled = Rect { width: rect.width * part.clamp(0.0, 1.0), ..rect };
            let (fill, edge) = (self.accent.opacity(0.17 + 0.08 * glow), filled.right() - 2.0);
            self.push(self.shape(filled, fill).rounded(corner));
            self.fill(Rect { left: edge.max(rect.left), width: 2.0, ..filled }, self.accent);
        }
        let mut inside = rect.inset(8.0, 0.0);
        if let Some((name, color)) = number.name {
            let width = self.text_width(name, Style::Small) + 7.0;
            self.text(inside.cut_left(width), name, Style::Small, color);
        }
        let unit = inside.cut_right(self.text_width(number.unit, Style::Small));
        self.text(unit, number.unit, Style::Small, self.theme.faint);
        self.text(inside, number.text, Style::Body, self.theme.text);
        if self.text_width(number.text, Style::Body) > inside.width {
            self.tip(rect, number.text);
        }

        if !self.drags(id, rect) {
            return None;
        }
        let distance = self.drag_distance()[0];
        let steps = (distance / POINTS_PER_STEP) as i32;
        let drag = self.drag.as_mut()?;
        let change = steps - std::mem::replace(&mut drag.steps, steps);
        let moved = distance.abs() >= POINTS_PER_STEP / 2.0;
        if !self.input.held && !moved {
            self.type_in(id, number.text);
            return None;
        }
        match number.part {
            Some(_) if moved => {
                let part = (self.input.mouse[0] - rect.left) / rect.width;
                Some(NumberEdit::Part(part.clamp(0.0, 1.0)))
            }
            None if change != 0 => Some(NumberEdit::Steps(change)),
            _ => None,
        }
    }

    /// Returns whether it was switched.
    pub fn switch(&mut self, id: Id, rect: Rect, on: bool) -> bool {
        let track = Rect::new(rect.left, rect.center()[1] - 9.0, 32.0, 18.0);
        let part = self.fade(id, on);
        let theme = &self.theme;
        let fill = theme.raised_hover.mix(self.accent, part);
        let knob = theme.muted.mix(Theme::text_on(self.accent), part);
        self.push(self.shape(track, fill).rounded(9.0));
        let center = Rect::new(track.left + 3.0 + 14.0 * part, track.top + 3.0, 12.0, 12.0);
        self.push(self.shape(center, knob).rounded(6.0));
        if self.hovers(track) {
            self.cursor = CursorIcon::Pointer;
        }
        self.clicks(track)
    }

    /// A knob on a line. `value` goes from 0 to 1. Returns the new one while the user
    /// drags it, or after a click.
    pub fn slider(&mut self, id: Id, rect: Rect, value: f32) -> Option<f32> {
        const KNOB: f32 = 12.0;
        let line = rect.middle(rect.width - KNOB, 4.0);
        let is_dragging = self.drags(id, rect);
        let new = ((self.input.mouse[0] - line.left) / line.width).clamp(0.0, 1.0);
        let shown = if is_dragging { new } else { value.clamp(0.0, 1.0) };
        let is_near = self.hovers(rect) || is_dragging;
        if is_near {
            self.cursor = CursorIcon::Pointer;
        }
        let glow = self.fade(id, is_near);
        let filled = Rect { width: line.width * shown, ..line };
        self.push(self.shape(line, self.theme.raised_hover).rounded(2.0));
        self.push(self.shape(filled, self.accent).rounded(2.0));
        let knob =
            Rect::new(filled.right() - KNOB / 2.0, rect.center()[1] - KNOB / 2.0, KNOB, KNOB);
        let color = self.theme.muted.mix(self.theme.text, glow);
        self.push(self.shape(knob, color).rounded(KNOB / 2.0));
        (is_dragging && new != value).then_some(new)
    }

    /// A color that can be typed or picked. Returns the new one. Typed text that
    /// is not six digits comes back as it is, without a `#`, so that it can be
    /// refused with a message, or read in another way.
    ///
    /// Without a `color`, such as for things that differ, the field is empty and shows
    /// `hint`.
    pub fn color_field(
        &mut self,
        id: Id,
        rect: Rect,
        color: Option<Color>,
        hint: &str,
    ) -> Option<Result<Color, String>> {
        let text = color.map_or(String::new(), |color| format!("{:06x}", color.to_hex()));
        let mut field = rect;
        let swatch = field.cut_left(rect.height);
        field.cut_left(4.0);
        let typed = self.text_field(id, field, &text, hint);
        let (corner, line) = (self.theme.corner, self.theme.raised_hover);
        let shown = color.unwrap_or(self.theme.field);
        self.push(self.shape(swatch, shown).rounded(corner).bordered(1.0, line));
        let menu = id.with("picker");
        if self.hovers(swatch) {
            self.cursor = CursorIcon::Pointer;
        }
        if self.clicks(swatch) {
            self.open(menu);
        }
        let picked = self.menu_area(menu, rect, [232.0, 196.0], |ui, area| {
            let start = color.unwrap_or(Color::hex(0xff_ff_ff));
            ui.color_picker(menu, area.inset(10.0, 10.0), start)
        });
        let digits = typed.as_deref().map(|text| text.trim().trim_start_matches('#'));
        let typed = digits.map(|digits| {
            let number = u32::from_str_radix(digits, 16).ok().filter(|_| digits.len() == 6);
            number.map(Color::hex).ok_or_else(|| digits.to_owned())
        });
        picked.flatten().map(Ok).or(typed)
    }

    fn color_picker(&mut self, id: Id, mut area: Rect, color: Color) -> Option<Color> {
        // In the picker of [`Ui::color_field`], a cell is 4 points wide and high, and
        // a hue is 2 points wide.
        const COLUMNS: usize = 53;
        const ROWS: usize = 37;
        const HUES: usize = 106;
        let [mut hue, strength, value] = to_hsv(color);
        // Grey has no hue, so the last one picked is remembered.
        let last_hue = self.numbers.entry(id).or_insert(hue);
        if strength > 0.02 && value > 0.02 {
            *last_hue = hue;
        }
        hue = *last_hue;
        let mut hues = area.cut_bottom(18.0);
        area.cut_bottom(10.0);
        let bar = hues;
        let width = bar.width / HUES as f32;
        for step in 0..HUES {
            let rect = hues.cut_left(width);
            let color = from_hsv([(step as f32 + 0.5) / HUES as f32, 0.85, 0.95]);
            self.fill(Rect { width: rect.width + 0.5, ..rect }, color);
        }
        let cell = [area.width / COLUMNS as f32, area.height / ROWS as f32];
        for index in 0..COLUMNS * ROWS {
            let (column, row) = ((index % COLUMNS) as f32, (index / COLUMNS) as f32);
            let color =
                from_hsv([hue, (column + 0.5) / COLUMNS as f32, 1.0 - (row + 0.5) / ROWS as f32]);
            let (left, top) = (area.left + column * cell[0], area.top + row * cell[1]);
            self.fill(Rect::new(left, top, cell[0] + 0.5, cell[1] + 0.5), color);
        }
        let white = Color::hex(0xffffff);
        let point = [area.left + strength * area.width, area.top + (1.0 - value) * area.height];
        let ring = Rect::new(point[0] - 6.0, point[1] - 6.0, 12.0, 12.0);
        self.push(self.shape(ring, Color::CLEAR).rounded(6.0).bordered(2.0, white));
        let mark = Rect::new(bar.left + hue * bar.width - 2.0, bar.top - 2.0, 4.0, 22.0);
        self.push(self.shape(mark, white).rounded(2.0).bordered(1.0, Color::hex(0)));

        let mouse = self.input.mouse;
        let part = |rect: Rect| {
            let x = (mouse[0] - rect.left) / rect.width;
            let y = (mouse[1] - rect.top) / rect.height;
            [x, y].map(|part| part.clamp(0.0, 1.0))
        };
        if self.drags(id.with("hue"), bar) {
            let hue = part(bar)[0].min(0.999);
            self.numbers.insert(id, hue);
            return Some(from_hsv([hue, strength, value]));
        }
        if self.drags(id.with("shade"), area) {
            let [strength, dark] = part(area);
            return Some(from_hsv([hue, strength, 1.0 - dark]));
        }
        None
    }

    /// Draws `draw` in an area that can be scrolled. `draw` gets the place of the
    /// content, which has no end, and returns how much of it was used.
    pub fn scroll(&mut self, id: Id, area: Rect, draw: impl FnOnce(&mut Ui, Rect) -> f32) {
        let hovered = self.hovers(area);
        let mut offset = self.numbers.get(&id).copied().unwrap_or(0.0);
        if hovered {
            offset -= self.input.scrolled * ROW * 2.5;
        }
        // The height is not known yet, so use the one of the last frame.
        let known = id.with("height");
        let last_height = self.numbers.get(&known).copied().unwrap_or(f32::MAX);
        let hidden = (last_height - area.height).max(0.0);
        offset = offset.clamp(0.0, hidden);
        // It lies on top of the content, so it is asked before that.
        let bar = id.with("bar");
        if last_height < f32::MAX && hidden > 0.5 {
            let handle = scroll_handle(area, last_height, offset);
            let start = id.with("start");
            if self.clicks(handle) {
                self.numbers.insert(start, offset);
            }
            if self.drags(bar, handle) {
                let start = self.numbers.get(&start).copied().unwrap_or(0.0);
                let moved = self.drag_distance()[1] / (area.height - handle.height);
                offset = (start + moved * hidden).clamp(0.0, hidden);
            }
        }
        let content = Rect { top: (area.top - offset).round(), height: f32::MAX, ..area };
        let height = self.clipped(area, |ui| draw(ui, content));
        self.numbers.insert(known, height);

        if height - area.height > 0.5 {
            let handle = scroll_handle(area, height, offset);
            let is_near = hovered || self.is_dragging(bar);
            let glow = self.fade(bar, is_near);
            let color = self.theme.raised_hover.opacity(0.35 + 0.65 * glow);
            self.push(self.shape(handle.inset(1.5, 2.0), color).rounded(2.0));
        }
        self.numbers.insert(id, offset);
    }

    /// How far the content of [`Ui::scroll`] is moved up.
    pub fn scrolled(&self, id: Id) -> f32 {
        self.numbers.get(&id).copied().unwrap_or(0.0).round()
    }

    /// How tall the content of [`Ui::scroll`] was, the last time it was drawn.
    pub fn scrolled_height(&self, id: Id) -> f32 {
        self.numbers.get(&id.with("height")).copied().unwrap_or(0.0)
    }

    /// Scrolls an area so that a part of its content can be seen. `top` and
    /// `height` are measured from the start of the content.
    pub fn scroll_to(&mut self, id: Id, area_height: f32, top: f32, height: f32) {
        let offset = self.numbers.entry(id).or_insert(0.0);
        *offset = offset.min(top).max(top + height - area_height).max(0.0);
        // The content may have grown, so the old height must not hold it back.
        self.numbers.insert(id.with("height"), f32::MAX);
    }

    /// A border between two panels that can be dragged to change `size`.
    /// `direction` is 1 if dragging right or down makes it larger, else -1.
    pub fn splitter(
        &mut self,
        id: Id,
        rect: Rect,
        is_vertical: bool,
        direction: f32,
        size: &mut f32,
        limits: [f32; 2],
    ) {
        // Easier to hit than the thin line.
        let grip = if is_vertical { rect.inset(-3.0, 0.0) } else { rect.inset(0.0, -3.0) };
        let hovered = self.hovers(grip);
        let start = id.with("start");
        if self.clicks(grip) {
            self.numbers.insert(start, *size);
        }
        let dragging = self.drags(id, grip);
        if dragging {
            let start = self.numbers.get(&start).copied().unwrap_or(*size);
            let moved = self.drag_distance()[usize::from(!is_vertical)] * direction;
            *size = (start + moved).round();
        }
        *size = size.clamp(limits[0], limits[1].max(limits[0]));
        let glow = self.fade(id, hovered || dragging);
        if hovered || dragging {
            self.cursor = if is_vertical { CursorIcon::ColResize } else { CursorIcon::RowResize };
        }
        let line =
            if is_vertical { rect.middle(2.0, rect.height) } else { rect.middle(rect.width, 2.0) };
        self.fill(line, self.accent.opacity(glow));
    }

    /// Runs `draw` in a floating box next to `anchor`, if the menu `id` is open.
    /// A click elsewhere or Escape closes it.
    pub fn menu_area<T>(
        &mut self,
        id: Id,
        anchor: Rect,
        size: [f32; 2],
        draw: impl FnOnce(&mut Ui, Rect) -> T,
    ) -> Option<T> {
        if !self.is_open(id) {
            return None;
        }
        let [window_width, window_height] = self.window_size();
        let [width, height] = [size[0], size[1].min(window_height - 12.0)];
        let left = anchor.left.min(window_width - width - 6.0).max(6.0);
        let below = anchor.bottom() + 4.0;
        let above = anchor.top - 4.0 - height;
        let top = if below + height <= window_height - 6.0 {
            below
        } else if above >= 6.0 {
            above
        } else {
            window_height - height - 6.0
        };
        let area = Rect::new(left, top.round(), width, height);
        if self.leaves_menu {
            self.close();
            return None;
        }
        self.open_drawn = true;
        self.open_area = area;
        Some(self.over(area, |ui| {
            ui.floating_box(area);
            draw(ui, area)
        }))
    }

    /// The background of a menu or a toolbar that floats over other things.
    pub fn floating_box(&mut self, area: Rect) {
        let corner = self.theme.corner + 2.0;
        self.shadow(area, corner);
        let (fill, line) = (self.theme.panel, self.theme.raised_hover);
        self.push(self.shape(area, fill).rounded(corner).bordered(1.0, line));
    }

    /// Shows a list of entries if the menu `id` is open. Returns the one that was
    /// chosen.
    pub fn menu(&mut self, id: Id, anchor: Rect, entries: &[Entry]) -> Option<usize> {
        if !self.is_open(id) {
            return None;
        }
        let mut width: f32 = 180.0;
        for entry in entries {
            let text = self.text_width(&entry.text, Style::Body);
            let hint = self.text_width(&entry.hint, Style::Small);
            width = width.max(text + hint + 78.0);
        }
        let separators = entries.iter().filter(|entry| entry.separate).count() as f32;
        let height = entries.len() as f32 * ROW + separators * 9.0;
        // A long menu scrolls, and stays where there is more space, so that it does
        // not cover what it belongs to.
        let below = self.window_size()[1] - anchor.bottom();
        let space = (below.max(anchor.top) - 10.0).max(200.0);
        let size = [width, (height + 10.0).min(space)];
        let is_new = self.open_drawn;
        let chosen = self.menu_area(id, anchor, size, |ui, area| {
            let mut chosen = None;
            ui.scroll(id.with("entries"), area.inset(0.0, 5.0), |ui, content| {
                let mut rows = Rect { height, ..content.inset(5.0, 0.0) };
                for (index, entry) in entries.iter().enumerate() {
                    if entry.separate {
                        let gap = rows.cut_top(9.0);
                        ui.fill(gap.middle(gap.width, 1.0), ui.theme.raised_hover);
                    }
                    let row = rows.cut_top(ROW);
                    // The click that opened the menu does not choose anything.
                    if ui.entry(row, entry, false) && !entry.disabled && !is_new {
                        chosen = Some(index);
                    }
                }
                height
            });
            chosen
        })??;
        self.close();
        Some(chosen)
    }

    /// One line of a menu. Returns whether it was clicked.
    pub fn entry(&mut self, row: Rect, entry: &Entry, marked: bool) -> bool {
        let hovered = self.hovers(row) && !entry.disabled;
        if marked {
            self.round(row, self.accent.opacity(0.22));
        } else if hovered {
            self.round(row, self.theme.raised);
        }
        let theme = &self.theme;
        let (color, muted) =
            if entry.disabled { (theme.faint, theme.faint) } else { (theme.text, theme.muted) };
        let mut inside = row.inset(8.0, 0.0);
        let icon_area = inside.cut_left(16.0);
        if let Some(icon) = entry.icon {
            self.icon(icon_area, icon, 15.0, muted);
        }
        inside.cut_left(8.0);
        let hint = inside.cut_right(self.text_width(&entry.hint, Style::Small));
        self.text(hint, &entry.hint, Style::Small, self.theme.faint);
        self.text(inside, &entry.text, Style::Body, color);
        if hovered {
            self.cursor = CursorIcon::Pointer;
        }
        self.clicks(row)
    }
}

/// The part of a scrollbar that shows how much of the content can be seen.
fn scroll_handle(area: Rect, height: f32, offset: f32) -> Rect {
    let length = (area.height * area.height / height).max(24.0);
    let place = (offset / (height - area.height)).min(1.0);
    let top = area.top + (area.height - length) * place;
    Rect::new(area.right() - SCROLLBAR, top, SCROLLBAR, length)
}

/// Hue, strength and value, each from 0 to 1.
fn to_hsv(color: Color) -> [f32; 3] {
    let [r, g, b] = [color.0[0], color.0[1], color.0[2]].map(|part| f32::from(part) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let range = most - least;
    if range == 0.0 {
        return [0.0, 0.0, most];
    }
    let hue = if most == r {
        ((g - b) / range).rem_euclid(6.0)
    } else if most == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    [hue / 6.0, range / most, most]
}

fn from_hsv([hue, strength, value]: [f32; 3]) -> Color {
    let part = |offset: f32| {
        let place = (offset + hue * 6.0).rem_euclid(6.0);
        let ramp = place.min(4.0 - place).clamp(0.0, 1.0);
        ((value - value * strength * ramp) * 255.0).round() as u8
    };
    Color([part(5.0), part(3.0), part(1.0), 255])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Input;
    use lindworm_app::Screen;
    use std::time::Duration;

    const FIELD: Rect = Rect::new(0.0, 0.0, 100.0, 20.0);
    const OTHER: Rect = Rect::new(0.0, 30.0, 100.0, 20.0);

    struct Bench(Ui);

    impl Bench {
        fn new() -> Bench {
            Bench(Ui::new(Theme::default()))
        }

        fn frame<T>(&mut self, input: Input, draw: impl FnOnce(&mut Ui) -> T) -> T {
            let screen = Screen { size: [400.0, 300.0], scale: 1.0 };
            self.0.begin_with(input, screen, Duration::from_millis(16));
            let result = draw(&mut self.0);
            self.0.end();
            result
        }

        /// Draws two fields, `a` above `b`, and returns what became of them.
        fn fields(&mut self, input: Input) -> [Option<String>; 2] {
            self.frame(input, |ui| {
                [("a", FIELD), ("b", OTHER)]
                    .map(|(name, rect)| ui.text_field(Id::new(name), rect, "old", ""))
            })
        }

        fn number(&mut self, input: Input) -> Option<NumberEdit> {
            let look = NumberField { text: "5", ..NumberField::default() };
            self.frame(input, |ui| ui.number_field(Id::new("n"), FIELD, look))
        }
    }

    fn click(rect: Rect) -> Input {
        Input { mouse: rect.center(), clicked: true, held: true, ..Input::default() }
    }

    fn typing(text: &str) -> Input {
        Input { mouse: [300.0, 200.0], text: text.to_owned(), ..Input::default() }
    }

    fn press(key: Key) -> Input {
        Input { keys: vec![key], ..typing("") }
    }

    #[test]
    fn every_entry_of_a_long_menu_can_be_reached() {
        let mut bench = Bench::new();
        let entries: Vec<Entry> =
            (0..40).map(|number| Entry { text: number.to_string(), ..Entry::default() }).collect();
        let id = Id::new("menu");
        // In the middle, so that the menu has to cover it.
        let anchor = Rect::new(20.0, 140.0, 100.0, 24.0);
        let opened = bench.frame(click(anchor), |ui| {
            ui.open(id);
            ui.menu(id, anchor, &entries)
        });
        assert_eq!(opened, None, "the same click does not choose anything");
        let mouse = [40.0, 280.0];
        for _ in 0..2 {
            let input = Input { mouse, scrolled: -50.0, ..Input::default() };
            assert_eq!(bench.frame(input, |ui| ui.menu(id, anchor, &entries)), None);
        }
        let input = Input { mouse, clicked: true, ..Input::default() };
        assert_eq!(bench.frame(input, |ui| ui.menu(id, anchor, &entries)), Some(39));
        assert!(!bench.0.is_open(id));
    }

    #[test]
    fn typing_replaces_the_text_and_enter_ends_it() {
        let mut bench = Bench::new();
        assert_eq!(bench.fields(click(FIELD)), [None, None]);
        assert!(bench.0.is_typing());
        assert_eq!(bench.fields(typing("ne")), [None, None]);
        assert_eq!(bench.fields(typing("wx")), [None, None]);
        assert_eq!(bench.fields(press(Key::Backspace)), [None, None]);
        assert_eq!(bench.fields(press(Key::Enter)), [Some("new".to_owned()), None]);
        assert!(!bench.0.is_typing());
    }

    #[test]
    fn escape_keeps_the_old_text() {
        let mut bench = Bench::new();
        bench.fields(click(FIELD));
        bench.fields(typing("new"));
        assert_eq!(bench.fields(Input { escape: true, ..typing("") }), [None, None]);
        assert!(!bench.0.is_typing());
    }

    #[test]
    fn clicking_another_field_keeps_what_was_typed() {
        let new = Some("new".to_owned());
        for (from, to, expected) in
            [(FIELD, OTHER, [new.clone(), None]), (OTHER, FIELD, [None, new.clone()])]
        {
            let mut bench = Bench::new();
            bench.fields(click(from));
            bench.fields(typing("new"));
            assert_eq!(bench.fields(click(to)), expected);
            assert!(bench.0.is_typing());
        }
    }

    #[test]
    fn tab_goes_to_the_next_field_and_back() {
        let mut bench = Bench::new();
        bench.fields(click(FIELD));
        bench.fields(typing("new"));
        assert_eq!(bench.fields(press(Key::Tab)), [Some("new".to_owned()), None]);
        assert!(bench.0.is_typing_in(Id::new("b")));
        bench.fields(typing("other"));
        let back = Input { shift: true, ..press(Key::Tab) };
        assert_eq!(bench.fields(back), [None, Some("other".to_owned())]);
        assert!(bench.0.is_typing_in(Id::new("a")));
        bench.fields(press(Key::Tab));
        bench.fields(press(Key::Tab));
        assert!(!bench.0.is_typing(), "there is no third field");
    }

    #[test]
    fn a_button_can_start_typing_in_a_field() {
        let mut bench = Bench::new();
        let mut text = String::new();
        let mut draw = |bench: &mut Bench, input| {
            bench.frame(input, |ui| {
                if ui.clicks(OTHER) {
                    ui.type_in(Id::new("a"), "");
                }
                ui.live_field(Id::new("a"), FIELD, &mut text, "");
            });
        };
        draw(&mut bench, click(OTHER));
        assert!(bench.0.is_typing());
        draw(&mut bench, typing("x"));
        draw(&mut bench, click(Rect::new(300.0, 200.0, 10.0, 10.0)));
        assert!(!bench.0.is_typing(), "a later click elsewhere ends it");
        assert_eq!(text, "x");
    }

    #[test]
    fn a_field_that_disappears_stops_typing() {
        let mut bench = Bench::new();
        bench.fields(click(FIELD));
        bench.frame(typing("x"), |_| {});
        assert!(!bench.0.is_typing());
    }

    #[test]
    fn numbers_change_by_dragging_and_can_be_typed_after_a_click() {
        let mut bench = Bench::new();
        let held = |x: f32| Input { held: true, mouse: [x, 10.0], ..Input::default() };
        let released = |x: f32| Input { held: false, ..held(x) };
        assert_eq!(bench.number(click(FIELD)), None);
        assert_eq!(bench.number(held(50.0 + 2.5 * POINTS_PER_STEP)), Some(NumberEdit::Steps(2)));
        assert_eq!(bench.number(held(50.0 - POINTS_PER_STEP)), Some(NumberEdit::Steps(-3)));
        assert_eq!(bench.number(released(50.0 - POINTS_PER_STEP)), None);
        assert!(!bench.0.is_typing());

        assert_eq!(bench.number(click(FIELD)), None);
        assert_eq!(bench.number(released(50.0)), None);
        assert_eq!(bench.number(typing("7")), None);
        assert_eq!(bench.number(press(Key::Enter)), Some(NumberEdit::Typed("7".to_owned())));
    }

    #[test]
    fn a_menu_covers_what_is_below_it() {
        let mut bench = Bench::new();
        let menu = Id::new("menu");
        let entries = [Entry { text: "First".to_owned(), ..Entry::default() }];
        let draw = |ui: &mut Ui| {
            let below = ui.button(Rect::new(0.0, 20.0, 200.0, 60.0), Button::Raised, None, "Below");
            (below, ui.menu(menu, FIELD, &entries))
        };
        bench.0.open(menu);
        assert_eq!(bench.frame(typing(""), draw), (false, None));
        let on_entry = Rect::new(0.0, 24.0, 100.0, 36.0);
        assert_eq!(bench.frame(click(on_entry), draw), (false, Some(0)));
        assert!(!bench.0.is_open(menu));

        bench.0.open(menu);
        bench.frame(typing(""), draw);
        bench.frame(click(Rect::new(300.0, 200.0, 10.0, 10.0)), draw);
        assert!(!bench.0.is_open(menu), "a click elsewhere closes it");
    }

    /// A window over everything, with a menu whose place other controls have too.
    #[test]
    fn a_menu_of_a_window_covers_what_the_window_draws_after_it() {
        let mut bench = Bench::new();
        let menu = Id::new("menu");
        let entries = [Entry { text: "First".to_owned(), ..Entry::default() }];
        let draw = |ui: &mut Ui| {
            ui.over(Rect::new(0.0, 0.0, 800.0, 600.0), |ui| {
                let chosen = ui.menu(menu, FIELD, &entries);
                let place = Rect::new(0.0, 20.0, 200.0, 60.0);
                (ui.button(place, Button::Raised, None, "Below"), chosen)
            })
        };
        bench.0.open(menu);
        assert_eq!(bench.frame(typing(""), draw), (false, None));
        let on_entry = Rect::new(0.0, 24.0, 100.0, 36.0);
        assert_eq!(bench.frame(click(on_entry), draw), (false, Some(0)));
        // Without the menu, the button is free.
        bench.frame(typing(""), draw);
        assert_eq!(bench.frame(click(on_entry), draw), (true, None));
    }

    #[test]
    fn leaving_a_menu_does_nothing_else() {
        let mut bench = Bench::new();
        let menu = Id::new("menu");
        let entries = [Entry { text: "First".to_owned(), ..Entry::default() }];
        let draw = |ui: &mut Ui| {
            let opened = ui.button(FIELD, Button::Raised, None, "Open");
            if opened {
                ui.open(menu);
            }
            let other = ui.button(Rect::new(300.0, 0.0, 60.0, 20.0), Button::Raised, None, "Other");
            ui.menu(menu, FIELD, &entries);
            (opened, other, ui.input.escape)
        };
        let on_other = || click(Rect::new(300.0, 0.0, 60.0, 20.0));
        let escape = || Input { escape: true, ..typing("") };
        for leave in [click(FIELD), on_other(), escape()] {
            assert_eq!(bench.frame(click(FIELD), draw), (true, false, false));
            assert!(bench.0.is_open(menu));
            assert_eq!(bench.frame(leave, draw), (false, false, false));
            assert!(!bench.0.is_open(menu));
        }
        assert_eq!(bench.frame(on_other(), draw), (false, true, false), "no menu is open now");
        assert_eq!(bench.frame(escape(), draw), (false, false, true));
    }

    #[test]
    fn a_scrollbar_is_above_the_rows() {
        let mut bench = Bench::new();
        let id = Id::new("list");
        let area = Rect::new(0.0, 0.0, 100.0, 100.0);
        let mut chosen = 0;
        let mut draw = |ui: &mut Ui| {
            ui.scroll(id, area, |ui, content| {
                let row = Rect { height: 1000.0, ..content };
                chosen += u32::from(ui.drags(Id::new("row"), row));
                row.height
            });
        };
        bench.frame(typing(""), &mut draw);
        let on_bar =
            |y: f32, clicked| Input { mouse: [97.0, y], clicked, held: true, ..typing("") };
        bench.frame(on_bar(5.0, true), &mut draw);
        bench.frame(on_bar(43.0, false), &mut draw);
        assert_eq!(bench.0.scrolled(id), 450.0, "half way down");
        assert_eq!(chosen, 0);
    }

    #[test]
    fn a_list_that_scrolls_has_no_end() {
        let mut bench = Bench::new();
        let id = Id::new("list");
        let area = Rect::new(0.0, 0.0, 100.0, 100.0);
        let draw = |ui: &mut Ui| {
            ui.scroll(id, area, |_, mut content| {
                let top = content.top;
                (0..8).for_each(|_| assert_eq!(content.cut_top(40.0).height, 40.0));
                content.top - top
            });
        };
        bench.frame(typing(""), draw);
        assert_eq!(bench.0.scrolled_height(id), 320.0);
    }

    #[test]
    fn a_typed_color_that_does_not_fit_is_not_dropped() {
        let mut bench = Bench::new();
        let draw = |bench: &mut Bench, input| {
            let white = Color::hex(0xffffff);
            bench.frame(input, |ui| ui.color_field(Id::new("c"), FIELD, Some(white), ""))
        };
        for (typed, expected) in [("#102030", Ok(Color::hex(0x102030))), ("red", Err("red"))] {
            draw(&mut bench, click(Rect::new(50.0, 0.0, 10.0, 20.0)));
            draw(&mut bench, typing(typed));
            let answer = draw(&mut bench, press(Key::Enter));
            assert_eq!(answer, Some(expected.map_err(str::to_owned)));
        }
    }

    #[test]
    fn colors_survive_the_picker() {
        for rgb in [0xff8800, 0x5a9dff, 0x232323, 0x000000, 0xffffff, 0x12f03c] {
            let color = Color::hex(rgb);
            assert_eq!(from_hsv(to_hsv(color)), color);
        }
    }
}
