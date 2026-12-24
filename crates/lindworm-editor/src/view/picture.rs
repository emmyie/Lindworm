//! The frames and animations of a picture. It takes the place of the inspector
//! while a picture is open.

use std::time::Instant;

use lindworm_link::FrameInfo;
use lindworm_ui::{Button, Icon, Id, NumberEdit, NumberField, ROW, Rect, Style, Tab, Ui};
use lindworm_world::{Clip, Fx, Sheet};

use super::HEADER;
use crate::actions;
use crate::pictures;
use crate::project::files::join;
use crate::stage::decimal;
use crate::workspace::{Focus, Workspace};

const LABEL_WIDTH: f32 = 96.0;
/// The most height that the whole picture takes up.
const HIGHEST: f32 = 240.0;
const CARD: f32 = 98.0;
const PREVIEW: f32 = 54.0;
/// The most frames per second that can be set here.
const FASTEST: f32 = 60.0;
/// How long the last frame stays before an animation that does not repeat is
/// shown again, in seconds.
const PAUSE: f32 = 0.7;

pub struct PictureState {
    /// The name of the picture that is open.
    open: Option<String>,
    /// What was selected then. Selecting something else brings the inspector back.
    selection: Vec<u32>,
    /// The animation that a drag over the frames changes.
    clip: usize,
    /// Where that drag started.
    first: i32,
    since: Instant,
}

impl Default for PictureState {
    fn default() -> PictureState {
        PictureState { open: None, selection: Vec::new(), clip: 0, first: 0, since: Instant::now() }
    }
}

impl PictureState {
    pub fn open(&mut self, picture: &str, selection: &[u32]) {
        if !self.is_open(picture) {
            *self = PictureState { open: Some(picture.to_owned()), ..PictureState::default() };
        }
        self.selection = selection.to_vec();
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn is_open(&self, picture: &str) -> bool {
        self.open.as_deref() == Some(picture)
    }

    /// Follows the picture to its new name.
    pub fn follow(&mut self, renamed: &[(String, String)]) {
        let new = renamed.iter().find(|(old, _)| self.is_open(old));
        if let Some((_, new)) = new {
            self.open = Some(new.clone());
        }
    }
}

/// What the user did to a sheet, for the list of steps that can be undone. One
/// click can end the typing in a field and also change something else, so all parts
/// of the panel change the same sheet.
type Step = Option<&'static str>;

/// A new name for the animation at a place.
type Renamed = Option<(usize, String)>;

/// Returns whether a picture is open.
pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) -> bool {
    let Some(name) = workspace.view.picture.open.clone() else { return false };
    let is_there = workspace.pictures.names().any(|known| *known == name);
    if !is_there || workspace.view.picture.selection != workspace.selection {
        workspace.view.picture.close();
        return false;
    }
    ui.fill(area, ui.theme.panel);
    let (mut rest, _) = ui.tabs(area.cut_top(HEADER), &[Tab::new("Picture")], 0);
    rest.cut_right(5.0);
    let close = rest.cut_right(26.0).middle(26.0, 26.0);
    if ui.icon_button(close, Icon::Close, "Back to the inspector", false) {
        workspace.view.picture.close();
    }
    if ui.clicks(area) {
        // So that Delete and Rename mean the picture, and not a selected object.
        workspace.focus = Focus::Files;
        workspace.view.files.marked = Some(join(pictures::FOLDER, &name));
    }
    ui.scroll(Id::new("picture"), area, |ui, content| {
        let mut rest = Rect { height: f32::MAX, ..content };
        let mut sheet = workspace.sheet(&name);
        let last = sheet.clips.len().saturating_sub(1);
        workspace.view.picture.clip = workspace.view.picture.clip.min(last);
        show_title(workspace, ui, &mut rest, &sheet);
        let mut step = show_frames(workspace, ui, &mut rest, &mut sheet);
        step = show_cuts(workspace, ui, &mut rest, &mut sheet).or(step);
        let mut renamed = None;
        if workspace.pictures.problem(&name).is_none() {
            step = show_clips(workspace, ui, &mut rest, &mut sheet, &mut renamed).or(step);
        }
        let old =
            renamed.and_then(|(place, new)| Some((sheet.clips.get(place)?.name.clone(), new)));
        if let Some(step) = step {
            // Everything up to the next click is undone at once.
            let gesture = workspace.view.gesture;
            workspace.set_sheet(step, sheet, Some(gesture));
        }
        // Also changes objects and code, and goes on from the sheet as it is now.
        if let Some((old, new)) = old {
            let result = workspace.rename_clip(&name, &old, &new);
            workspace.check_done(result);
        }
        rest.top - content.top + 12.0
    });
    true
}

