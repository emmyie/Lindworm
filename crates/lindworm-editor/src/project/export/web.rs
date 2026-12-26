use std::path::Path;

use lindworm_player::icon_file;
use wasm_bindgen_cli_support::Bindgen;

use super::about::About;

pub const TARGET: &str = "wasm32-unknown-unknown";

const PAGE: &str = include_str!("../../../template/page.html");

/// Puts a game into a single page, which also works without a web server. `land` has the
/// regions of its levels, or nothing.
pub fn page(program: &Path, about: &About, land: &[u8]) -> Result<String, String> {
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
    Ok(PAGE
        .replace("{title}", &escape(&about.title))
        .replace("{icon}", &icon(about)?)
        .replace("{program}", &program)
        .replace("{land}", &base64(land))
        .replace("{script}", &script))
}

/// The icon as an address that has all of the picture in it. Without one, an address with
/// nothing in it keeps browsers from asking the server for a file.
fn icon(about: &About) -> Result<String, String> {
    const SIDE: u32 = 64;
    let file = about.icon(SIDE).map(|icon| icon_file(&icon)).transpose()?;
    let file = file.map(|file| format!("data:image/png;base64,{}", base64(&file)));
    Ok(file.unwrap_or_else(|| "data:,".to_owned()))
}

/// Any text in a way that is only text on a page. The template has names in braces.
fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for letter in text.chars() {
        match letter {
            '&' | '<' | '>' | '"' | '{' | '}' => {
                escaped.push_str(&format!("&#{};", u32::from(letter)));
            }
            letter => escaped.push(letter),
        }
    }
    escaped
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
    fn a_title_cannot_change_the_page() {
        assert_eq!(escape("Ants & \u{fc}bel"), "Ants &#38; \u{fc}bel");
        assert_eq!(escape("</title>{script}"), "&#60;/title&#62;&#123;script&#125;");
    }

    #[test]
    fn bytes_become_text_for_the_browser() {
        let texts = ["", "f", "fo", "foo", "foob"].map(|text| base64(text.as_bytes()));
        assert_eq!(texts, ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
        assert_eq!(base64(&[0xFF, 0xEF, 0xFE, 0x00]), "/+/+AA==");
    }
}
