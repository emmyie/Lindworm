//! What the game says, and what that is in other languages.

mod unseen;

use std::collections::HashMap;

use lindworm_document::Change;
use lindworm_link::{ComponentInfo, FieldInfo, FieldKind};
use lindworm_world::{
    Language, MAIN, Piece, Scene, SceneObject, Translated, is_language_code, pieces, split_list,
};

use crate::code::mentions::CodeMentions;
use crate::project::LANGUAGES;
use crate::tables::{cell, cells, value_of};
use crate::used::Place;
use crate::workspace::Workspace;
use unseen::Unseen;

/// The column of a sheet with what the game says in its own language.
const TEXT: &str = "text";

/// The code of the language that a file is about.
pub fn language_code(path: &str) -> Option<&str> {
    path.strip_prefix(LANGUAGES)?.strip_prefix('/')?.strip_suffix(".language")
}

/// Something that a player can read.
#[derive(Clone, PartialEq, Debug)]
pub struct Said {
    pub text: String,
    /// Where it is. The title of the game is nowhere else.
    pub places: Vec<Place>,
    /// Only a translation has it, and nothing says it any more.
    pub is_lost: bool,
}

/// Everything that the game says, in the order in which it is found: in the scenes, the
/// tables, the title and the code. After that comes what only a translation knows.
pub fn texts(
    all: &Scene,
    components: &[ComponentInfo],
    tables: &[ComponentInfo],
    code: &CodeMentions,
) -> Vec<Said> {
    let mut found = Found::default();
    let known: HashMap<&str, &ComponentInfo> =
        components.iter().map(|info| (info.name.as_str(), info)).collect();
    let others = all.others.iter().map(|(name, scene)| (name.as_str(), scene));
    let unseen = Unseen::new(all, code);
    for (name, scene) in std::iter::once((MAIN, all)).chain(others) {
        let filled = Unseen::filled(scene);
        for object in &scene.objects {
            let is_filled = filled.contains(&object.id);
            let is_seen = |[component, field]: [&str; 2]| {
                let is_there = !is_filled || component != "text";
                is_there && !unseen.hides(name, object, [component, field])
            };
            for text in texts_of(object, &known, &is_seen) {
                found.add(&text, Some(Place::Object(name.to_owned(), object.id)));
            }
        }
    }
    for table in &all.tables {
        let Some(info) = tables.iter().find(|info| info.name == table.name) else { continue };
        for row in &table.rows {
            for field in info.fields.iter().filter(|field| is_text(&field.kind)) {
                for text in in_value(&field.kind, value_of(table, row, field)) {
                    found.add(&text, Some(Place::Row(table.name.clone(), row.name.clone())));
                }
            }
        }
    }
    found.add(&all.game.title, None);
    for (file, said) in code.said() {
        found.add(&said.words, Some(Place::Code(file.to_owned(), said.line, said.column)));
    }
    let translated = all.languages.iter().flat_map(|language| language.texts.keys());
    for text in translated {
        // Code can put it together in a way that the editor does not understand.
        found.add_lost(text, !code.has_text(text));
    }
    found.said
}

/// Every text once, in the order in which they came.
#[derive(Default)]
struct Found {
    said: Vec<Said>,
    /// Where in the list each one is.
    known: HashMap<String, usize>,
}

impl Found {
    fn add(&mut self, text: &str, place: Option<Place>) {
        if !has_words(text) {
            return;
        }
        let said = self.entry(text);
        said.places.extend(place.filter(|place| !said.places.contains(place)));
    }

    fn add_lost(&mut self, text: &str, is_lost: bool) {
        if !self.known.contains_key(text) {
            self.entry(text).is_lost = is_lost;
        }
    }

    fn entry(&mut self, text: &str) -> &mut Said {
        let place = *self.known.entry(text.to_owned()).or_insert_with(|| {
            let (text, places) = (text.to_owned(), Vec::new());
            self.said.push(Said { text, places, is_lost: false });
            self.said.len() - 1
        });
        &mut self.said[place]
    }
}

/// Numbers, pictures and keys are the same in every language.
fn has_words(text: &str) -> bool {
    pieces(text).iter().any(|piece| match piece {
        Piece::Letters(letters) => letters.contains(char::is_alphabetic),
        _ => false,
    })
}

fn is_text(kind: &FieldKind) -> bool {
    match kind {
        FieldKind::Text => true,
        FieldKind::List(inner) => is_text(inner),
        _ => false,
    }
}