fn show_title(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, sheet: &Sheet) {
    let name = &sheet.picture;
    let mut row = rest.cut_top(40.0).inset(12.0, 0.0);
    ui.icon(row.cut_left(20.0), Icon::Image, 18.0, ui.accent);
    row.cut_left(8.0);
    let open = row.cut_right(26.0).middle(26.0, 26.0);
    if ui.icon_button(open, Icon::External, "Open it in a drawing program", false) {
        let path = workspace.folder.path(pictures::FOLDER).join(name);
        actions::open_elsewhere(workspace, &path);
    }
    ui.text(row, name, Style::Strong, ui.theme.text);
    if let Some(problem) = workspace.pictures.problem(name) {
        show_note(ui, rest, &format!("It cannot be shown: {problem}"));
        return;
    }
    let Some([width, height]) = workspace.pictures.loaded.size(name) else { return };
    let mut text = format!("{width} x {height} pixels");
    if sheet.count() > 1 {
        let side = |pixels: u32, count: i32| pixels / count.max(1).unsigned_abs();
        let (one, other) = (side(width, sheet.columns), side(height, sheet.rows));
        text = format!("{text}, {} frames of {one} x {other}", sheet.count());
    }
    let row = rest.cut_top(18.0).inset(12.0, 0.0);
    ui.text(row, &text, Style::Small, ui.theme.muted);
    rest.cut_top(8.0);
}

/// A line in the color of a warning.
fn show_note(ui: &mut Ui, rest: &mut Rect, text: &str) {
    for line in ui.wrap(text, Style::Small, rest.width - 24.0) {
        ui.text(rest.cut_top(17.0).inset(12.0, 0.0), &line, Style::Small, ui.theme.warning);
    }
    rest.cut_top(5.0);
}

fn frame_of(sheet: &Sheet, number: i32) -> FrameInfo {
    let Sheet { columns, rows, smooth, .. } = *sheet;
    FrameInfo { picture: sheet.picture.clone(), columns, rows, number, flip: false, smooth }
}

/// The whole picture with lines between its frames. Dragging over them chooses the
/// frames of the marked animation.
fn show_frames(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, sheet: &mut Sheet) -> Step {
    let [width, height] = workspace.pictures.loaded.size(&sheet.picture)?.map(|side| side as f32);
    let one = Sheet { columns: 1, rows: 1, ..sheet.clone() };
    let spot = workspace.pictures.loaded.spot(&frame_of(&one, 0))?;
    let room = rest.width - 24.0 - 12.0;
    let scale = whole_steps((room / width).min(HIGHEST / height), ui.scale());
    let back = rest.cut_top(height * scale + 12.0).inset(12.0, 0.0);
    rest.cut_top(8.0);
    ui.round(back, ui.theme.field);
    let whole = back.middle(width * scale, height * scale);
    let area = Rect {
        width: whole.width * used(width, sheet.columns),
        height: whole.height * used(height, sheet.rows),
        ..whole
    };
    let place = workspace.view.picture.clip;
    let marked = sheet.clips.get(place);
    let numbers = marked.map_or(0..0, |clip| clip.first..clip.last.min(sheet.count() - 1) + 1);
    for number in numbers.clone() {
        ui.fill(cell(area, sheet, number), ui.accent.opacity(0.28));
    }
    ui.picture(whole, spot, sheet.smooth);
    if sheet.count() == 1 {
        return None;
    }
    let line = ui.theme.text.opacity(0.22);
    for column in 1..sheet.columns {
        let left = area.left + area.width * column as f32 / sheet.columns as f32;
        ui.fill(Rect { left: left - 0.5, width: 1.0, ..area }, line);
    }
    for row in 1..sheet.rows {
        let top = area.top + area.height * row as f32 / sheet.rows as f32;
        ui.fill(Rect { top: top - 0.5, height: 1.0, ..area }, line);
    }
    for number in numbers {
        let shape = ui.shape(cell(area, sheet, number), ui.accent.opacity(0.0));
        ui.push(shape.bordered(1.5, ui.accent));
    }
    let pointed = frame_at(area, sheet, ui.input.mouse);
    ui.tip(cell(area, sheet, pointed), &format!("Frame {pointed}"));
    marked?;
    if ui.clicks(area) {
        workspace.view.picture.first = pointed;
    }
    if !ui.drags(Id::new("frames"), area) {
        return None;
    }
    let first = workspace.view.picture.first;
    let clip = &mut sheet.clips[place];
    (clip.first, clip.last) = (first.min(pointed), first.max(pointed));
    Some("Choose frames")
}

