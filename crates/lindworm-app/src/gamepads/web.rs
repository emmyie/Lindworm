//! Reads controllers from the browser. It only shows one to the page after a button
//! on it was pressed.

use std::collections::BTreeMap;

use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::js_sys::{Object, Reflect};

use web_time::Instant;

use super::{Gamepad, LONGEST_RUMBLE, Rumble, Rumbles, strength_for};

#[wasm_bindgen]
extern "C" {
    /// Fails if the page may not see any, for example inside of another page.
    #[wasm_bindgen(catch, js_namespace = navigator, js_name = getGamepads)]
    fn get_gamepads() -> Result<Vec<JsValue>, JsValue>;

    #[wasm_bindgen(js_name = Object)]
    type Found;
    #[wasm_bindgen(method, getter)]
    fn index(this: &Found) -> u32;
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
    /// By their place in the browser.
    rumble: BTreeMap<u32, Rumble>,
}

impl Gamepads {
    #[allow(clippy::unused_self, reason = "other systems have to remember something")]
    pub fn read(&mut self) -> Vec<Gamepad> {
        found().map(|found| gamepad(&found)).collect()
    }

    /// Call it once per frame.
    pub fn rumble(&mut self, all: &Rumbles) {
        if all.is_empty() && self.rumble.is_empty() {
            // Asking for the controllers takes a while.
            return;
        }
        for found in found() {
            let strength = strength_for(found.index(), all);
            let rumble = self.rumble.entry(found.index()).or_default();
            if rumble.has_to_tell(strength, Instant::now()) {
                shake(&found, strength);
            }
        }
    }
}

fn shake(found: &Found, strength: [f32; 2]) {
    let Some(motors) = found.motors() else { return };
    let effect = Object::new();
    let milliseconds = LONGEST_RUMBLE.as_millis() as f64;
    let [strong, weak] = strength.map(f64::from);
    for (name, value) in
        [("duration", milliseconds), ("strongMagnitude", strong), ("weakMagnitude", weak)]
    {
        // This only fails for an object that is locked.
        drop(Reflect::set(&effect, &name.into(), &value.into()));
    }
    // One that cannot shake is no reason to stop anything.
    drop(motors.play("dual-rumble", &effect));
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
    let can_shake = found.motors().is_some();
    Gamepad { id: found.index(), name: found.id(), buttons, sticks, can_shake }
}
