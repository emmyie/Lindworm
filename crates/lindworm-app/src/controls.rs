use std::collections::HashSet;
use std::path::PathBuf;

use crate::gamepads::Gamepads;
use crate::quality::Fill;
use crate::{FrameTimes, Gamepad, PadButton, Quality};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, KeyCode, PhysicalKey};
use winit::window::CursorIcon;

/// Touchpads scroll by pixels instead of lines.
const PIXELS_PER_LINE: f32 = 20.0;

/// Which keys and buttons are held, and where the mouse points.
#[derive(Default)]
pub struct Controls {
    keys: HashSet<KeyCode>,
    buttons: HashSet<MouseButton>,
    pressed: HashSet<KeyCode>,
    typed: HashSet<KeyCode>,
    clicked: HashSet<MouseButton>,
    /// Every controller that is connected.
    pub gamepads: Vec<Gamepad>,
    readable: Gamepads,
    /// Another window has the focus.
    is_away: bool,
    /// The characters typed since the last frame.
    pub text: String,
    /// The keys typed since the last frame, by what is printed on them.
    letters: Vec<char>,
    /// Files that were dragged into the window since the last frame.
    pub dropped_files: Vec<PathBuf>,
    /// Lines scrolled since the last frame. Positive is up.
    pub scrolled: f32,
    /// The mouse position in pixels, from the top left of the window. While the program
    /// has the mouse, it moves this itself, and the arrow comes back there.
    pub mouse_pixels: [f32; 2],
    /// Where the mouse was when a button last went down. It can have moved on
    /// since then, before the next frame.
    pub click_pixels: [f32; 2],
    /// What the mouse pointer looks like. Resets every frame.
    pub cursor: CursorIcon,
    /// The last two as the system gives them, which can be in smaller pixels.
    pointer: [f32; 2],
    click: [f32; 2],
    /// Set it to have the mouse for this window alone, without an arrow.
    pub takes_mouse: bool,
    /// Whether that worked. In a browser it never does.
    pub(crate) has_mouse: bool,
    /// Whether the system tells every movement twice, as X11 does while it keeps the
    /// mouse inside of a window.
    pub(crate) hears_twice: bool,
    /// A movement whose second telling is still missing.
    heard_once: Option<[f64; 2]>,
    /// How far the mouse was moved since the last frame while the program has it, also
    /// past the edges of the window.
    pub mouse_way: [f32; 2],
    /// Set it to fill the whole screen.
    pub full_screen: bool,
    /// Set it for one frame to give the window this width and height in pixels.
    pub wanted_size: Option<[u32; 2]>,
    /// Set it to have the next pictures drawn and shown in another way.
    pub quality: Quality,
    /// Set it to show no more pictures than this in a second. With 0, there is no cap.
    pub fps_cap: u32,
    /// The same while another window is in front, if that is lower.
    pub background_fps_cap: u32,
    /// How long the last frame took.
    pub times: FrameTimes,
    /// Set it to also learn what the graphics card does. That costs a little.
    pub wants_times: bool,
    /// Set it for one frame to shake controllers: the number of each one, and how strongly its
    /// strong and its weak motor shake, from 0 to 1.
    pub rumble: Vec<(u32, [f32; 2])>,
    /// Set it to close the window after this frame.
    pub quit: bool,
    /// How wide and high a picture can be that the graphics card holds, or 0 if nobody
    /// knows yet. Letters of a game may take up that much.
    pub largest_picture: u32,
}

impl Controls {
    /// Keys are named by their place on a US keyboard, so WASD stays in the
    /// same spot on every layout.
    /// Whether any key or button of the mouse is down.
    pub(crate) fn is_holding(&self) -> bool {
        !self.keys.is_empty() || !self.buttons.is_empty()
    }

    pub fn key(&self, key: KeyCode) -> bool {
        self.keys.contains(&key)
    }

    pub fn button(&self, button: MouseButton) -> bool {
        self.buttons.contains(&button)
    }

    /// Whether the key went down since the last frame.
    pub fn pressed(&self, key: KeyCode) -> bool {
        self.pressed.contains(&key)
    }

    /// As if the key went down and up again since the last frame, for tests.
    pub fn tap(&mut self, key: KeyCode) {
        self.pressed.insert(key);
    }

    /// Like [`Controls::pressed`], but repeats while the key is held.
    pub fn typed(&self, key: KeyCode) -> bool {
        self.typed.contains(&key)
    }

    /// Like [`Controls::typed`], but the letters that the user's keyboard layout has
    /// on the keys. Use them for shortcuts such as Ctrl Z.
    pub fn letters(&self) -> &[char] {
        &self.letters
    }

