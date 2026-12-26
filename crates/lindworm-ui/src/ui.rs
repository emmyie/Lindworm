use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::time::Duration;

use lindworm_app::{Controls, CursorIcon, Layer, Screen};
use lindworm_draw::{Atlas, Canvas, Color, Shape, Spot};

use crate::fonts::Fonts;
use crate::{Icon, Input, Line, Rect, Style, TextEdit, Theme};

/// Two clicks within this time and distance are a double click.
const DOUBLE_CLICK_SECONDS: f32 = 0.35;
const DOUBLE_CLICK_DISTANCE: f32 = 4.0;
const TIP_SECONDS: f32 = 0.5;
/// How fast colors follow the mouse. Higher is faster.
const FADE_SPEED: f32 = 18.0;

/// Tells controls apart, from one frame to the next.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Id(u64);

impl Id {
    /// Anything that can be hashed makes an id, such as `("width", object)`.
    pub fn new(source: impl Hash) -> Id {
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        Id(hasher.finish())
    }

    pub fn with(self, source: impl Hash) -> Id {
        Id::new((self.0, source))
    }
}

/// The text field that the user is typing in.
pub(crate) struct Typing {
    pub id: Id,
    pub edit: TextEdit,
    /// Whether the field was drawn this frame.
    pub drawn: bool,
}

/// Something that follows the mouse until the button is released.
pub(crate) struct Drag {
    pub id: Id,
    pub from: [f32; 2],
    /// What was done so far, for controls that report steps.
    pub steps: i32,
}

/// Draws controls and tells what the user did with them.
pub struct Ui {
    pub theme: Theme,
    /// The color for what is active. Usually one of the theme's three accents.
    pub accent: Color,
    pub input: Input,
    /// What the mouse pointer should look like.
    pub cursor: CursorIcon,
    pub(crate) fonts: Fonts,
    /// Pixels per point.
    pub(crate) scale: f32,
    /// Width and height in points.
    size: [f32; 2],
    pub(crate) seconds: f32,
    since_click: f32,
    last_click: [f32; 2],

    layers: Vec<Layer>,
    shapes: Vec<Shape>,
    /// Shapes on top of everything else, such as menus, and shapes on top of those.
    top_shapes: Vec<Vec<Shape>>,
    /// How many times [`Ui::over`] is going on. What it draws at 2, such as the menu of a
    /// dialog, is above all that is drawn at 1.
    level: usize,
    clip: Rect,
    /// Where menus are this frame, with their levels, and where they were in the last one.
    /// Nothing below them reacts to the mouse.
    top_areas: Vec<(usize, Rect)>,
    covered: Vec<(usize, Rect)>,

    /// Whether something was typed in when this frame began.
    was_typing: bool,
    pub(crate) typing: Option<Typing>,
    /// A field that lost the user's attention before it could tell its text.
    pub(crate) finished: Option<Typing>,
    /// Typing goes on in the next field that is drawn, because of Tab.
    pub(crate) goes_on: bool,
    /// The field that was drawn last, and its text.
    pub(crate) last_field: Option<(Id, String)>,
    pub(crate) drag: Option<Drag>,
    pub(crate) open: Option<Id>,
    /// Whether the open menu was drawn this frame.
    pub(crate) open_drawn: bool,
    /// Where it was drawn.
    pub(crate) open_area: Rect,
    /// Whether the user wants to leave the open menu in this frame.
    pub(crate) leaves_menu: bool,
    /// What controls remember about themselves, such as how far a list is
    /// scrolled, which tab was shown, or where a drag began.
    pub(crate) numbers: HashMap<Id, f32>,
    fades: HashMap<Id, (f32, bool)>,
    tip: Option<(Id, f32)>,
    tip_text: Option<(Rect, String)>,
    tip_drawn: bool,
    clipboard: Clipboard,
}

