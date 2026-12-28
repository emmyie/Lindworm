//! What an AI sees and changes of the translations.

use std::collections::BTreeMap;
use std::fmt::Write;

use lindworm_document::{Change, Document};
use lindworm_link::ComponentInfo;
use lindworm_world::{Language, Scene, is_language_code};

use crate::code::mentions::CodeMentions;
use crate::languages::{Said, State, open_texts, put, state, texts};
use crate::project::Folder;

/// What the code of the project names and says.
pub fn code_of(folder: &Folder) -> CodeMentions {
    let mut code = CodeMentions::default();
    let read = |file: String| Some((file.clone(), folder.read(&format!("src/{file}")).ok()?));
    code.refresh(folder.code_files().into_iter().filter_map(read));
    code
}

/// The languages with what is missing in them.
pub fn list(text: &mut String, all: &Scene, said: &[Said]) {
    if all.languages.is_empty() {
        return;
    }
    let about = |language: &Language| {
        let [missing, check] = open_texts(language, said);
        format!("{} ({missing} missing, {check} to check)", language.code)
    };
    let languages: Vec<String> = all.languages.iter().map(about).collect();
    let _ = writeln!(
        text,
        "\nThe game is written in {} and translated into: {}. Name one in `languages` to see all \
         texts, and `edit_scene` changes them with `translate`.",
        all.game.language,
        languages.join(", ")
    );
}

/// Every text with its translation, the missing ones first.
pub fn describe(
    folder: &Folder,
    all: &Scene,
    known: [&[ComponentInfo]; 2],
    code: &str,
) -> Result<String, String> {
    let language = find(all, code)?;
    let [components, tables] = known;
    let mut said = texts(all, components, tables, &code_of(folder));
    said.sort_by_key(|said| (said.is_lost, state(language, &said.text)));
    let forms = Language::forms(code).join(", ");
    let mut text = format!("{code}, {}. Forms after a number: {forms}.\n", Language::name(code));
    for said in said {
        let words = language.texts.get(&said.text).map_or("", |translated| &translated.words);
        let note = match state(language, &said.text) {
            _ if said.is_lost => "nothing says this any more: ",
            State::Missing => "missing: ",
            State::Check => "to check, the text was changed since: ",
            State::Done => "",
        };
        let _ = writeln!(text, "  {note}{:?}: {words:?}", said.text);
    }
    Ok(text)
}

fn find<'a>(all: &'a Scene, code: &str) -> Result<&'a Language, String> {
    all.language(code).ok_or_else(|| {
        let known: Vec<&str> = all.languages.iter().map(|it| it.code.as_str()).collect();
        let known = if known.is_empty() { "none".to_owned() } else { known.join(", ") };
        format!("the game has no translation into `{code}`. It has: {known}")
    })
}

/// Adds words to a language, which is made if there is none yet. Nothing takes them away.
pub fn translate(
    document: &mut Document,
    code: &str,
    words: &BTreeMap<String, Option<String>>,
) -> Result<String, String> {
    if !is_language_code(code) {
        return Err(format!("`{code}` is not the code of a language, such as nl or pt-BR"));
    }
    if code == document.all().game.language {
        return Err(format!(
            "the game itself is written in `{code}`. Change its texts where they are"
        ));
    }
    let known = document.all().language(code).cloned();
    let mut language = known.unwrap_or_else(|| Language::new(code));
    for (text, words) in words {
        put(&mut language, text, words.as_deref().unwrap_or_default());
    }
    let change = Change::SetLanguage { code: code.to_owned(), language: Some(language) };
    document.apply("Translate", [change]);
    Ok(format!("{} texts are translated into {code}", words.values().flatten().count()))
}

pub fn remove(document: &mut Document, code: &str) -> Result<String, String> {
    find(document.all(), code)?;
    document.apply("Remove", [Change::SetLanguage { code: code.to_owned(), language: None }]);
    Ok(format!("Removed the translation into {code}"))
}