/// Which part of a side the frames take up. All of them have the same number of
/// whole pixels, so some can be left over at the end.
fn used(pixels: f32, count: i32) -> f32 {
    let frame = (pixels / count as f32).floor();
    if frame >= 1.0 { frame * count as f32 / pixels } else { 1.0 }
}

/// Pixels that are larger than one of the screen all get the same size.
fn whole_steps(scale: f32, pixels_per_point: f32) -> f32 {
    let pixels = scale * pixels_per_point;
    if pixels > 1.0 { pixels.floor() / pixels_per_point } else { scale }
}

/// Where a frame is, if the picture fills `area`.
fn cell(area: Rect, sheet: &Sheet, number: i32) -> Rect {
    let width = area.width / sheet.columns as f32;
    let height = area.height / sheet.rows as f32;
    let left = area.left + (number % sheet.columns) as f32 * width;
    Rect::new(left, area.top + (number / sheet.columns) as f32 * height, width, height)
}

/// The frame at a place, or the closest one.
fn frame_at(area: Rect, sheet: &Sheet, [x, y]: [f32; 2]) -> i32 {
    let steps = |part: f32, count: i32| ((part * count as f32) as i32).clamp(0, count - 1);
    let row = steps((y - area.top) / area.height, sheet.rows);
    row * sheet.columns + steps((x - area.left) / area.width, sheet.columns)
}

/// How the picture is cut into frames.
fn show_cuts(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, sheet: &mut Sheet) -> Step {
    const CUT: &str = "Cut into frames";
    let size = workspace.pictures.loaded.size(&sheet.picture)?;
    let mut step = None;
    let squares = workspace.pictures.squares(&sheet.picture);
    if let Some(columns) = squares.filter(|_| sheet.count() == 1) {
        let mut row = rest.cut_top(30.0).inset(12.0, 1.0);
        ui.round(row, ui.accent.opacity(0.13));
        row.cut_left(9.0);
        let width = ui.button_width(None, "Cut it") - 6.0;
        let button = row.cut_right(width + 4.0).middle(width, 22.0);
        ui.text(row, &format!("It looks like {columns} frames"), Style::Body, ui.theme.text);
        if ui.button(button, Button::Main, None, "Cut it") {
            sheet.columns = columns;
            step = Some(CUT);
        }
        rest.cut_top(6.0);
    }
    let sides = [("Columns", sheet.columns, size[0]), ("Rows", sheet.rows, size[1])];
    for (label, count, pixels) in sides {
        let about = if label == "Columns" { "next to each other" } else { "below each other" };
        let row = labeled(ui, rest, label, &format!("How many frames are {about}"));
        let id = Id::new(("sheet", &sheet.picture, label));
        if let Some(new) = whole_number(ui, id, row, None, count, [1, Sheet::MOST]) {
            let side = if label == "Columns" { &mut sheet.columns } else { &mut sheet.rows };
            *side = new;
            step = Some(CUT);
        }
        if pixels % count.unsigned_abs() != 0 {
            let side = if label == "Columns" { "width" } else { "height" };
            let text = format!("The {side} of {pixels} cannot be divided by {count}.");
            show_note(ui, rest, &text);
        }
    }
    let about = "Blends the pixels of drawn or painted pictures. Pixel art looks best without it";
    let row = labeled(ui, rest, "Smooth", about);
    if ui.switch(Id::new(("sheet", &sheet.picture, "smooth")), row, sheet.smooth) {
        sheet.smooth = !sheet.smooth;
        step = Some("Change smooth");
    }
    rest.cut_top(8.0);
    step
}