impl Ui {
    pub fn new(theme: Theme) -> Ui {
        Ui {
            accent: theme.accent,
            theme,
            input: Input::default(),
            cursor: CursorIcon::Default,
            fonts: Fonts::new(),
            scale: 1.0,
            size: [0.0; 2],
            seconds: 0.0,
            since_click: f32::MAX,
            last_click: [0.0; 2],
            layers: Vec::new(),
            shapes: Vec::new(),
            top_shapes: Vec::new(),
            level: 0,
            clip: Rect::default(),
            top_areas: Vec::new(),
            covered: Vec::new(),
            was_typing: false,
            typing: None,
            finished: None,
            goes_on: false,
            last_field: None,
            drag: None,
            open: None,
            open_drawn: false,
            open_area: Rect::default(),
            leaves_menu: false,
            numbers: HashMap::new(),
            fades: HashMap::new(),
            tip: None,
            tip_text: None,
            tip_drawn: false,
            clipboard: Clipboard::default(),
        }
    }

    /// Starts a frame. Returns the whole window.
    pub fn begin(&mut self, controls: &Controls, screen: Screen, elapsed: Duration) -> Rect {
        let input = Input::new(controls, screen.scale);
        self.begin_with(input, screen, elapsed)
    }

    pub(crate) fn begin_with(&mut self, input: Input, screen: Screen, elapsed: Duration) -> Rect {
        self.input = input;
        self.scale = screen.scale;
        self.size = screen.size.map(|pixels| pixels.max(1.0) / screen.scale);
        self.seconds = elapsed.as_secs_f32().min(0.1);
        self.cursor = CursorIcon::Default;
        self.since_click += self.seconds;
        self.was_typing = self.is_typing();
        self.check_menu();
        if self.input.clicked {
            let [x, y] = [0, 1].map(|axis| self.input.mouse[axis] - self.last_click[axis]);
            self.input.double_clicked =
                self.since_click < DOUBLE_CLICK_SECONDS && x.hypot(y) < DOUBLE_CLICK_DISTANCE;
            self.since_click = if self.input.double_clicked { f32::MAX } else { 0.0 };
            self.last_click = self.input.mouse;
        }
        self.fonts.next_frame();
        self.last_field = None;
        let area = Rect::new(0.0, 0.0, self.size[0], self.size[1]);
        self.clip = area;
        // Still set if whoever drew the last frame stopped in the middle of it.
        self.level = 0;
        area
    }

    /// Escape or a click elsewhere closes the open menu, and does nothing else. A
    /// right click can open another one.
    fn check_menu(&mut self) {
        let is_outside = !self.open_area.contains(self.input.mouse);
        let is_click = self.input.clicked || self.input.right_clicked;
        self.leaves_menu = self.open.is_some()
            && self.drag.is_none()
            && (self.input.escape || is_click && is_outside);
        if self.leaves_menu {
            self.input.clicked = false;
            self.input.escape = false;
        }
    }

    /// Ends the frame, and returns what to draw.
    pub fn end(&mut self) -> Vec<Layer> {
        self.finished = None;
        self.goes_on = false;
        self.typing.take_if(|typing| !std::mem::take(&mut typing.drawn));
        if !std::mem::take(&mut self.open_drawn) {
            self.open = None;
        }
        if !std::mem::take(&mut self.tip_drawn) {
            self.tip = None;
        }
        // The release was seen by whoever wanted it.
        if !self.input.held {
            self.drag = None;
        }
        self.fades.retain(|_, (_, used)| std::mem::take(used));
        self.draw_tip();
        self.covered = std::mem::take(&mut self.top_areas);
        self.flush();
        for shapes in std::mem::take(&mut self.top_shapes) {
            let layer = self.layer(shapes);
            self.layers.push(layer);
        }
        std::mem::take(&mut self.layers)
    }

    /// The letters that the layers use.
    pub fn atlas(&mut self) -> &mut Atlas {
        &mut self.fonts.atlas
    }

    // Reacting to the mouse

    /// Whether the mouse points at `rect`, and nothing covers it. While something
    /// is dragged, it points at nothing.
    pub fn hovers(&self, rect: Rect) -> bool {
        let mouse = self.input.mouse;
        rect.overlap(self.clip).contains(mouse)
            && self.drag.is_none()
            && !self.covered.iter().any(|(level, area)| *level > self.level && area.contains(mouse))
    }