    /// Whether Ctrl is held.
    pub fn command(&self) -> bool {
        self.key(KeyCode::ControlLeft) || self.key(KeyCode::ControlRight)
    }

    pub fn shift(&self) -> bool {
        self.key(KeyCode::ShiftLeft) || self.key(KeyCode::ShiftRight)
    }

    pub fn alt(&self) -> bool {
        self.key(KeyCode::AltLeft) || self.key(KeyCode::AltRight)
    }

    /// Whether the button went down since the last frame.
    pub fn clicked(&self, button: MouseButton) -> bool {
        self.clicked.contains(&button)
    }

    /// Whether the button is down on any controller.
    pub fn pad_button(&self, button: PadButton) -> bool {
        self.gamepads.iter().any(|gamepad| gamepad.holds(button))
    }

    /// Reads the controllers. Systems also tell about them while another window has
    /// the focus, which is not meant for this one then.
    pub(crate) fn begin_frame(&mut self, fill: Fill) {
        self.mouse_pixels = fill.inner(self.pointer);
        self.click_pixels = fill.inner(self.click);
        self.mouse_way = self.mouse_way.map(|way| way * fill.shrink());
        self.gamepads = self.readable.read();
        if self.is_away {
            self.gamepads.iter_mut().for_each(Gamepad::let_go);
        }
    }

    pub(crate) fn handle(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    set(&mut self.keys, key, event.state);
                    if event.state == ElementState::Pressed {
                        let text = event.text.as_deref().unwrap_or("");
                        self.text.extend(text.chars().filter(|letter| !letter.is_control()));
                        if let Key::Character(text) = &event.logical_key {
                            self.letters.extend(text.chars().flat_map(char::to_lowercase));
                        }
                        self.typed.insert(key);
                        if !event.repeat {
                            self.pressed.insert(key);
                        }
                    }
                }
            }
            WindowEvent::MouseInput { button, state, .. } => {
                set(&mut self.buttons, *button, *state);
                if *state == ElementState::Pressed {
                    self.clicked.insert(*button);
                    self.click = self.pointer;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.scrolled += match delta {
                    MouseScrollDelta::LineDelta(_, lines) => *lines,
                    MouseScrollDelta::PixelDelta(pixels) => pixels.y as f32 / PIXELS_PER_LINE,
                };
            }
            // Some systems still move their arrow, although nobody sees it.
            WindowEvent::CursorMoved { position, .. } if !self.has_mouse => {
                self.pointer = [position.x as f32, position.y as f32];
            }
            WindowEvent::DroppedFile(path) => self.dropped_files.push(path.clone()),
            // A key that is let go while another window has the focus is not reported.
            WindowEvent::Focused(false) => {
                self.is_away = true;
                self.keys.clear();
                self.buttons.clear();
            }
            WindowEvent::Focused(true) => self.is_away = false,
            _ => {}
        }
    }

    /// The window has another width and height. The arrow of the system does not move with
    /// that, so its place stays the same, unless the window moved below it without a word
    /// (`is_place_lost`). Until the next movement, it is then best to stay on the same spot
    /// of the picture, so that another click does the same again. A program that has the
    /// mouse for itself also wants to go on pointing at the same spot.
    pub(crate) fn resize(&mut self, from: [u32; 2], to: [u32; 2], is_place_lost: bool) {
        if !(is_place_lost || self.has_mouse) {
            return;
        }
        for axis in [0, 1] {
            let growth = to[axis] as f32 / from[axis] as f32;
            self.pointer[axis] *= growth;
            self.click[axis] *= growth;
        }
    }

    /// The mouse was moved, by this much of its own units.
    pub(crate) fn move_mouse(&mut self, [x, y]: [f64; 2], scale: f64) {
        if !self.has_mouse {
            self.heard_once = None;
            return;
        }
        if self.hears_twice {
            if self.heard_once.take() == Some([x, y]) {
                return;
            }
            self.heard_once = Some([x, y]);
        }
        self.mouse_way[0] += (x * scale) as f32;
        self.mouse_way[1] += (y * scale) as f32;
    }

    /// Whether the program wants the mouse, and the window is in front.
    pub(crate) fn may_take_mouse(&self) -> bool {
        self.takes_mouse && !self.is_away
    }

    /// Whether another window is in front of this one.
    pub(crate) fn is_away(&self) -> bool {
        self.is_away
    }

    /// The cap that counts now, or 0.
    pub fn current_cap(&self) -> u32 {
        match (self.fps_cap, self.background_fps_cap) {
            (cap, behind) if behind == 0 || !self.is_away => cap,
            (0, behind) => behind,
            (cap, behind) => cap.min(behind),
        }
    }

    /// Whether the program has the mouse for itself now. If not, [`Controls::mouse_way`]
    /// stays 0.
    pub fn has_mouse(&self) -> bool {
        self.has_mouse
    }

    /// Where the system should show its arrow again, in pixels of the window.
    pub(crate) fn pointer(&self) -> [f32; 2] {
        self.pointer
    }

    /// Forgets what only counts for one frame.
    pub(crate) fn end_frame(&mut self, fill: Fill) {
        if self.has_mouse {
            self.pointer = fill.outer(self.mouse_pixels);
        }
        let strength = std::mem::take(&mut self.rumble);
        self.readable.rumble(if self.is_away { &[] } else { &strength });
        self.mouse_way = [0.0; 2];
        self.pressed.clear();
        self.typed.clear();
        self.clicked.clear();
        self.text.clear();
        self.letters.clear();
        self.dropped_files.clear();
        self.cursor = CursorIcon::Default;
        self.scrolled = 0.0;
    }
}