fn texts_of(
    object: &SceneObject,
    known: &HashMap<&str, &ComponentInfo>,
    is_seen: &dyn Fn([&str; 2]) -> bool,
) -> Vec<String> {
    let mut texts = Vec::new();
    for part in &object.parts {
        let Some(info) = known.get(part.component.as_str()) else { continue };
        for field in info.fields.iter().filter(|field| is_text(&field.kind)) {
            // A copy says what is in its own scene. An empty text is filled by rules or by a
            // button.
            let has_default = object.from.is_none() && info.name != "text";
            let default = has_default.then_some(field.default.as_str());
            let Some(value) = part.field(&field.name).or(default) else { continue };
            let names = [info.name.as_str(), field.name.as_str()];
            if !is_seen(names) {
                continue;
            }
            if names == ["picker", "choices"] {
                texts.extend(value.split(',').map(|choice| choice.trim().to_owned()));
            } else {
                texts.extend(in_value(&field.kind, value));
            }
        }
    }
    texts
}

fn in_value(kind: &FieldKind, value: &str) -> Vec<String> {
    match kind {
        FieldKind::List(inner) => {
            let items = split_list(value).unwrap_or_default();
            items.iter().flat_map(|item| in_value(inner, item)).collect()
        }
        _ => vec![value.to_owned()],
    }
}

/// Whether a text still needs somebody in a language.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum State {
    Missing,
    /// The text was changed since, and the words may not fit any more.
    Check,
    Done,
}

pub fn state(language: &Language, text: &str) -> State {
    match language.texts.get(text) {
        Some(translated) if translated.words.is_empty() => State::Missing,
        Some(translated) if translated.must_check => State::Check,
        Some(_) => State::Done,
        None => State::Missing,
    }
}

/// How many texts are missing in a language, and how many have to be checked.
pub fn open_texts(language: &Language, texts: &[Said]) -> [usize; 2] {
    let states = texts.iter().filter(|said| !said.is_lost).map(|said| state(language, &said.text));
    states.fold([0, 0], |[missing, check], state| match state {
        State::Missing => [missing + 1, check],
        State::Check => [missing, check + 1],
        State::Done => [missing, check],
    })
}

/// Lets texts and their translations follow what is in their braces to a new name, such as
/// `{jump}` or `{coin.png}`. Objects are not among them.
pub fn renaming_in_braces(
    all: &Scene,
    tables: &[ComponentInfo],
    renamed: impl Fn(&str) -> String,
) -> Vec<Change> {
    let mut changes = Vec::new();
    for old in &all.tables {
        let Some(info) = tables.iter().find(|info| info.name == old.name) else { continue };
        let is_text = |name: &str| {
            info.fields.iter().any(|field: &FieldInfo| field.name == name && is_text(&field.kind))
        };
        let mut table = old.clone();
        let fields = table.rows.iter_mut().flat_map(|row| &mut row.fields);
        for (_, value) in fields.filter(|(field, _)| is_text(field)) {
            *value = renamed(value);
        }
        if table != *old {
            changes.push(Change::SetTable { name: old.name.clone(), table: Some(table) });
        }
    }
    for old in &all.languages {
        let texts = old.texts.iter().map(|(text, translated)| {
            let words = renamed(&translated.words);
            (renamed(text), Translated { words, ..translated.clone() })
        });
        let language = Language { texts: texts.collect(), code: old.code.clone() };
        if language != *old {
            changes.push(Change::SetLanguage { code: old.code.clone(), language: Some(language) });
        }
    }
    changes
}

impl Workspace {
    pub fn texts(&self) -> Vec<Said> {
        let all = self.document.all();
        texts(all, self.components(), self.tables(), &self.code_mentions)
    }

    /// Changes something as long as [`Workspace::texts`] stays the same.
    pub fn texts_version(&self) -> [u64; 3] {
        let known = self.components().len() + self.tables().len();
        [self.document.revision(), self.code_mentions.version(), known as u64]
    }

    /// The code of the language that the scene and new runs are shown in.
    pub fn shown_language(&self) -> &str {
        let all = self.document.all();
        let shown = all.languages().find(|code| *code == self.view.language);
        shown.unwrap_or(&all.game.language)
    }

    pub fn show_language(&mut self, code: &str) {
        code.clone_into(&mut self.view.language);
        self.look_again();
    }

    pub fn add_language(&mut self, code: &str) {
        let (code, language) = (code.to_owned(), Some(Language::new(code)));
        let step = format!("Add {}", Language::name(&code));
        self.apply(&step, vec![Change::SetLanguage { code, language }], None);
    }

