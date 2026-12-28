//! Lists as fields of components and rows.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{FieldValue, Kind, Objects};

/// Values with commas between them, such as `3, 5, 8`. What would be read as something else
/// stands in quotes: `"Hello, you", Bye`.
impl<T: FieldValue> FieldValue for Vec<T> {
    const KIND: Kind = Kind::List(&T::KIND);

    fn to_text(&self, objects: &Objects) -> String {
        let items: Vec<String> = self.iter().map(|item| quoted(&item.to_text(objects))).collect();
        items.join(", ")
    }

    fn from_text(text: &str, objects: &Objects) -> Option<Vec<T>> {
        split(text)?.iter().map(|item| T::from_text(item, objects)).collect()
    }
}

/// An item the way it is written in a list.
pub fn quoted(item: &str) -> String {
    let is_plain = !item.is_empty() && item.trim() == item && !item.contains([',', '"']);
    if is_plain {
        return item.to_owned();
    }
    let mut text = String::from("\"");
    for letter in item.chars() {
        if ['"', '\\'].contains(&letter) {
            text.push('\\');
        }
        text.push(letter);
    }
    text.push('"');
    text
}

/// The items of a list, without their quotes. Nothing if a quote is not closed, or if there is
/// something between it and the next comma.
pub fn split(text: &str) -> Option<Vec<String>> {
    let mut items = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (item, after) = match rest.strip_prefix('"') {
            Some(inside) => {
                let (item, after) = until_quote(inside)?;
                let after = after.trim_start();
                (item, if after.is_empty() { None } else { Some(after.strip_prefix(',')?) })
            }
            None => match rest.split_once(',') {
                Some((item, after)) => (item.trim_end().to_owned(), Some(after)),
                None => (rest.to_owned(), None),
            },
        };
        items.push(item);
        // A comma at the end is one that somebody is still writing after.
        rest = after.unwrap_or_default().trim_start();
    }
    Some(items)
}

/// What is before the closing quote, and what comes after it.
fn until_quote(text: &str) -> Option<(String, &str)> {
    let mut item = String::new();
    let mut letters = text.char_indices();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '"' => return Some((item, &text[at + 1..])),
            '\\' => item.push(letters.next()?.1),
            letter => item.push(letter),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use lindworm_sim::{Fx, Vec2, fx, vec2};

    use super::*;

    #[test]
    fn lists_are_written_as_somebody_would_write_them() {
        let objects = Objects::new();
        let numbers = vec![fx!(1), fx!(2.5), fx!(-3)];
        assert_eq!(numbers.to_text(&objects), "1, 2.5, -3");
        assert_eq!(Vec::<Fx>::from_text(" 1,2.5 , -3, ", &objects), Some(numbers));
        assert_eq!(Vec::<Fx>::from_text("", &objects), Some(Vec::new()));
        assert_eq!(Vec::<Fx>::from_text("1, x", &objects), None);
        assert_eq!(Vec::<Fx>::from_text("1,, 2", &objects), None);
        let places: Vec<Vec2> = vec![vec2!(1, 2), vec2!(3, 4)];
        assert_eq!(places.to_text(&objects), "1 2, 3 4");
    }

    #[test]
    fn every_text_survives_a_list_also_one_inside_of_another() {
        let objects = Objects::new();
        let words = ["", " ", "a, b", "\"", "\\", "say \"no\"", "plain words", ",", "\\\""];
        let words: Vec<String> = words.map(|word| word.to_string()).to_vec();
        for from in 0..words.len() {
            for list in [vec![words[from].clone()], words[from..].to_vec()] {
                let text = list.to_text(&objects);
                assert_eq!(Vec::<String>::from_text(&text, &objects), Some(list.clone()), "{text}");
                let nested = vec![list.clone(), Vec::new(), list];
                let text = nested.to_text(&objects);
                assert_eq!(Vec::<Vec<String>>::from_text(&text, &objects), Some(nested), "{text}");
            }
        }
        assert_eq!(split("\"open"), None);
        assert_eq!(split("\"a\" b"), None);
    }
}