    pub fn clicks(&self, rect: Rect) -> bool {
        self.input.clicked && self.hovers(rect)
    }

    /// Starts following the mouse if `rect` was clicked. Returns whether this
    /// control follows the mouse now, up to and including the release.
    pub fn drags(&mut self, id: Id, rect: Rect) -> bool {
        if self.clicks(rect) {
            self.drag = Some(Drag { id, from: self.input.mouse, steps: 0 });
        }
        self.is_dragging(id)
    }

    /// Whether this control follows the mouse, without starting to.
    pub fn is_dragging(&self, id: Id) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.id == id)
    }

    pub fn is_dragging_anything(&self) -> bool {
        self.drag.is_some()
    }

    /// How far the mouse is from where the drag began.
    pub fn drag_distance(&self) -> [f32; 2] {
        let from = self.drag.as_ref().map_or(self.input.mouse, |drag| drag.from);
        [0, 1].map(|axis| self.input.mouse[axis] - from[axis])
    }

    /// Whether letters go to a text field, and are not shortcuts. This lasts until
    /// a field that was told to finish has handed over its text, so that nobody
    /// starts the same field anew before that.
    pub fn is_typing(&self) -> bool {
        self.typing.is_some() || self.finished.is_some()
    }

    /// Whether the keys of this frame belong to a text field, even if one of them
    /// ended the typing.
    pub fn was_typing(&self) -> bool {
        self.was_typing || self.is_typing()
    }

    /// Ends typing as if Enter was pressed. Call it before drawing the fields.
    pub fn finish_typing(&mut self) {
        // It may have been called before in this frame.
        self.finished = self.typing.take().or(self.finished.take());
    }

    /// Selects everything in a text field that is drawn later in this frame.
    pub fn type_in(&mut self, id: Id, text: &str) {
        let mut edit = TextEdit::new(text);
        edit.select_all();
        // An action may have ended other typing in this frame already.
        self.finished = self.typing.take().or(self.finished.take());
        self.typing = Some(Typing { id, edit, drawn: true });
    }

    pub fn open(&mut self, id: Id) {
        self.open = Some(id);
        self.open_drawn = true;
        // It counts from the next frame on, when the user can see it.
        self.leaves_menu = false;
    }

    /// Opens a menu where the mouse is, and returns that place as its anchor.
    pub fn open_at_mouse(&mut self, id: Id) -> Rect {
        self.open(id);
        let [left, top] = self.input.mouse;
        Rect::new(left, top, 0.0, 0.0)
    }

    pub fn is_open(&self, id: Id) -> bool {
        self.open == Some(id)
    }

    pub fn has_menu(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// Goes from 0 to 1 while `on`, and back while not.
    pub fn fade(&mut self, id: Id, on: bool) -> f32 {
        let goal = if on { 1.0 } else { 0.0 };
        let (value, used) = self.fades.entry(id).or_insert((goal, true));
        *used = true;
        *value += (goal - *value) * (1.0 - (-FADE_SPEED * self.seconds).exp());
        if (goal - *value).abs() < 0.01 {
            *value = goal;
        }
        *value
    }

    /// Explains `rect` while the mouse rests on it.
    pub fn tip(&mut self, rect: Rect, text: &str) {
        let is_below_a_menu = self.open.is_some() && self.level == 0;
        if !self.hovers(rect) || text.is_empty() || is_below_a_menu {
            return;
        }
        let id = Id::new(text);
        let before = self.tip.filter(|(other, _)| *other == id).map_or(0.0, |(_, time)| time);
        let time = if self.input.held { 0.0 } else { before + self.seconds };
        self.tip = Some((id, time));
        self.tip_drawn = true;
        if time > TIP_SECONDS {
            self.tip_text = Some((rect, text.to_owned()));
        }
    }

    fn draw_tip(&mut self) {
        let Some((rect, text)) = self.tip_text.take() else { return };
        self.level = self.top_shapes.len() + 1;
        let lines = self.wrap(&text, Style::Small, 300.0);
        let mut width: f32 = 0.0;
        for line in &lines {
            width = width.max(self.text_width(line, Style::Small));
        }
        width += 18.0;
        let height = lines.len() as f32 * 17.0 + 9.0;
        let left = (rect.center()[0] - width / 2.0).min(self.size[0] - width - 6.0).max(6.0);
        let below = rect.bottom() + 6.0;
        let fits = below + height <= self.size[1];
        let top = if fits { below } else { rect.top - height - 6.0 };
        let area = Rect::new(left, top, width, height);
        self.shadow(area, self.theme.corner);
        let (fill, line) = (self.theme.raised, self.theme.raised_hover);
        self.push(self.shape(area, fill).rounded(self.theme.corner).bordered(1.0, line));
        let mut rows = area.inset(9.0, 4.0);
        for line in lines {
            self.text(rows.cut_top(17.0), &line, Style::Small, self.theme.text);
        }
        self.level = 0;
    }

    pub fn copy(&mut self, text: &str) {
        self.clipboard.set(text);
    }

    pub fn paste(&mut self) -> String {
        self.clipboard.get()
    }

    // Drawing

    /// Draws into a part of the window with its own coordinates, such as a
    /// scene. What is drawn later goes on top.
    pub fn embed(&mut self, rect: Rect, canvas: Canvas) {
        self.flush();
        self.layers.push(Layer { viewport: self.pixels(rect), canvas });
    }

    /// The place of `rect` in pixels: left, top, width and height.
    pub fn pixels(&self, rect: Rect) -> [f32; 4] {
        [rect.left, rect.top, rect.width, rect.height].map(|value| value * self.scale)
    }

    /// Runs `draw` so that nothing shows outside of `rect`.
    pub fn clipped<T>(&mut self, rect: Rect, draw: impl FnOnce(&mut Ui) -> T) -> T {
        let before = self.clip;
        self.clip = before.overlap(rect);
        let result = draw(self);
        self.clip = before;
        result
    }

    /// Runs `draw` so that everything goes on top of the rest of the window, also of what is
    /// drawn after it. `area` hides what is below it from the mouse. Inside of another
    /// `over`, it goes on top of that one.
    pub fn over<T>(&mut self, area: Rect, draw: impl FnOnce(&mut Ui) -> T) -> T {
        let before = (self.level, self.clip);
        self.level += 1;
        self.clip = Rect::new(0.0, 0.0, self.size[0], self.size[1]);
        self.top_areas.push((self.level, area));
        let result = draw(self);
        (self.level, self.clip) = before;
        result
    }

    /// A box to change further and give to [`Ui::push`].
    pub fn shape(&self, rect: Rect, color: Color) -> Shape {
        let half = [rect.width / 2.0, rect.height / 2.0];
        Shape::rect(self.to_canvas(rect.center()), half, color)
    }

    pub fn push(&mut self, shape: Shape) {
        let [left, top] = self.to_canvas([self.clip.left, self.clip.top]);
        let [right, bottom] = self.to_canvas([self.clip.right(), self.clip.bottom()]);
        let shape = Shape { clip: [left, bottom, right, top], ..shape };
        let Some(above) = self.level.checked_sub(1) else { return self.shapes.push(shape) };
        if self.top_shapes.len() <= above {
            self.top_shapes.resize_with(above + 1, Vec::new);
        }
        self.top_shapes[above].push(shape);
    }

    pub fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: Color) {
        self.push(Shape::line(self.to_canvas(from), self.to_canvas(to), width, color));
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        self.push(self.shape(rect, color));
    }

    pub fn round(&mut self, rect: Rect, color: Color) {
        self.push(self.shape(rect, color).rounded(self.theme.corner));
    }

    pub(crate) fn shadow(&mut self, rect: Rect, corner: f32) {
        let below = Rect { top: rect.top + 5.0, ..rect };
        let shape = self.shape(below, Color::hex(0).opacity(0.38)).rounded(corner);
        self.push(Shape { blur: 13.0, ..shape });
    }

    /// Writes one line, vertically centered. Text that is too long ends in dots.
    pub fn text(&mut self, rect: Rect, text: &str, style: Style, color: Color) {
        let line = self.lay_out(text, style);
        let available = rect.width * self.scale;
        if line.width <= available + 0.5 {
            return self.draw_line(&line, rect.left, rect.center()[1], style, color);
        }
        let dots = self.lay_out("…", style).width;
        let end = line.byte_at(text, (available - dots).max(0.0));
        if available > dots {
            let short = format!("{}…", text[..end].trim_end());
            let line = self.lay_out(&short, style);
            self.draw_line(&line, rect.left, rect.center()[1], style, color);
        }
    }

    /// Like [`Ui::text`], but in the middle or at the right.
    pub fn text_at(&mut self, rect: Rect, text: &str, style: Style, color: Color, align: f32) {
        let width = self.text_width(text, style).min(rect.width);
        let left = rect.left + (rect.width - width) * align;
        self.text(Rect { left, width, ..rect }, text, style, color);
    }

    pub fn text_width(&mut self, text: &str, style: Style) -> f32 {
        // Rounded up, so that a box of this width always fits the text.
        (self.lay_out(text, style).width / self.scale).ceil()
    }

    /// Splits a text into lines that are at most `width` wide.
    pub fn wrap(&mut self, text: &str, style: Style, width: f32) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for paragraph in text.lines() {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                let longer =
                    if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
                if !line.is_empty() && self.text_width(&longer, style) > width {
                    lines.push(std::mem::replace(&mut line, word.to_owned()));
                } else {
                    line = longer;
                }
            }
            lines.push(line);
        }
        lines
    }

    /// Writes a text in as many lines as it needs, cut from the top of `area`.
    pub fn paragraph(&mut self, area: &mut Rect, text: &str, style: Style, color: Color) {
        let height = if style == Style::Small { 17.0 } else { 19.0 };
        for line in self.wrap(text, style, area.width) {
            self.text(area.cut_top(height), &line, style, color);
        }
    }

    /// Lengths in the line are in pixels. See [`Ui::scale`].
    pub fn lay_out(&mut self, text: &str, style: Style) -> Rc<Line> {
        self.fonts.line(text, style, self.scale)
    }

    /// Width and height of the window in points.
    pub fn window_size(&self) -> [f32; 2] {
        self.size
    }

    /// Pixels per point.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn draw_line(&mut self, line: &Line, left: f32, middle: f32, style: Style, color: Color) {
        // Most of a long list is scrolled out of sight, and its letters need not be
        // made. They can reach further than the size of the style, such as the marks
        // above a capital.
        let reach = 2.0 * style.size();
        if middle + reach < self.clip.top || middle - reach > self.clip.bottom() {
            return;
        }
        let (left, middle) = (left * self.scale, middle * self.scale);
        for placed in self.fonts.place(line, style, self.scale, left, middle) {
            let [width, height] = [placed.spot.width as f32, placed.spot.height as f32];
            let center = [placed.left + width / 2.0, placed.top + height / 2.0];
            let center = self.to_canvas(center.map(|pixels| pixels / self.scale));
            let half = [width / 2.0 / self.scale, height / 2.0 / self.scale];
            self.push(Shape::letter(center, half, placed.spot, color));
        }
    }

    /// Draws an icon in the middle of `rect`. `size` is in points.
    pub fn icon(&mut self, rect: Rect, icon: Icon, size: f32, color: Color) {
        let pixels = (size * self.scale).round();
        let Some(spot) = self.fonts.icon(icon, pixels as u32) else { return };
        // Whole pixels keep it sharp.
        let center = rect
            .center()
            .map(|value| ((value * self.scale - pixels / 2.0).round() + pixels / 2.0) / self.scale);
        let half = [pixels / 2.0 / self.scale; 2];
        self.push(Shape::letter(self.to_canvas(center), half, spot, color));
    }

    /// Draws a picture from the atlas of the program.
    pub fn picture(&mut self, rect: Rect, spot: Spot, smooth: bool) {
        let half = [rect.width / 2.0, rect.height / 2.0];
        let white = Color::hex(0xff_ff_ff);
        self.push(Shape::picture(self.to_canvas(rect.center()), half, spot, smooth, white));
    }

    /// Canvases have their origin in the middle, and `y` goes up.
    fn to_canvas(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [x - self.size[0] / 2.0, self.size[1] / 2.0 - y]
    }

    fn flush(&mut self) {
        let shapes = std::mem::take(&mut self.shapes);
        let layer = self.layer(shapes);
        self.layers.push(layer);
    }

    fn layer(&self, shapes: Vec<Shape>) -> Layer {
        let [width, height] = self.size;
        let mut canvas = Canvas::new([width / 2.0, height / 2.0]);
        canvas.background = Color::CLEAR;
        canvas.shapes = shapes;
        Layer { viewport: [0.0, 0.0, width * self.scale, height * self.scale], canvas }
    }
}

