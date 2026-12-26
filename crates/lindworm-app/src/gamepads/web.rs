//! Reads controllers from the browser. It only shows one to the page after a button
//! on it was pressed.

use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::js_sys::{Object, Reflect};

use web_time::Instant;

use super::{Gamepad, LONGEST_RUMBLE, Rumble};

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

    /// Not every browser has it.
    #[wasm_bindgen(method, getter, js_name = vibrationActuator)]
    fn motors(this: &Found) -> Option<Motors>;

    #[wasm_bindgen(js_name = Object)]
    type Motors;
    #[wasm_bindgen(method, catch, js_name = playEffect)]
    fn play(this: &Motors, kind: &str, effect: &Object) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_name = Object)]
    type Button;
    #[wasm_bindgen(method, getter)]
    fn pressed(this: &Button) -> bool;
}

#[derive(Default)]
pub struct Gamepads {
    rumble: Rumble,
}

impl Gamepads {
    #[allow(clippy::unused_self, reason = "other systems have to remember something")]
    pub fn read(&mut self) -> Vec<Gamepad> {
        found().map(|found| gamepad(&found)).collect()
    }

    /// Shakes all controllers, with their strong and their weak motor from 0 to 1. Call it once
    /// per frame.
    pub fn rumble(&mut self, strength: [f32; 2]) {
        if !self.rumble.has_to_tell(strength, Instant::now()) {
            return;
        }
        let effect = Object::new();
        let milliseconds = LONGEST_RUMBLE.as_millis() as f64;
        let [strong, weak] = strength.map(f64::from);
        for (name, value) in
            [("duration", milliseconds), ("strongMagnitude", strong), ("weakMagnitude", weak)]
        {
            // This only fails for an object that is locked.
            drop(Reflect::set(&effect, &name.into(), &value.into()));
        }
        for motors in found().filter_map(|found| found.motors()) {
            // One that cannot shake is no reason to stop anything.
            drop(motors.play("dual-rumble", &effect));
        }
    }
}

/// Every controller that the page can see.
fn found() -> impl Iterator<Item = Found> {
    let places = get_gamepads().unwrap_or_default();
    let found = places.into_iter().filter(|place| place.is_object());
    // With any other mapping, nobody knows which button is where.
    found.map(JsCast::unchecked_into::<Found>).filter(|found| found.mapping() == "standard")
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
