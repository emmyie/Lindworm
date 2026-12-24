use wasm_bindgen::prelude::wasm_bindgen;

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