/// The system's clipboard. If it cannot be used, copying still works inside the
/// program.
#[derive(Default)]
struct Clipboard {
    system: Option<arboard::Clipboard>,
    tried: bool,
    text: String,
}

impl Clipboard {
    fn system(&mut self) -> Option<&mut arboard::Clipboard> {
        // Tests must not touch the clipboard of whoever runs them.
        if !std::mem::replace(&mut self.tried, true) && !cfg!(test) {
            self.system = arboard::Clipboard::new().ok();
        }
        self.system.as_mut()
    }

    fn set(&mut self, text: &str) {
        text.clone_into(&mut self.text);
        if let Some(system) = self.system() {
            // Nothing else can be done about a failure. The copy above remains.
            let _ = system.set_text(text);
        }
    }

    fn get(&mut self) -> String {
        let system = self.system().and_then(|system| system.get_text().ok());
        system.unwrap_or_else(|| self.text.clone()).replace('\r', "")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letters of one line, drawn so that nothing shows outside of `clip`.
    fn letters(ui: &mut Ui, clip: Rect, middle: f32, style: Style) -> Vec<Shape> {
        ui.shapes.clear();
        let line = ui.lay_out("Ǻg|{Éj_", style);
        ui.clipped(clip, |ui| ui.draw_line(&line, 10.0, middle, style, ui.theme.text));
        std::mem::take(&mut ui.shapes)
    }

    #[test]
    fn a_line_has_letters_exactly_when_it_can_be_seen() {
        use Style::{Body, Code, Large, Small, SmallCode, Strong, Title};
        let mut ui = Ui::new(Theme::default());
        let clip = Rect::new(0.0, 100.0, 300.0, 100.0);
        for scale in [1.0, 1.25, 2.0] {
            let screen = Screen { size: [300.0 * scale, 300.0 * scale], scale };
            ui.begin_with(Input::default(), screen, Duration::ZERO);
            for style in [Body, Strong, Small, Title, Large, Code, SmallCode] {
                for step in 0..600 {
                    let middle = step as f32 / 2.0;
                    let all = letters(&mut ui, Rect::new(0.0, 0.0, 300.0, 300.0), middle, style);
                    let cut = letters(&mut ui, clip, middle, style);
                    let [bottom, top] = [clip.bottom(), clip.top].map(|y| 150.0 - y);
                    let can_be_seen = all.iter().any(|shape| {
                        shape.center[1] + shape.half[1] > bottom
                            && shape.center[1] - shape.half[1] < top
                    });
                    let case = format!("{style:?} at {middle}, scale {scale}");
                    if can_be_seen {
                        assert_eq!(cut.len(), all.len(), "{case}");
                    }
                    if middle < 50.0 || middle > 250.0 {
                        assert!(cut.is_empty(), "{case}");
                    }
                }
            }
        }
    }
}
