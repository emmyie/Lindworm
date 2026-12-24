//! Finds text in code, and the place where something is made.

use std::ops::Range;

/// Every place where `wanted` is. `exactly` tells large from small letters.
pub fn find(text: &str, wanted: &str, exactly: bool) -> Vec<Range<usize>> {
    if wanted.is_empty() {
        return Vec::new();
    }
    // Other letters could change their length.
    let (text, wanted) = if exactly {
        (text.into(), wanted.into())
    } else {
        (text.to_ascii_lowercase(), wanted.to_ascii_lowercase())
    };
    let found = text.match_indices(wanted.as_str());
    found.map(|(place, _)| place..place + wanted.len()).collect()
}

/// Where a struct, a function or something like it with this name is made.
pub fn definition(code: &str, name: &str) -> Option<Range<usize>> {
    const MAKERS: [&str; 7] = ["struct", "enum", "fn", "trait", "const", "static", "type"];
    let is_letter = |letter: char| letter.is_alphanumeric() || letter == '_';
    find(code, name, true).into_iter().find(|range| {
        let before = code[..range.start].trim_end();
        let line = before.rsplit('\n').next().unwrap_or_default();
        let maker = line.rsplit(|letter| !is_letter(letter)).next().unwrap_or_default();
        before.len() < range.start
            && MAKERS.contains(&maker)
            && !line.trim_start().starts_with("//")
            && !code[range.end..].starts_with(is_letter)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finding_ignores_capital_letters_if_wanted() {
        let starts = |text, wanted, exactly| {
            let found = find(text, wanted, exactly);
            found.into_iter().map(|range| range.start).collect::<Vec<usize>>()
        };
        assert_eq!(starts("Å Moth moth", "MOTH", false), [3, 8]);
        assert_eq!(starts("Å Moth moth", "moth", true), [8]);
        assert_eq!(starts("aaa", "aa", true), [0], "they do not overlap");
        assert!(starts("aaa", "", false).is_empty());
    }

    #[test]
    fn a_definition_is_not_a_use() {
        let code = "// fn fly is nice\nfly(); fn flying() {}\npub fn fly() {}\nstruct Moth;";
        assert_eq!(definition(code, "fly"), Some(47..50));
        assert_eq!(definition(code, "Moth").map(|range| range.start), Some(63));
        assert_eq!(definition(code, "nice"), None);
    }
}
