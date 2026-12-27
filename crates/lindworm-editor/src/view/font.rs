//! How the letters of a font look.

use lindworm_draw::{Canvas, Color};
use lindworm_link::{Drawn, DrawnLook, Scenery, Words};
use lindworm_ui::{Button, Icon, Rect, Style, Ui};

use crate::workspace::Workspace;

const SAMPLES: [&str; 3] = [
    "The quick brown fox jumps over the lazy dog",
    "ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz 0123456789",
    "ÄÖÜ äöü ß é è ñ ç . , : ; ! ? & % + - = ( ) [ ] € $ £ ← ↑ → ↓ ♥ ★ ✓",
];
/// The height of a capital letter in points, about.
const SIZE: f32 = 12.0;

/// What a font is called that every game has.
pub fn label(name: &str) -> &str {
    match name {
        "" => "Small capitals",
        "pixel" => "Pixel",
        "smooth" => "Smooth",
        file => file,
    }
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, name: &str) {
    if workspace.fonts.problem(name).is_some() {
        return;
    }
    let squares = workspace.fonts.loaded.squares(name);
    let text = match squares {
        Some(squares) => format!("Made of squares. A capital letter is {squares} of them high."),
        None => "Smooth in every size".to_owned(),
    };
    for line in ui.wrap(&text, Style::Small, rest.width - 24.0) {
        let row = rest.cut_top(18.0).inset(12.0, 0.0);
        ui.text(row, &line, Style::Small, ui.theme.muted);
    }
    rest.cut_top(8.0);

    // Squares look best if each is as large as whole pixels of the screen.
    let size = squares.map_or(SIZE, |squares| {
        (SIZE * ui.scale() / squares).round().max(1.0) * squares / ui.scale()
    });
    let inside = rest.inset(24.0, 12.0);
    let (canvas, height) = samples(workspace, ui, inside, (name, size));
    let back = rest.cut_top(height + 24.0).inset(12.0, 0.0);
    ui.round(back, ui.theme.field);
    for shape in canvas.shapes {
        ui.push(shape);
    }
    rest.cut_top(8.0);

    let mut row = rest.cut_top(28.0).inset(12.0, 0.0);
    let button = row.cut_left(ui.button_width(Some(Icon::Text), "Add a text"));
    if ui.button(button, Button::Raised, Some(Icon::Text), "Add a text") {
        let at = workspace.view.middle_of_scene(workspace.snap);
        workspace.add_font_object(name, at);
    }
}

/// The samples below each other, and how high they are together.
fn samples(workspace: &Workspace, ui: &Ui, area: Rect, (font, size): (&str, f32)) -> (Canvas, f32) {
    let start = ui.shape(Rect { width: 0.0, height: 0.0, ..area }, Color::CLEAR).center;
    let mut canvas = Canvas::new([1.0; 2]);
    let mut height = 0.0;
    for text in SAMPLES {
        let words = Words {
            text: text.to_owned(),
            font: font.to_owned(),
            anchor: [-1.0, 1.0],
            ..Words::default()
        };
        let item = Drawn {
            glow: 0.0,
            object: 0,
            center: [start[0], start[1] - height],
            angle: 0.0,
            half: [area.width / 2.0, size / 2.0],
            color: ui.theme.text.0,
            look: DrawnLook::Text(words),
            area: None,
            repeat: [0.0; 2],
            stays: false,
        };
        let mut scenery = Scenery { items: vec![item], ..Scenery::default() };
        let media = workspace.media();
        media.fonts.measure(&mut scenery, media.pictures);
        lindworm_player::paint(&mut canvas, &scenery, media);
        if let DrawnLook::Text(Words { area: Some([_, half]), .. }) = &scenery.items[0].look {
            height += half[1] * 2.0 + size * 1.2;
        }
    }
    (canvas, height - size * 1.2)
}
