//! What a game says to the player, and its translations.

use std::collections::HashSet;

use lindworm_world::{DataTable, Scene, SceneObject};

use crate::Change;
use crate::places::Places;

/// Finds every value that a change is going to put in place of another one, if there is a
/// translation of the old one.
pub fn changed_by(
    all: &Scene,
    scene: &str,
    change: &Change,
    places: &mut Places,
    found: &mut Vec<[String; 2]>,
) {
    let is_translated =
        |text: &str| all.languages.iter().any(|language| language.texts.contains_key(text));
    if all.languages.is_empty() {
        return;
    }
    let mut add = |old: Option<&str>, new: &str| {
        if let Some(old) = old.filter(|old| *old != new && !new.is_empty() && is_translated(old)) {
            found.push([old.to_owned(), new.to_owned()]);
        }
    };
    match change {
        Change::In { scene, changes } => {
            changes.iter().for_each(|change| changed_by(all, scene, change, places, found));
        }
        Change::SetField { object, component, field, value: Some(new) } => {
            let within = all.other(scene).unwrap_or(all);
            let object = places.of(scene, within, *object).and_then(|at| within.objects.get(at));
            let part = object.and_then(|object| object.part(component));
            add(part.and_then(|part| part.field(field)), new);
        }
        Change::SetTable { name, table: Some(new) } => {
            let Some(old) = all.table(name) else { return };
            for row in &new.rows {
                let Some(old) = old.row(&row.name) else { continue };
                row.fields.iter().for_each(|(field, value)| add(old.field(field), value));
            }
        }
        _ => {}
    }
}

/// Lets the translations of changed texts go along to the new ones, where somebody has to
/// look at them again. One stays if something else still says the old text, and a new text
/// that has a translation already keeps it.
pub fn carry(all: &Scene, changed: &[[String; 2]], code: &HashSet<String>) -> Vec<Change> {
    if changed.is_empty() {
        return Vec::new();
    }
    let said = said(all);
    let is_said = |text: &String| said.contains(text.as_str()) || code.contains(text);
    let mut changes = Vec::new();
    for old in &all.languages {
        let mut language = old.clone();
        for [text, new] in changed.iter().filter(|[_, new]| said.contains(new.as_str())) {
            if language.texts.contains_key(new) {
                continue;
            }
            let found = language.texts.get(text).cloned();
            if let Some(mut translated) = found {
                translated.must_check = true;
                language.texts.insert(new.clone(), translated);
                if !is_said(text) {
                    language.texts.remove(text);
                }
            }
        }
        if language != *old {
            changes.push(Change::SetLanguage { code: old.code.clone(), language: Some(language) });
        }
    }
    changes
}

/// Every value of all objects and tables, also those that are no texts.
fn said(all: &Scene) -> HashSet<&str> {
    fn of_object(object: &SceneObject) -> impl Iterator<Item = &str> {
        let fields = object.parts.iter().flat_map(|part| &part.fields);
        fields.map(|(_, value)| value.as_str())
    }
    fn of_table(table: &DataTable) -> impl Iterator<Item = &str> {
        table.rows.iter().flat_map(|row| row.fields.iter().map(|(_, value)| value.as_str()))
    }
    let others = all.others.iter().flat_map(|(_, scene)| &scene.objects);
    let objects = all.objects.iter().chain(others).flat_map(of_object);
    objects.chain(all.tables.iter().flat_map(of_table)).collect()
}

#[cfg(test)]
mod tests {
    use lindworm_world::{DataRow, Language, Translated};

    use super::*;
    use crate::Document;

    fn set(object: u32, value: &str) -> Change {
        let (component, field) = ("text".to_owned(), "text".to_owned());
        Change::SetField { object, component, field, value: Some(value.to_owned()) }
    }

    /// Two objects and a table that say something, and a language with these words.
    fn document(texts: &[(&str, &str)]) -> Document {
        let mut scene = Scene::parse(
            "lindworm-scene 1\n\nobject 00000001 A\n  text\n    text Play\n\n\
             object 00000002 B\n  text\n    text Play\n",
        )
        .unwrap();
        let mut dutch = Language::new("nl");
        for (text, words) in texts {
            let translated = Translated { words: (*words).to_owned(), must_check: false };
            dutch.texts.insert((*text).to_owned(), translated);
        }
        scene.languages.push(dutch);
        scene.tables.push(table("A bow"));
        Document::new(scene)
    }

    fn table(about: &str) -> DataTable {
        let fields = vec![("about".to_owned(), about.to_owned())];
        let row = DataRow { name: "bow".to_owned(), fields, ..DataRow::default() };
        DataTable { rows: vec![row], ..DataTable::new("weapons") }
    }

    fn words(document: &Document) -> Vec<String> {
        let show = |(text, translated): (&String, &Translated)| {
            let mark = if translated.must_check { "?" } else { "" };
            format!("{text}: {}{mark}", translated.words)
        };
        document.all().languages[0].texts.iter().map(show).collect()
    }

    #[test]
    fn a_translation_goes_along_when_a_text_changes() {
        let mut document = document(&[("Play", "Speel"), ("A bow", "Een boog")]);
        let before = document.all().clone();
        document.apply("Text", [set(1, "Go")]);
        // The other object still says it.
        assert_eq!(words(&document), ["A bow: Een boog", "Go: Speel?", "Play: Speel"]);
        document.apply("Text", [set(2, "Play on")]);
        assert_eq!(words(&document), ["A bow: Een boog", "Go: Speel?", "Play on: Speel?"]);
        let changed = Change::SetTable { name: "weapons".to_owned(), table: Some(table("A bow!")) };
        document.apply("Row", [changed]);
        assert_eq!(words(&document)[0], "A bow!: Een boog?");
        for _ in 0..3 {
            document.undo();
        }
        assert_eq!(*document.all(), before);
    }

    #[test]
    fn a_translation_that_is_needed_stays() {
        let mut document = document(&[("Play", "Speel"), ("Quit", "Stop")]);
        document.know_words_of_code(["Play".to_owned()].into());
        document.apply("Text", [set(1, "Quit"), set(2, "Begin")]);
        assert_eq!(words(&document), ["Begin: Speel?", "Play: Speel", "Quit: Stop"]);
    }

    #[test]
    fn letters_that_are_typed_one_by_one_take_it_along() {
        let mut document = document(&[("Play", "Speel")]);
        document.apply("Text", [set(2, "Other")]);
        for text in ["Play ", "Play o", "Play on"] {
            document.apply_during(7, "Text", [set(1, text)]);
        }
        assert!(words(&document).contains(&"Play on: Speel?".to_owned()));
        assert!(!words(&document).iter().any(|words| words.starts_with("Play o:")));
        document.undo();
        document.undo();
        assert_eq!(words(&document), ["Play: Speel"]);
    }
}
