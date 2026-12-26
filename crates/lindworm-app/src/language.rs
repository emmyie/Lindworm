//! Which languages the person at the computer reads.

/// Their codes, the best one first, such as `nl-BE` or `de_DE.UTF-8`. Empty if the computer
/// does not say.
pub fn languages() -> Vec<String> {
    let mut languages = asked();
    languages.retain(|language| !language.is_empty());
    languages
}

/// The names that programs look at for texts, the strongest one first. The first of them can
/// hold several languages.
#[cfg(not(any(target_family = "wasm", target_os = "windows")))]
fn asked() -> Vec<String> {
    let of = |name: &str| std::env::var(name).unwrap_or_default();
    in_order(&["LC_ALL", "LC_MESSAGES", "LANG"].map(of), &of("LANGUAGE"))
}

/// `several` only counts if a language is set at all.
#[cfg(not(any(target_family = "wasm", target_os = "windows")))]
fn in_order(single: &[String], several: &str) -> Vec<String> {
    let set = single.iter().find(|language| !language.is_empty());
    let Some(set) = set.filter(|set| !["C", "POSIX"].contains(&set.as_str())) else {
        return Vec::new();
    };
    several.split(':').map(str::to_owned).chain([set.clone()]).collect()
}

#[cfg(target_os = "windows")]
fn asked() -> Vec<String> {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    use windows::core::PWSTR;

    let (mut count, mut length) = (0, 0);
    // SAFETY: without a buffer, it only tells how long one has to be.
    let asked =
        unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length) };
    let mut names = vec![0u16; length as usize];
    if asked.is_err() || names.is_empty() {
        return Vec::new();
    }
    // SAFETY: the buffer has the length that it is told.
    let asked = unsafe {
        let names = Some(PWSTR(names.as_mut_ptr()));
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, names, &mut length)
    };
    if asked.is_err() {
        return Vec::new();
    }
    // Each ends with a zero.
    names.split(|letter| *letter == 0).map(String::from_utf16_lossy).collect()
}

#[cfg(target_family = "wasm")]
fn asked() -> Vec<String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::js_sys::Array;

    let languages = crate::browser::look_up(&["navigator", "languages"]);
    let languages = languages.dyn_into::<Array>().unwrap_or_default();
    languages.iter().filter_map(|language| language.as_string()).collect()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_languages_comes_first() {
        let single = |names: [&str; 3]| names.map(str::to_owned);
        let dutch = single(["", "", "nl_NL.UTF-8"]);
        assert_eq!(in_order(&dutch, ""), ["", "nl_NL.UTF-8"]);
        assert_eq!(in_order(&dutch, "fy:nl"), ["fy", "nl", "nl_NL.UTF-8"]);
        // A program that is told to be plain does not translate.
        assert!(in_order(&single(["C", "", "nl_NL.UTF-8"]), "nl").is_empty());
        assert!(in_order(&single(["", "", ""]), "nl").is_empty());
    }
}