fn set<T: Eq + std::hash::Hash>(held: &mut HashSet<T>, item: T, state: ElementState) {
    match state {
        ElementState::Pressed => held.insert(item),
        ElementState::Released => held.remove(&item),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture that is as large as the window.
    fn same() -> Fill {
        Fill::new(&Quality::default(), [1280, 720])
    }

    #[test]
    fn movements_that_are_told_twice_count_once() {
        let mut controls = Controls { has_mouse: true, hears_twice: true, ..Controls::default() };
        controls.begin_frame(same());
        // The first two are the same movement, made twice.
        for way in [3.0, 3.0, -1.0] {
            controls.move_mouse([way, 0.0], 1.0);
            controls.move_mouse([way, 0.0], 1.0);
        }
        assert_eq!(controls.mouse_way, [5.0, 0.0]);

        controls.end_frame(same());
        controls.hears_twice = false;
        controls.move_mouse([3.0, 0.0], 2.0);
        controls.move_mouse([3.0, 0.0], 2.0);
        assert_eq!(controls.mouse_way, [12.0, 0.0]);
    }

    /// On Wayland, a click without another movement once hit something else after the window
    /// got larger, and a crosshair jumped everywhere.
    #[test]
    fn the_mouse_stays_on_its_spot_when_the_window_changes() {
        let place = |has_mouse, is_place_lost| {
            let mut controls = Controls { pointer: [640.0, 180.0], ..Controls::default() };
            controls.click = controls.pointer;
            controls.has_mouse = has_mouse;
            controls.resize([1280, 720], [2560, 1440], is_place_lost);
            controls.begin_frame(same());
            assert_eq!(controls.click_pixels, controls.mouse_pixels);
            controls.mouse_pixels
        };
        assert_eq!(place(false, true), [1280.0, 360.0], "nobody knows where the arrow is");
        assert_eq!(place(true, false), [1280.0, 360.0], "a crosshair");
        assert_eq!(place(false, false), [640.0, 180.0], "the arrow did not move");
    }

    /// The picture is drawn with half of the pixels, so that places in it are half as far.
    #[test]
    fn places_fit_a_smaller_picture() {
        let half = Fill::new(&Quality { rows: 360, ..Quality::default() }, [1280, 720]);
        let mut controls = Controls { pointer: [800.0, 600.0], ..Controls::default() };
        controls.begin_frame(half);
        assert_eq!(controls.mouse_pixels, [400.0, 300.0]);
        controls.has_mouse = true;
        controls.move_mouse([20.0, 0.0], 1.0);
        controls.begin_frame(half);
        assert_eq!(controls.mouse_way, [10.0, 0.0]);
        controls.mouse_pixels[0] += controls.mouse_way[0];
        controls.end_frame(half);
        assert_eq!(controls.pointer(), [820.0, 600.0]);
    }

    #[test]
    fn a_window_behind_another_one_can_have_a_lower_cap() {
        let cap = |fps_cap, background_fps_cap, is_away| {
            Controls { fps_cap, background_fps_cap, is_away, ..Controls::default() }.current_cap()
        };
        assert_eq!([cap(0, 0, true), cap(60, 0, true), cap(60, 10, false)], [0, 60, 60]);
        assert_eq!([cap(0, 10, true), cap(60, 10, true), cap(5, 10, true)], [10, 10, 5]);
    }
}