    pub fn remove_language(&mut self, code: &str) {
        let step = format!("Remove {}", Language::name(code));
        let change = Change::SetLanguage { code: code.to_owned(), language: None };
        self.apply(&step, vec![change], None);
    }

    /// Changes the words of some languages, or of all if none is named.
    fn change_languages(&mut self, step: &str, code: Option<&str>, change: impl Fn(&mut Language)) {
        let languages = self.document.all().languages.iter();
        let wanted = languages.filter(|language| code.is_none_or(|code| code == language.code));
        let changes = wanted.map(|language| {
            let mut language = language.clone();
            change(&mut language);
            Change::SetLanguage { code: language.code.clone(), language: Some(language) }
        });
        let changes = changes.collect();
        self.apply(step, changes, None);
    }

    /// Says a text in another language. Without words, it is missing there.
    pub fn translate(&mut self, code: &str, text: &str, words: &str) {
        let step = format!("Translate into {}", Language::name(code));
        self.change_languages(&step, Some(code), |language| put(language, text, words));
    }

    /// The words of a text that was changed fit as they are.
    pub fn accept_words(&mut self, code: &str, text: &str) {
        self.change_languages("Keep a translation", Some(code), |language| {
            if let Some(translated) = language.texts.get_mut(text) {
                translated.must_check = false;
            }
        });
    }

    /// Removes what nothing says any more from all languages.
    pub fn forget_texts(&mut self, texts: &[String]) {
        let step = if texts.len() == 1 { "Remove a translation" } else { "Remove translations" };
        self.change_languages(step, None, |language| {
            language.texts.retain(|text, _| !texts.contains(text));
        });
    }

    /// Gives the translations of a text that is gone to another one, where it has none.
    pub fn give_words_to(&mut self, old: &str, new: &str) {
        self.change_languages("Use a translation for another text", None, |language| {
            if state(language, new) != State::Missing {
                return;
            }
            let Some(mut translated) = language.texts.remove(old) else { return };
            translated.must_check = true;
            language.texts.insert(new.to_owned(), translated);
        });
    }

    /// Takes words from a sheet. See [`from_sheet`].
    pub fn paste_words(&mut self, sheet: &str) -> Result<usize, String> {
        let (changed, count) = from_sheet(sheet, self.document.all())?;
        let changes = changed.into_iter().map(|language| Change::SetLanguage {
            code: language.code.clone(),
            language: Some(language),
        });
        self.apply("Paste translations", changes.collect(), None);
        Ok(count)
    }
}

/// Without words, the text is not translated.
pub fn put(language: &mut Language, text: &str, words: &str) {
    if words.is_empty() {
        language.texts.remove(text);
    } else {
        let translated = Translated { words: words.to_owned(), must_check: false };
        language.texts.insert(text.to_owned(), translated);
    }
}

/// All texts with all their translations, for a spreadsheet. The first line has the codes of
/// the languages.
pub fn to_sheet(texts: &[Said], all: &Scene) -> String {
    let codes = all.languages.iter().map(|language| cell(&language.code));
    let mut lines: Vec<Vec<String>> = vec![[TEXT.to_owned()].into_iter().chain(codes).collect()];
    for said in texts.iter().filter(|said| !said.is_lost) {
        let words = all.languages.iter().map(|language| {
            let translated = language.texts.get(&said.text);
            cell(translated.map_or("", |translated| &translated.words))
        });
        lines.push([cell(&said.text)].into_iter().chain(words).collect());
    }
    lines.iter().map(|cells| cells.join("\t") + "\n").collect()
}