/// A row with a label. Returns the space for the value.
fn labeled(ui: &mut Ui, rest: &mut Rect, label: &str, about: &str) -> Rect {
    let mut row = rest.cut_top(ROW + 3.0).inset(12.0, 1.5);
    let area = row.cut_left(LABEL_WIDTH);
    ui.text(area.inset(7.0, 0.0), label, Style::Body, ui.theme.text);
    ui.tip(area, about);
    row
}

/// A field for a whole number. Returns the new one.
fn whole_number(
    ui: &mut Ui,
    id: Id,
    row: Rect,
    name: Option<&str>,
    now: i32,
    [least, most]: [i32; 2],
) -> Option<i32> {
    let name = name.map(|name| (name, ui.theme.muted));
    let text = now.to_string();
    let field = NumberField { text: &text, name, unit: "", part: None, color: None };
    let new = match ui.number_field(id, row, field)? {
        NumberEdit::Typed(typed) => typed.trim().parse().ok()?,
        NumberEdit::Steps(steps) => now.saturating_add(steps),
        NumberEdit::Part(_) => now,
    };
    Some(new.clamp(least, most)).filter(|new| *new != now)
}

fn show_clips(
    workspace: &mut Workspace,
    ui: &mut Ui,
    rest: &mut Rect,
    sheet: &mut Sheet,
    renamed: &mut Renamed,
) -> Step {
    ui.fill(rest.cut_top(1.0), ui.theme.line);
    let mut row = rest.cut_top(38.0).inset(12.0, 0.0);
    let width = ui.button_width(Some(Icon::Plus), "Add");
    let add = row.cut_right(width).middle(width, 25.0);
    ui.text(row, "Animations", Style::Strong, ui.theme.text);
    let mut step = None;
    if sheet.count() == 1 {
        let text = "Cut the picture into frames first. Then some of them can become an animation.";
        show_faint(ui, rest, text);
        if sheet.clips.is_empty() {
            return None;
        }
    } else if ui.button(add, Button::Main, Some(Icon::Plus), "Add") {
        let clip = new_clip(sheet);
        workspace.view.picture.clip = sheet.clips.len();
        ui.type_in(name_field(sheet, sheet.clips.len()), &clip.name);
        sheet.clips.push(clip);
        step = Some("Add animation");
    }
    let mut removed = None;
    for place in 0..sheet.clips.len() {
        step = show_clip(workspace, ui, rest, sheet, place, renamed, &mut removed).or(step);
    }
    match sheet.clips.get(workspace.view.picture.clip) {
        Some(clip) => {
            let text = format!("Drag over the frames above to choose them for {}.", clip.name);
            show_faint(ui, rest, &text);
            show_faint(ui, rest, &format!("Rules start it with play(\"{}\").", clip.name));
        }
        None if sheet.count() > 1 => {
            let text = "Give some of the frames a name, such as walk. Objects and rules can then \
                        play them by that name.";
            show_faint(ui, rest, text);
        }
        None => {}
    }
    if let Some(place) = removed {
        remove_clip(sheet, place, renamed);
        step = Some("Remove animation");
    }
    step
}

/// `renamed` counts the animations that are left.
fn remove_clip(sheet: &mut Sheet, place: usize, renamed: &mut Renamed) {
    sheet.clips.remove(place);
    *renamed = renamed.take().filter(|(other, _)| *other != place);
    if let Some((other, _)) = renamed.as_mut().filter(|(other, _)| *other > place) {
        *other -= 1;
    }
}

fn show_faint(ui: &mut Ui, rest: &mut Rect, text: &str) {
    for line in ui.wrap(text, Style::Small, rest.width - 24.0) {
        ui.text(rest.cut_top(17.0).inset(12.0, 0.0), &line, Style::Small, ui.theme.faint);
    }
    rest.cut_top(4.0);
}

fn name_field(sheet: &Sheet, place: usize) -> Id {
    Id::new(("animation name", &sheet.picture, place))
}

