use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::js_sys::{Reflect, Uint8Array};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console)]
    fn error(text: &str);
}

/// Writes panics to the console of the browser. Without this, it only says that
/// something unreachable was reached.
pub fn show_panics() {
    std::panic::set_hook(Box::new(|panic| error(&panic.to_string())));
}

/// The bytes that the page of an export has under this name, if it has any.
pub fn page_bytes(name: &str) -> Option<Vec<u8>> {
    look_up(&[name]).dyn_into::<Uint8Array>().ok().map(|bytes| bytes.to_vec())
}

/// Follows names from the global object of the page.
pub fn look_up(names: &[&str]) -> JsValue {
    let global = wasm_bindgen_futures::js_sys::global().into();
    names.iter().fold(global, |object, name| {
        Reflect::get(&object, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
    })
}