/// The languages with the words of a sheet in them, and how many words are new. A column of
/// a language that the game does not have yet adds it. An empty cell takes nothing away.
///
/// # Errors
///
/// If the sheet has something else in it. Then nothing of it is used.
pub fn from_sheet(sheet: &str, all: &Scene) -> Result<(Vec<Language>, usize), String> {
    let mut lines = cells(sheet).into_iter();
    let titles = lines.next().unwrap_or_default();
    let titles: Vec<&str> = titles.iter().map(|title| title.trim()).collect();
    let Some(place) = titles.iter().position(|title| title.eq_ignore_ascii_case(TEXT)) else {
        return Err("The first line has to say what is in each column: text, and then the codes \
                    of the languages, such as nl."
            .to_owned());
    };
    let is_other = |title: &&str| !title.is_empty() && !title.eq_ignore_ascii_case(TEXT);
    if let Some(wrong) =
        titles.iter().filter(|it| is_other(it)).find(|code| !is_language_code(code))
    {
        return Err(format!("\u{201c}{wrong}\u{201d} is not the code of a language, such as nl."));
    }
    let new = |code: &str| all.language(code).cloned().unwrap_or_else(|| Language::new(code));
    let mut languages: Vec<(usize, Language)> = Vec::new();
    for (column, code) in titles.iter().enumerate().filter(|(_, title)| is_other(title)) {
        // The words of the game's own language are in its scenes and code.
        if *code != all.game.language {
            languages.push((column, new(code)));
        }
    }
    let mut count = 0;
    for line in lines {
        let text = line.get(place).map(|text| text.trim()).filter(|text| !text.is_empty());
        let Some(text) = text else { continue };
        for (column, language) in &mut languages {
            let words = line.get(*column).map(|words| words.trim());
            let words = words.filter(|words| !words.is_empty());
            let old = language.texts.get(text).map(|translated| translated.words.as_str());
            if let Some(words) = words.filter(|words| Some(*words) != old) {
                put(language, text, words);
                count += 1;
            }
        }
    }
    Ok((languages.into_iter().map(|(_, language)| language).collect(), count))
}

#[cfg(test)]
mod tests {
    use lindworm_world::{ActionKind, Part};

    use super::*;
    use crate::trial::Bench;

    fn field(name: &str, kind: FieldKind, default: &str) -> FieldInfo {
        let (doc, range) = (String::new(), None);
        FieldInfo { name: name.to_owned(), doc, kind, range, default: default.to_owned() }
    }

    fn info(name: &str, fields: Vec<FieldInfo>) -> ComponentInfo {
        ComponentInfo { name: name.to_owned(), doc: String::new(), fields }
    }

    fn components() -> Vec<ComponentInfo> {
        vec![
            info("text", vec![field("text", FieldKind::Text, "Text")]),
            info(
                "button",
                vec![field("label", FieldKind::Text, ""), field("action", FieldKind::Name, "")],
            ),
            info(
                "picker",
                vec![
                    field("label", FieldKind::Text, ""),
                    field("choices", FieldKind::Text, "Off, On"),
                    field("sets", FieldKind::Choice(Vec::new()), "Nothing"),
                ],
            ),
        ]
    }

    const SCENE: &str = "lindworm-scene 1

object 00000001 Title
  text
    text Night garden

object 00000002 Play
  button
    label Play
    action start

object 00000003 Again
  button
    label Play

object 00000004 Points
  text
    text {points} / 10

object 00000005 Bloom
  picker

object 00000006 Language
  picker
    sets Language

object 00000007 Filled
  text
";

    fn said(scene: &Scene, code: &str) -> Vec<(String, usize, bool)> {
        let mut mentions = CodeMentions::default();
        mentions.refresh([("a.rs".to_owned(), code.to_owned())].into_iter());
        let found = texts(scene, &components(), &[], &mentions).into_iter();
        found.map(|said| (said.text, said.places.len(), said.is_lost)).collect()
    }

    /// The ready-made scene of a choice, with a copy that sets the language.
    #[test]
    fn what_a_copy_says_differently_is_left_out() {
        let part = "lindworm-scene 1

object 00000001 Choice
  picker
    label Choice
    label_text 00000002

object 00000002 Label
  in 00000001
  text
    text Label
";
        let main = "lindworm-scene 1

object 00000001 Language
  from parts/choice
  picker
    label Language
    choices Easy, Hard
    sets Language
";
        let mut scene = Scene::parse(main).unwrap();
        scene.others.push(("parts/choice".to_owned(), Scene::parse(part).unwrap()));
        let texts = |scene: &Scene, code: &str| -> Vec<String> {
            said(scene, code).into_iter().map(|(text, ..)| text).collect()
        };
        assert_eq!(texts(&scene, ""), ["Language"]);
        // A second one says what is in its scene, and so does one that a rule adds.
        let plain = scene.objects[0].clone();
        scene.objects.push(SceneObject { id: 2, parts: Vec::new(), ..plain });
        assert_eq!(texts(&scene, ""), ["Language", "Choice", "Off", "On"]);
        scene.objects.pop();
        let code = "fn f() { world.add_scene(\"parts/choice\", Vec2::ZERO); }";
        assert_eq!(texts(&scene, code), ["Language", "Choice", "Off", "On"]);
    }