/// An animation with the frames that follow the last one.
fn new_clip(sheet: &Sheet) -> Clip {
    let end = sheet.count() - 1;
    let first = sheet.clips.last().map_or(0, |clip| clip.last + 1);
    let first = if first > end { 0 } else { first };
    let mut names = (1..).map(|number| format!("animation_{number}"));
    let name = names.find(|name| sheet.clip(name).is_none()).unwrap_or_default();
    Clip::new(&name, first, end)
}

/// One animation: a preview, its name, frames and speed.
fn show_clip(
    workspace: &mut Workspace,
    ui: &mut Ui,
    rest: &mut Rect,
    sheet: &mut Sheet,
    place: usize,
    renamed: &mut Renamed,
    removed: &mut Option<usize>,
) -> Step {
    let card = rest.cut_top(CARD).inset(8.0, 0.0);
    rest.cut_top(6.0);
    if ui.clicks(card) {
        workspace.view.picture.clip = place;
    }
    let is_marked = workspace.view.picture.clip == place;
    let border = if is_marked { ui.accent.opacity(0.7) } else { ui.theme.line };
    let shape = ui.shape(card, ui.theme.raised.opacity(0.35));
    ui.push(shape.rounded(ui.theme.corner).bordered(1.0, border));

    let clip = &sheet.clips[place];
    let mut inside = card.inset(7.0, 7.0);
    let mut left = inside.cut_left(PREVIEW);
    inside.cut_left(8.0);
    show_preview(workspace, ui, left.cut_top(PREVIEW), sheet, clip);

    let mut row = inside.cut_top(26.0);
    let remove = row.cut_right(24.0).middle(24.0, 24.0);
    row.cut_right(3.0);
    if ui.icon_button(remove, Icon::Trash, "Remove the animation", false) {
        *removed = Some(place);
    }
    if let Some(name) = ui.text_field(name_field(sheet, place), row, &clip.name, "Name") {
        *renamed = Some((place, name));
    }
    let last = sheet.count() - 1;
    let id = Id::new(("animation", &sheet.picture, place));
    let clip = &mut sheet.clips[place];
    let before = clip.clone();
    inside.cut_top(3.0);
    show_range(ui, inside.cut_top(26.0), id, clip, last);
    inside.cut_top(3.0);
    show_speed(ui, inside.cut_top(26.0), id, clip);
    (*clip != before).then_some("Change animation")
}

/// `end` is the last frame that the picture has.
fn show_range(ui: &mut Ui, mut row: Rect, id: Id, clip: &mut Clip, end: i32) {
    let right = row.cut_right((row.width - 4.0) / 2.0);
    row.cut_right(4.0);
    let ends = [0, end];
    ui.tip(row, "The first frame, counted from 0");
    ui.tip(right, "The last frame");
    let first = whole_number(ui, id.with("first"), row, Some("from"), clip.first, ends);
    let last = whole_number(ui, id.with("last"), right, Some("to"), clip.last, ends);
    if let Some(first) = first {
        (clip.first, clip.last) = (first, clip.last.max(first));
    }
    if let Some(last) = last {
        (clip.first, clip.last) = (clip.first.min(last), last);
    }
}

fn show_speed(ui: &mut Ui, mut row: Rect, id: Id, clip: &mut Clip) {
    let mut right = row.cut_right((row.width - 4.0) / 2.0);
    row.cut_right(4.0);
    ui.tip(row, "How many frames are shown in one second");
    let now = seconds(clip.speed);
    let text = decimal(now, 2);
    let field = NumberField { text: &text, name: None, unit: "per s", part: None, color: None };
    let new = ui.number_field(id.with("speed"), row, field).and_then(|edit| match edit {
        NumberEdit::Typed(typed) => typed.trim().replace(',', ".").parse().ok(),
        NumberEdit::Steps(steps) => Some(now + steps as f32 * 0.5),
        NumberEdit::Part(_) => None,
    });
    let speed = new.and_then(|new: f32| Fx::parse(&decimal(new.clamp(0.0, FASTEST), 2)));
    clip.speed = speed.unwrap_or(clip.speed);

    right.cut_left(4.0);
    ui.tip(right, "Whether it starts over after the last frame");
    let switch = right.cut_right(34.0);
    ui.text(right, "Repeat", Style::Body, ui.theme.muted);
    clip.repeat ^= ui.switch(id.with("repeat"), switch, clip.repeat);
}

