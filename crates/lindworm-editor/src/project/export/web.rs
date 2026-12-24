use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use wasm_bindgen_cli_support::Bindgen;

pub const TARGET: &str = "wasm32-unknown-unknown";

const PAGE: &str = include_str!("../../../template/page.html");

/// Puts a game into a single page, which also works without a web server.
pub fn page(program: &Path, title: &str) -> Result<String, String> {
    let mut bindgen = Bindgen::new();
    bindgen.input_path(program).typescript(false);
    // Names of functions, which only make it larger.
    bindgen.remove_name_section(true).remove_producers_section(true);
    let mut output = bindgen
        .no_modules(true)
        .and_then(|bindgen| bindgen.generate_output())
        .map_err(|error| format!("{error:#}"))?;
    // The browser would take this for the end of the script.
    let script = output.js().replace("</script", "<\\/script");
    let program = output.wasm_mut().emit_wasm();
    let program = BASE64_STANDARD.encode(miniz_oxide::deflate::compress_to_vec_zlib(&program, 9));
    // The large parts come last, so that nothing in them is replaced.
    Ok(PAGE.replace("{title}", title).replace("{program}", &program).replace("{script}", &script))
}
