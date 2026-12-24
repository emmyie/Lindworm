use std::path::Path;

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
    let program = base64(&miniz_oxide::deflate::compress_to_vec_zlib(&program, 9));
    // The large parts come last, so that nothing in them is replaced.
    Ok(PAGE.replace("{title}", title).replace("{program}", &program).replace("{script}", &script))
}

/// The bytes as text, in the way that browsers can read with `atob`.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        // Three bytes make four letters of six bits.
        let byte = |place: usize| u32::from(part.get(place).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for place in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * place) & 63) as usize];
            text.push(if place <= part.len() { char::from(letter) } else { '=' });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_become_text_for_the_browser() {
        let texts = ["", "f", "fo", "foo", "foob"].map(|text| base64(text.as_bytes()));
        assert_eq!(texts, ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
        assert_eq!(base64(&[0xFF, 0xEF, 0xFE, 0x00]), "/+/+AA==");
    }
}