fn seconds(speed: Fx) -> f32 {
    speed.to_string().parse().unwrap_or(0.0)
}

/// Plays the animation in a small box.
fn show_preview(workspace: &Workspace, ui: &mut Ui, area: Rect, sheet: &Sheet, clip: &Clip) {
    ui.round(area, ui.theme.field);
    let time = workspace.view.picture.since.elapsed().as_secs_f32();
    let frame = frame_of(sheet, clip.first + shown_after(clip, seconds(clip.speed), time));
    let Some(spot) = workspace.pictures.loaded.spot(&frame) else { return };
    let [width, height] = [spot.width as f32, spot.height as f32];
    let room = area.width - 6.0;
    let scale = whole_steps(room / width.max(height), ui.scale());
    ui.picture(area.middle(width * scale, height * scale), spot, sheet.smooth);
}

/// How many frames after the first one is shown after `time` seconds.
fn shown_after(clip: &Clip, speed: f32, time: f32) -> i32 {
    let count = (clip.last - clip.first + 1).max(1);
    let pause = if clip.repeat { 0.0 } else { PAUSE * speed };
    let passed = (time * speed) % (count as f32 + pause);
    (passed as i32).min(count - 1)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use lindworm_app::{Controls, Screen};
    use lindworm_ui::{Input, Key, Theme};

    use super::*;
    use crate::pictures::tests::write;
    use crate::project::{Builder, Folder};
    use crate::view::files;

    const AREA: Rect = Rect { left: 1000.0, top: 0.0, width: 280.0, height: 720.0 };
    /// Inside of the first frame.
    const FIRST_FRAME: [f32; 2] = [1060.0, HEADER + 90.0];
    /// The row below the picture, the columns and the rows.
    const SMOOTH: [f32; 2] = [1118.0, HEADER + 134.0 + 2.5 * (ROW + 3.0)];

    /// The panel of a picture with four frames and an animation, which an object
    /// plays.
    struct Bench {
        workspace: Workspace,
        ui: Ui,
    }

    impl Bench {
        fn new(name: &str) -> Bench {
            let root = std::env::temp_dir().join(format!("lindworm-{name}-{}", std::process::id()));
            write(&Folder::create(&root, "Moths").unwrap(), "moth.png", 64, 16);
            let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
            workspace.add_picture_object("moth.png", [0.0; 2]);
            workspace.add_component("animation");
            let mut sheet = workspace.sheet("moth.png");
            sheet.clips.push(Clip::new("fly", 0, 2));
            workspace.set_sheet("Add animation", sheet, None);
            let values = vec![(workspace.selection[0], "fly".to_owned())];
            workspace.set_fields("animation", "frames", values, None);
            workspace.view.picture.open("moth.png", &workspace.selection);
            Bench { workspace, ui: Ui::new(Theme::default()) }
        }

        fn frame(&mut self, input: impl FnOnce(&mut Input)) {
            let screen = Screen { size: [1280.0, 720.0], scale: 1.0 };
            self.ui.begin(&Controls::default(), screen, Duration::from_millis(16));
            input(&mut self.ui.input);
            assert!(show(&mut self.workspace, &mut self.ui, AREA));
            self.ui.end();
        }

        /// Types into a field, and clicks somewhere else without pressing Enter.
        fn type_and_click(&mut self, field: Id, text: &str, at: [f32; 2]) {
            self.ui.type_in(field, "");
            self.frame(|input| input.text = text.to_owned());
            self.frame(|input| (input.mouse, input.clicked, input.held) = (at, true, true));
            self.frame(|input| input.mouse = at);
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.workspace.folder.root());
        }
    }

    #[test]
    fn a_click_that_ends_typing_does_both() {
        let mut bench = Bench::new("typing");
        let sheet = bench.workspace.sheet("moth.png");
        bench.type_and_click(name_field(&sheet, 0), "glide", FIRST_FRAME);
        let sheet = bench.workspace.sheet("moth.png");
        assert_eq!(sheet.clips, [Clip::new("glide", 0, 0)]);
        let object = bench.workspace.first_selected().unwrap();
        assert_eq!(object.part("animation").unwrap().field("frames"), Some("glide"));

        bench.type_and_click(Id::new(("sheet", "moth.png", "Columns")), "8", SMOOTH);
        let sheet = bench.workspace.sheet("moth.png");
        assert_eq!((sheet.columns, sheet.smooth), (8, true));
    }

    #[test]
    fn enter_in_a_field_does_not_reach_the_files() {
        let mut bench = Bench::new("enter");
        bench.workspace.focus = Focus::Files;
        bench.workspace.view.files.marked = Some("pictures".to_owned());
        let files = Rect { left: 0.0, ..AREA };
        let is_open = |bench: &Bench| {
            let rows = files::shown_files(&bench.workspace);
            rows.iter().any(|row| row.path == "pictures/moth.png")
        };
        let sheet = bench.workspace.sheet("moth.png");
        bench.ui.type_in(name_field(&sheet, 0), "glide");
        for is_expected in [true, false] {
            let screen = Screen { size: [1280.0, 720.0], scale: 1.0 };
            bench.ui.begin(&Controls::default(), screen, Duration::from_millis(16));
            bench.ui.input.keys.push(Key::Enter);
            show(&mut bench.workspace, &mut bench.ui, AREA);
            files::show(&mut bench.workspace, &mut bench.ui, files);
            bench.ui.end();
            assert_eq!(is_open(&bench), is_expected, "only the second one closes the folder");
        }
    }

    #[test]
    fn a_new_name_stays_with_its_animation() {
        let clips = ["a", "b", "c"].map(|name| Clip::new(name, 0, 0));
        let rest = |place: usize| {
            let mut sheet = Sheet { clips: clips.to_vec(), ..Sheet::new("walk.png") };
            let mut renamed = Some((1, "new".to_owned()));
            remove_clip(&mut sheet, place, &mut renamed);
            renamed.map(|(place, _)| sheet.clips[place].name.clone())
        };
        assert_eq!([0, 1, 2].map(rest), [Some("b".to_owned()), None, Some("b".to_owned())]);
    }

    #[test]
    fn pixels_that_are_left_over_belong_to_no_frame() {
        assert_eq!(used(64.0, 4), 1.0);
        assert_eq!(used(64.0, 5), 60.0 / 64.0);
        assert_eq!(used(100.0, 64), 0.64);
        assert_eq!(used(1.0, 40), 1.0, "there is nothing to see anyway");
    }

    #[test]
    fn frames_are_found_by_their_place() {
        let sheet = Sheet { columns: 4, rows: 2, ..Sheet::new("walk.png") };
        let area = Rect::new(10.0, 20.0, 80.0, 40.0);
        assert_eq!(frame_at(area, &sheet, [15.0, 25.0]), 0);
        assert_eq!(frame_at(area, &sheet, [89.0, 45.0]), 7);
        assert_eq!(frame_at(area, &sheet, [500.0, -5.0]), 3, "the closest one");
        assert_eq!(cell(area, &sheet, 5), Rect::new(30.0, 40.0, 20.0, 20.0));
    }

    #[test]
    fn a_new_animation_takes_the_frames_that_are_left() {
        let mut sheet = Sheet { columns: 5, ..Sheet::new("walk.png") };
        sheet.clips.push(new_clip(&sheet));
        assert_eq!((sheet.clips[0].first, sheet.clips[0].last), (0, 4));
        sheet.clips[0].last = 2;
        sheet.clips.push(new_clip(&sheet));
        assert_eq!((sheet.clips[1].first, sheet.clips[1].last), (3, 4));
        assert_eq!(sheet.clips[1].name, "animation_2");
        assert_eq!(new_clip(&sheet).first, 0, "all of them are used");
    }

    #[test]
    fn an_animation_that_does_not_repeat_waits_at_its_end() {
        let mut clip = Clip::new("fall", 2, 4);
        assert_eq!([0.0, 0.5, 1.4, 1.6].map(|time| shown_after(&clip, 2.0, time)), [0, 1, 2, 0]);
        clip.repeat = false;
        assert_eq!([1.4, 2.1, 2.3].map(|time| shown_after(&clip, 2.0, time)), [2, 2, 0]);
    }
}
