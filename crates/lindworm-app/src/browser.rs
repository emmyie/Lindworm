use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen_futures::js_sys::Reflect;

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

/// Follows names from the global object of the page.
pub fn look_up(names: &[&str]) -> JsValue {
    let global = wasm_bindgen_futures::js_sys::global().into();
    names.iter().fold(global, |object, name| {
        Reflect::get(&object, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
    })
}
