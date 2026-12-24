//! Reads controllers from the browser. It only shows one to the page after a button
//! on it was pressed.

use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};

use super::Gamepad;

#[wasm_bindgen]
extern "C" {
    /// Fails if the page may not see any, for example inside of another page.
    #[wasm_bindgen(catch, js_namespace = navigator, js_name = getGamepads)]
    fn get_gamepads() -> Result<Vec<JsValue>, JsValue>;

    #[wasm_bindgen(js_name = Object)]
    type Found;
    #[wasm_bindgen(method, getter)]
    fn id(this: &Found) -> String;
    #[wasm_bindgen(method, getter)]
    fn mapping(this: &Found) -> String;
    #[wasm_bindgen(method, getter)]
    fn axes(this: &Found) -> Vec<f64>;
    #[wasm_bindgen(method, getter)]
    fn buttons(this: &Found) -> Vec<JsValue>;

    #[wasm_bindgen(js_name = Object)]
    type Button;
    #[wasm_bindgen(method, getter)]
    fn pressed(this: &Button) -> bool;
}

#[derive(Default)]
pub struct Gamepads;

impl Gamepads {
    #[allow(clippy::unused_self, reason = "other systems have to remember something")]
    pub fn read(&mut self) -> Vec<Gamepad> {
        let places = get_gamepads().unwrap_or_default();
        let found = places.into_iter().filter(|place| place.is_object());
        // With any other mapping, nobody knows which button is where.
        let found = found.map(JsCast::unchecked_into::<Found>);
        found.filter(|found| found.mapping() == "standard").map(|found| gamepad(&found)).collect()
    }
}

fn gamepad(found: &Found) -> Gamepad {
    let mut buttons = 0;
    for (place, button) in found.buttons().into_iter().take(16).enumerate() {
        buttons |= u32::from(button.unchecked_into::<Button>().pressed()) << place;
    }
    let axes = found.axes();
    let axis = |place: usize| axes.get(place).map_or(0.0, |value| *value as f32);
    let sticks = [[axis(0), -axis(1)], [axis(2), -axis(3)]];
    Gamepad { name: found.id(), buttons, sticks }
}
