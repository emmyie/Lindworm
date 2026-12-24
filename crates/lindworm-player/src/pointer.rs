//! The mouse of a game that shows a crosshair, or something of its own.

use lindworm_app::Controls;
use lindworm_draw::{Canvas, Color, Shape};
use lindworm_link::{PointerInfo, SettingsInfo};

/// Has the mouse for the game alone if it wants that, and moves it as fast as the
/// player likes. `view` is where the game is shown: left, top, width and height in
/// pixels. Call it once per frame, before anything asks where the mouse is.
pub fn hold_mouse(controls: &mut Controls, view: [f32; 4], settings: &SettingsInfo) {
    controls.takes_mouse = settings.pointer != PointerInfo::Arrow;
    if !(controls.takes_mouse && controls.has_mouse()) {
        return;
    }
    controls.mouse_pixels = [0, 1].map(|axis| {
        let (start, size) = (view[axis], view[axis + 2].max(0.0));
        let place = controls.mouse_pixels[axis] + controls.mouse_way[axis] * settings.mouse_speed;
        place.clamp(start, start + size)
    });
}

/// Draws a crosshair that can be seen in front of everything.
pub fn paint_crosshair(canvas: &mut Canvas, at: [f32; 2]) {
    /// Parts of the height of the view.
    const GAP: f32 = 0.007;
    const LENGTH: f32 = 0.013;
    const WIDTH: f32 = 0.0035;
    let height = canvas.view_half[1] * 2.0;
    for (color, edge) in [(Color::hex(0x10131D), WIDTH * 0.6), (Color::hex(0xFFFFFF), 0.0)] {
        let [long, thin] = [LENGTH, WIDTH].map(|size| (size / 2.0 + edge) * height);
        for [x, y] in [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0_f32]] {
            let far = (GAP + LENGTH / 2.0) * height;
            let half = if x == 0.0 { [thin, long] } else { [long, thin] };
            canvas.shapes.push(Shape::rect([at[0] + x * far, at[1] + y * far], half, color));
        }
    }
}
