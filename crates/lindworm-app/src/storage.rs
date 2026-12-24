//! Small texts that a program keeps from one start to the next: files in the folder
//! of the user, or what a browser remembers for a page.

#[cfg(not(target_family = "wasm"))]
use std::{env, fs, path::PathBuf};

/// Nothing if it was never saved.
#[cfg(not(target_family = "wasm"))]
pub fn load(program: &str, name: &str) -> Option<String> {
    fs::read_to_string(folder(program)?.join(name)).ok()
}

/// # Errors
///
/// If it cannot be written, with the reason.
#[cfg(not(target_family = "wasm"))]
pub fn save(program: &str, name: &str, text: &str) -> Result<(), String> {
    let folder = folder(program).ok_or("the user has no folder")?;
    let write = || {
        fs::create_dir_all(&folder)?;
        // A crash in the middle must not leave half of it.
        let new = folder.join(format!("{name}.new"));
        fs::write(&new, text)?;
        fs::rename(new, folder.join(name))
    };
    write().map_err(|error: std::io::Error| format!("{}: {error}", folder.display()))
}

/// Where programs keep what belongs to a user.
#[cfg(not(target_family = "wasm"))]
fn folder(program: &str) -> Option<PathBuf> {
    let path = |name: &str| env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let all = if cfg!(target_os = "windows") {
        path("APPDATA")
    } else {
        path("XDG_DATA_HOME").or_else(|| Some(path("HOME")?.join(".local/share")))
    };
    Some(all?.join(program))
}

#[cfg(target_family = "wasm")]
mod browser {
    use wasm_bindgen::JsValue;
    use wasm_bindgen::prelude::wasm_bindgen;

    #[wasm_bindgen]
    extern "C" {
        // Both fail if the browser is told to remember nothing.
        #[wasm_bindgen(catch, js_namespace = localStorage, js_name = getItem)]
        pub fn get(key: &str) -> Result<Option<String>, JsValue>;
        #[wasm_bindgen(catch, js_namespace = localStorage, js_name = setItem)]
        pub fn set(key: &str, text: &str) -> Result<(), JsValue>;
    }
}

/// Nothing if it was never saved.
#[cfg(target_family = "wasm")]
pub fn load(program: &str, name: &str) -> Option<String> {
    browser::get(&format!("{program}/{name}")).ok()?
}

/// # Errors
///
/// If the browser does not remember it.
#[cfg(target_family = "wasm")]
pub fn save(program: &str, name: &str, text: &str) -> Result<(), String> {
    let saved = browser::set(&format!("{program}/{name}"), text);
    saved.map_err(|_| "the browser does not remember anything for this page".to_owned())
}