    #[test]
    fn everything_that_a_player_reads_is_found_once() {
        let mut scene = Scene::parse(SCENE).unwrap();
        scene.game.title = "Moths".to_owned();
        let mut dutch = Language::new("nl");
        for text in ["Play", "Built", "Gone"] {
            put(&mut dutch, text, "…");
        }
        scene.languages.push(dutch);
        let code = "fn f() { text.say(\"Well done\"); let hint = pick(\"Built\"); }";
        let found = said(&scene, code);
        let found: Vec<_> =
            found.iter().map(|(text, at, lost)| (text.as_str(), *at, *lost)).collect();
        assert_eq!(
            found,
            [
                ("Night garden", 1, false),
                ("Play", 2, false),
                ("Off", 1, false),
                ("On", 1, false),
                ("Moths", 0, false),
                ("Well done", 1, false),
                ("Built", 0, false),
                ("Gone", 0, true),
            ]
        );
    }

    #[test]
    fn a_sheet_goes_to_a_translator_and_back() {
        let mut scene = Scene::parse(SCENE).unwrap();
        let mut dutch = Language::new("nl");
        put(&mut dutch, "Play", "Speel");
        scene.languages.push(dutch);
        let texts = texts(&scene, &components(), &[], &CodeMentions::default());
        let sheet = to_sheet(&texts, &scene);
        assert_eq!(sheet, "text\tnl\nNight garden\t\nPlay\tSpeel\nOff\t\nOn\t\n");

        let back = "text;nl;fr\nPlay;;Jouer\n\"Off\";Uit;\n";
        let (languages, count) = from_sheet(back, &scene).unwrap();
        assert_eq!(count, 2);
        assert_eq!(languages[0].texts["Play"].words, "Speel", "an empty cell takes nothing away");
        assert_eq!(languages[0].texts["Off"].words, "Uit");
        assert_eq!((languages[1].code.as_str(), languages[1].texts.len()), ("fr", 1));

        // A spreadsheet pads its cells with spaces, and they are trimmed away.
        let (languages, count) = from_sheet("text\tnl\n Off \t Uit \n", &scene).unwrap();
        assert_eq!(count, 1);
        assert_eq!(languages[0].texts["Off"].words, "Uit");

        assert!(from_sheet("Play\tSpeel\n", &scene).is_err());
        assert!(from_sheet("text\tDutch words\nPlay\tSpeel\n", &scene).is_err());
    }

    #[test]
    fn a_new_name_of_an_action_reaches_translations_and_tables() {
        let mut bench = Bench::empty("translated-actions", "Moths");
        let workspace = &mut bench.workspace;
        workspace.add_language("nl");
        let part = Part {
            component: "text".to_owned(),
            fields: vec![("text".to_owned(), "Press {up}".to_owned())],
        };
        let object = SceneObject { id: 77, parts: vec![part], ..SceneObject::default() };
        workspace.apply("Add", vec![Change::Insert(vec![(0, object)])], None);
        workspace.translate("nl", "Press {up}", "Druk op {up}");
        let name = workspace.add_action(ActionKind::Button, Vec::new());
        workspace.rename_action(&name, "up").unwrap();
        workspace.rename_action("up", "climb").unwrap();
        let dutch = &workspace.document.all().languages[0];
        let expected = Translated { words: "Druk op {climb}".to_owned(), must_check: false };
        assert_eq!(dutch.texts.iter().next().unwrap(), (&"Press {climb}".to_owned(), &expected));
        assert_eq!(dutch.texts.len(), 1);
    }

    #[test]
    fn a_lost_translation_can_be_used_again_or_removed() {
        let mut bench = Bench::empty("lost-words", "Moths");
        let workspace = &mut bench.workspace;
        workspace.add_language("nl");
        workspace.translate("nl", "Old", "Oud");
        workspace.translate("nl", "Gone", "Weg");
        workspace.give_words_to("Old", "New");
        workspace.forget_texts(&["Gone".to_owned()]);
        let dutch = &workspace.document.all().languages[0];
        assert_eq!(dutch.texts.len(), 1);
        assert_eq!(state(dutch, "New"), State::Check);
        workspace.accept_words("nl", "New");
        assert_eq!(state(&workspace.document.all().languages[0], "New"), State::Done);
        workspace.translate("nl", "New", "");
        assert_eq!(state(&workspace.document.all().languages[0], "New"), State::Missing);
        // A target that already has words is left alone, and so is the giver.
        workspace.translate("nl", "Old", "Oud");
        workspace.translate("nl", "New", "Nieuw");
        workspace.give_words_to("Old", "New");
        let dutch = &workspace.document.all().languages[0];
        assert_eq!(dutch.texts["Old"].words, "Oud");
        assert_eq!(dutch.texts["New"].words, "Nieuw");
    }
}
