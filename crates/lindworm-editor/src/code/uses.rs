//! Finds where code uses a module or a component, and renames it there.

use std::ops::Range;

use super::mentions::Texts;
use crate::names::ComponentNames;

/// The places in `code` that mean the module, or the component of the same name.
///
/// Other things may well have the same name, such as a field or a variable. They
/// are left out.
pub fn uses(code: &str, module: &str) -> Vec<Range<usize>> {
    let names = identifiers(code);
    let is_use = |place: usize| {
        let range: &Range<usize> = &names[place];
        if &code[range.clone()] != module {
            return false;
        }
        let before = code[..range.start].trim_end();
        let after = code[range.end..].trim_start();
        let word_before = place.checked_sub(1).map_or("", |last| &code[names[last].clone()]);
        let is_listed = || {
            let path = after.strip_prefix(':').map(str::trim_start);
            path.is_some_and(|path| path.starts_with(&format!("{module}::")))
        };
        after.starts_with("::") && !before.ends_with('.')
            || is_of_crate(before)
            || is_in_group(before)
            || word_before == "mod" && before.ends_with("mod")
            || word_before == "world" && before.ends_with("world.")
            || is_listed()
    };
    (0..names.len()).filter(|place| is_use(*place)).map(|place| names[place].clone()).collect()
}

fn is_of_crate(before: &str) -> bool {
    ["crate::", "super::"].iter().any(|path| before.ends_with(path))
}

/// Whether a name after `before` is one of several in `use crate::{...}`.
fn is_in_group(before: &str) -> bool {
    if !before.ends_with(['{', ',']) {
        return false;
    }
    let mut closed = 0;
    for (place, letter) in before.char_indices().rev() {
        match letter {
            ';' => return false,
            '}' => closed += 1,
            '{' if closed == 0 => return is_of_crate(before[..place].trim_end()),
            '{' => closed -= 1,
            _ => {}
        }
    }
    false
}

/// How many lines use the module.
pub fn count(code: &str, module: &str) -> usize {
    let mut lines: Vec<usize> =
        uses(code, module).iter().map(|range| code[..range.start].matches('\n').count()).collect();
    lines.dedup();
    lines.len()
}

/// Returns the new code if there was something to rename.
pub fn rename(code: &str, old: &ComponentNames, new: &ComponentNames) -> Option<String> {
    let mut places: Vec<(Range<usize>, &str)> =
        uses(code, &old.table).into_iter().map(|range| (range, new.table.as_str())).collect();
    let is_type = |range: &Range<usize>| code[range.clone()] == old.type_name;
    let types = identifiers(code).into_iter().filter(is_type);
    places.extend(types.map(|range| (range, new.type_name.as_str())));
    if places.is_empty() {
        return None;
    }
    places.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut code = code.to_owned();
    for (range, name) in places {
        code.replace_range(range, name);
    }
    Some(code)
}

/// Gives everything of one name another one, whatever it is. Returns the new code if
/// there was something to rename.
pub fn rename_word(code: &str, old: &str, new: &str) -> Option<String> {
    let mut renamed = code.to_owned();
    for range in identifiers(code).into_iter().rev().filter(|range| &code[range.clone()] == old) {
        renamed.replace_range(range, new);
    }
    (renamed != code).then_some(renamed)
}

/// Every name in the code, but not the words in comments and texts.
fn identifiers(code: &str) -> Vec<Range<usize>> {
    let code = Texts::of(code).code_only;
    let is_part = |letter: char| letter.is_alphanumeric() || letter == '_';
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(offset) = code[at..].find(is_part) {
        let from = at + offset;
        let length = code[from..].find(|letter| !is_part(letter));
        at = length.map_or(code.len(), |length| from + length);
        found.push(from..at);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_groups_are_renamed() {
        let old = ComponentNames::new("weight").unwrap();
        let new = ComponentNames::new("load").unwrap();
        for (code, expected) in [
            ("use crate::{World, weight};", "use crate::{World, load};"),
            ("use crate::{\n    weight, World,\n};", "use crate::{\n    load, World,\n};"),
            (
                "use crate::{waves::{self, Gate}, weight};",
                "use crate::{waves::{self, Gate}, load};",
            ),
            ("use super::weight;", "use super::load;"),
        ] {
            assert_eq!(rename(code, &old, &new).as_deref(), Some(expected));
        }
        for other in
            ["use other::{World, weight};", "use crate::{waves::{weight}};", "f(a, weight)"]
        {
            assert_eq!(rename(other, &old, &new), None, "{other}");
        }
    }

    #[test]
    fn only_the_component_is_renamed() {
        let old = ComponentNames::new("weight").unwrap();
        let new = ComponentNames::new("Heavy thing").unwrap();
        let code = "use crate::weight::Weight; // weight::Weight stays here
mod weight;
    weight: weight::Weight,
let weight = world.weight.get(id); body.weight = weight.amount;
pub struct Weight { pub weight: Fx, other: \"weight::\" }
crate::weight::update(world);
";
        let expected = "use crate::heavy_thing::HeavyThing; // weight::Weight stays here
mod heavy_thing;
    heavy_thing: heavy_thing::HeavyThing,
let weight = world.heavy_thing.get(id); body.weight = weight.amount;
pub struct HeavyThing { pub weight: Fx, other: \"weight::\" }
crate::heavy_thing::update(world);
";
        assert_eq!(rename(code, &old, &new).as_deref(), Some(expected));
        assert_eq!(count(code, "weight"), 5);
        assert_eq!(rename("let weight = 1;", &old, &new), None);
    }
}
