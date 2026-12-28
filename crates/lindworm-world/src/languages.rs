//! What a game says in other languages.

use alloc::borrow::{Cow, ToOwned};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::text::{escape, unescape};
use crate::writing::{Gap, gaps, replaced};
use crate::{Scene, SceneError};

const HEADER: &str = "lindworm-language 1";

/// Everything that a game says in one other language. Whoever makes the game writes the
/// words of their own language into the texts of the scenes, and these are found by them.
///
/// Rules never see them: a text says the same in every language for them, and only the
/// picture on the screen has other words. A run is therefore the same in all languages.
///
/// The editor keeps it in the folder `languages`, in a file with the code of the language:
///
/// ```
/// use lindworm_world::Language;
///
/// let text = "lindworm-language 1
///
/// text Play
///   as Speel
///
/// text {stars} {stars|one=star|other=stars}
///   as {stars} {stars|one=ster|other=sterren}
///   check
/// ";
/// let dutch = Language::parse("nl", text).unwrap();
/// assert_eq!(dutch.texts["Play"].words, "Speel");
/// assert_eq!(dutch.write(), text);
/// ```
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Language {
    /// Such as `nl` or `pt-BR`.
    pub code: String,
    /// By what the game says in its own language.
    pub texts: BTreeMap<String, Translated>,
}

/// What a text says in another language.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Translated {
    pub words: String,
    /// The text was changed since, so that somebody has to look whether this still fits.
    pub must_check: bool,
}

impl Language {
    pub fn new(code: &str) -> Language {
        Language { code: code.to_owned(), ..Language::default() }
    }

    /// The language as its speakers call it, or its code if that is not known here.
    pub fn name(code: &str) -> &str {
        KNOWN.iter().find(|known| known.0 == code).map_or(code, |known| known.1)
    }

    /// The same in English.
    pub fn english_name(code: &str) -> &str {
        KNOWN.iter().find(|known| known.0 == code).map_or(code, |known| known.2)
    }

    /// The codes of the languages with a name.
    pub fn known() -> impl Iterator<Item = &'static str> {
        KNOWN.iter().map(|known| known.0)
    }

    /// The forms that a word can have after a number in this language, such as `one` and
    /// `other` for `1 star` and `2 stars`. Every language has `other`.
    pub fn forms(code: &str) -> &'static [&'static str] {
        rule_of(code).forms()
    }

    /// # Errors
    ///
    /// If the text is something else, with the first line that is wrong.
    pub fn parse(code: &str, text: &str) -> Result<Language, SceneError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(SceneError { line: 1, problem: "expected `lindworm-language 1`" });
        }
        let (mut language, mut last) = (Language::new(code), None);
        for (line, number) in lines.zip(2..) {
            if !line.trim().is_empty() {
                let read = language.read_line(line, &mut last);
                read.map_err(|problem| SceneError { line: number, problem })?;
            }
        }
        Ok(language)
    }

    pub fn write(&self) -> String {
        let lines = self.lines().into_iter().map(|line| match line.starts_with(' ') {
            true => format!("{line}\n"),
            false => format!("\n{line}\n"),
        });
        format!("{HEADER}\n{}", lines.collect::<String>())
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for (text, Translated { words, must_check }) in &self.texts {
            lines.push(format!("text {}", escape(text)));
            lines.push(format!("  as {}", escape(words)));
            if *must_check {
                lines.push("  check".to_owned());
            }
        }
        lines
    }

    /// `last` is the text that the last lines were about.
    pub(crate) fn read_line(
        &mut self,
        line: &str,
        last: &mut Option<String>,
    ) -> Result<(), &'static str> {
        if let Some(text) = line.strip_prefix("text ") {
            let text = unescape(text);
            if self.texts.contains_key(&text) {
                return Err("this text was there before");
            }
            self.texts.insert(text.clone(), Translated::default());
            *last = Some(text);
            return Ok(());
        }
        let translation = last.as_ref().and_then(|text| self.texts.get_mut(text));
        let translation = translation.ok_or("expected `text` and what the game says")?;
        match line.strip_prefix("  ").map(|line| line.split_once(' ').unwrap_or((line, ""))) {
            Some(("as", words)) => translation.words = unescape(words),
            Some(("check", "")) => translation.must_check = true,
            _ => return Err("expected `as` with the words, or `check`"),
        }
        Ok(())
    }
}

impl Scene {
    pub fn language(&self, code: &str) -> Option<&Language> {
        self.languages.iter().find(|language| language.code == code)
    }

    /// The codes of all languages that the game has, its own first.
    pub fn languages(&self) -> impl Iterator<Item = &str> {
        let own = self.game.language.as_str();
        let others = self.languages.iter().map(|language| language.code.as_str());
        core::iter::once(own).chain(others.filter(move |code| *code != own))
    }

    /// The language to begin with for a player who wants one of these, the best one first,
    /// as in `nl_BE.UTF-8` or `nl`. Without any of them, it is the one of the game.
    pub fn best_language<T: AsRef<str>>(&self, wanted: impl IntoIterator<Item = T>) -> &str {
        let plain = |code: &str| {
            let code = code.split(['.', '@']).next().unwrap_or_default();
            code.replace('_', "-").to_lowercase()
        };
        let first = |code: &str| code.split('-').next().unwrap_or_default().to_owned();
        for wanted in wanted {
            let wanted = plain(wanted.as_ref());
            let same = self.languages().find(|code| plain(code) == wanted);
            let near = || self.languages().find(|code| first(&plain(code)) == first(&wanted));
            if let Some(code) = same.or_else(near) {
                return code;
            }
        }
        &self.game.language
    }

    /// What a text says in a language, with its values and the forms that fit them. An empty
    /// code is the language of the game, and so is one that the game does not have.
    pub fn in_language<'a>(&'a self, text: &'a str, code: &str) -> Cow<'a, str> {
        // Most texts are only words.
        let has_gaps = text.contains('{');
        let language = self.language(code).filter(|language| language.code != self.game.language);
        let found = language.and_then(|language| {
            // A picker shows its choice between two arrows.
            let inner = text.strip_prefix("< ").and_then(|text| text.strip_suffix(" >"));
            let find = |text: &str| {
                let found = match has_gaps {
                    true => language.texts.get(&without_values(text)),
                    false => language.texts.get(text),
                };
                found.map(|found| found.words.as_str()).filter(|words| !words.is_empty())
            };
            let whole = find(text).map(Cow::Borrowed);
            whole.or_else(|| find(inner?).map(|words| Cow::Owned(format!("< {words} >"))))
        });
        if !has_gaps {
            return found.unwrap_or(Cow::Borrowed(text));
        }
        let rule = rule_of(if found.is_some() { code } else { &self.game.language });
        let known: Vec<Gap> = gaps(text).map(|(_, gap)| gap).collect();
        let words = found.unwrap_or(Cow::Borrowed(text));
        Cow::Owned(replaced(&words, |gap| {
            let filled = known.iter().find(|known| known.name == gap.name && known.value.is_some());
            let gap = Gap { value: filled.and_then(|filled| filled.value), ..*gap };
            match gap.forms {
                Some(_) => Some(gap.form(rule).into_owned()),
                None => gap.value.is_some().then(|| gap.write()),
            }
        }))
    }
}

/// The text as whoever made the game wrote it, before a rule put values into it.
pub fn without_values(text: &str) -> String {
    replaced(text, |gap| gap.value.is_some().then(|| Gap { value: None, ..*gap }.write()))
}

/// How a language chooses the form of a word after a whole number. These are the rules of
/// the CLDR, which almost everybody uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    /// The same for all numbers, as in Japanese.
    Always,
    /// 1 has a form of its own.
    One,
    /// 0 and 1 do.
    UpToOne,
    Icelandic,
    Slavic,
    Polish,
    Czech,
    /// Croatian, Serbian and Bosnian.
    Balkan,
    Slovenian,
    Lithuanian,
    Latvian,
    Romanian,
    Hebrew,
    Arabic,
}

impl Rule {
    pub fn form(self, number: u64) -> &'static str {
        let (last, two) = (number % 10, number % 100);
        let is_teen = (11..=19).contains(&two);
        let is_few = (2..=4).contains(&last) && !(12..=14).contains(&two);
        let is_one = last == 1 && two != 11;
        match self {
            Rule::One | Rule::Hebrew | Rule::Romanian | Rule::Czech | Rule::Polish
                if number == 1 =>
            {
                "one"
            }
            Rule::UpToOne if number <= 1 => "one",
            Rule::Icelandic | Rule::Slavic | Rule::Balkan | Rule::Latvian if is_one => "one",
            Rule::Slavic | Rule::Polish | Rule::Balkan if is_few => "few",
            Rule::Slavic | Rule::Polish => "many",
            Rule::Czech if (2..=4).contains(&number) => "few",
            Rule::Slovenian if two == 1 => "one",
            Rule::Slovenian if two == 2 => "two",
            Rule::Slovenian if two == 3 || two == 4 => "few",
            Rule::Lithuanian if last == 1 && !is_teen => "one",
            Rule::Lithuanian if last > 1 && !is_teen => "few",
            Rule::Latvian if last == 0 || is_teen => "zero",
            Rule::Romanian if number == 0 || (1..=19).contains(&two) => "few",
            Rule::Hebrew if number == 2 => "two",
            Rule::Arabic => match (number, two) {
                (0, _) => "zero",
                (1, _) => "one",
                (2, _) => "two",
                (_, 3..=10) => "few",
                (_, 11..) => "many",
                _ => "other",
            },
            _ => "other",
        }
    }

    fn forms(self) -> &'static [&'static str] {
        match self {
            Rule::Always => &["other"],
            Rule::One | Rule::UpToOne | Rule::Icelandic => &["one", "other"],
            Rule::Slavic | Rule::Polish => &["one", "few", "many", "other"],
            Rule::Czech | Rule::Balkan | Rule::Lithuanian | Rule::Romanian => {
                &["one", "few", "other"]
            }
            Rule::Slovenian => &["one", "two", "few", "other"],
            Rule::Latvian => &["zero", "one", "other"],
            Rule::Hebrew => &["one", "two", "other"],
            Rule::Arabic => &["zero", "one", "two", "few", "many", "other"],
        }
    }
}

pub fn rule_of(code: &str) -> Rule {
    let of = |code: &str| KNOWN.iter().find(|known| known.0 == code).map(|known| known.3);
    let first = code.split(['-', '_']).next().unwrap_or_default();
    of(code).or_else(|| of(first)).unwrap_or(Rule::One)
}

/// Code, name, English name and rule.
const KNOWN: [(&str, &str, &str, Rule); 47] = [
    ("af", "Afrikaans", "Afrikaans", Rule::One),
    ("ar", "العربية", "Arabic", Rule::Arabic),
    ("be", "Беларуская", "Belarusian", Rule::Slavic),
    ("bg", "Български", "Bulgarian", Rule::One),
    ("bs", "Bosanski", "Bosnian", Rule::Balkan),
    ("ca", "Català", "Catalan", Rule::One),
    ("cs", "Čeština", "Czech", Rule::Czech),
    ("da", "Dansk", "Danish", Rule::One),
    ("de", "Deutsch", "German", Rule::One),
    ("el", "Ελληνικά", "Greek", Rule::One),
    ("en", "English", "English", Rule::One),
    ("es", "Español", "Spanish", Rule::One),
    ("et", "Eesti", "Estonian", Rule::One),
    ("eu", "Euskara", "Basque", Rule::One),
    ("fi", "Suomi", "Finnish", Rule::One),
    ("fr", "Français", "French", Rule::UpToOne),
    ("gl", "Galego", "Galician", Rule::One),
    ("he", "עברית", "Hebrew", Rule::Hebrew),
    ("hi", "हिन्दी", "Hindi", Rule::UpToOne),
    ("hr", "Hrvatski", "Croatian", Rule::Balkan),
    ("hu", "Magyar", "Hungarian", Rule::One),
    ("id", "Bahasa Indonesia", "Indonesian", Rule::Always),
    ("is", "Íslenska", "Icelandic", Rule::Icelandic),
    ("it", "Italiano", "Italian", Rule::One),
    ("ja", "日本語", "Japanese", Rule::Always),
    ("ko", "한국어", "Korean", Rule::Always),
    ("lt", "Lietuvių", "Lithuanian", Rule::Lithuanian),
    ("lv", "Latviešu", "Latvian", Rule::Latvian),
    ("ms", "Bahasa Melayu", "Malay", Rule::Always),
    ("nb", "Norsk bokmål", "Norwegian Bokmål", Rule::One),
    ("nl", "Nederlands", "Dutch", Rule::One),
    ("nn", "Norsk nynorsk", "Norwegian Nynorsk", Rule::One),
    ("pl", "Polski", "Polish", Rule::Polish),
    ("pt", "Português", "Portuguese", Rule::UpToOne),
    ("pt-BR", "Português (Brasil)", "Portuguese (Brazil)", Rule::UpToOne),
    ("ro", "Română", "Romanian", Rule::Romanian),
    ("ru", "Русский", "Russian", Rule::Slavic),
    ("sk", "Slovenčina", "Slovak", Rule::Czech),
    ("sl", "Slovenščina", "Slovenian", Rule::Slovenian),
    ("sr", "Српски", "Serbian", Rule::Balkan),
    ("sv", "Svenska", "Swedish", Rule::One),
    ("th", "ไทย", "Thai", Rule::Always),
    ("tr", "Türkçe", "Turkish", Rule::One),
    ("uk", "Українська", "Ukrainian", Rule::Slavic),
    ("vi", "Tiếng Việt", "Vietnamese", Rule::Always),
    ("zh-Hans", "简体中文", "Chinese (Simplified)", Rule::Always),
    ("zh-Hant", "繁體中文", "Chinese (Traditional)", Rule::Always),
];

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::with_values;

    fn game(texts: &[(&str, &str)]) -> Scene {
        let texts = texts.iter().map(|(text, words)| {
            let words = (*words).to_owned();
            ((*text).to_owned(), Translated { words, must_check: false })
        });
        let polish = Language { code: "pl".to_owned(), texts: texts.collect() };
        Scene { languages: vec![Language::new("nl"), polish], ..Scene::default() }
    }

    #[test]
    fn a_text_is_found_by_its_words() {
        let game =
            game(&[("Play", "Graj"), ("Off", "Wył."), ("Empty", ""), ("{jump}!", "Hop {jump}!")]);
        for (text, words) in [
            ("Play", "Graj"),
            ("< Off >", "< Wył. >"),
            ("play", "play"),
            ("Empty", "Empty"),
            ("{jump}!", "Hop {jump}!"),
        ] {
            assert_eq!(game.in_language(text, "pl"), words);
            for other in ["", "en", "nl", "xx"] {
                assert_eq!(game.in_language(text, other), text);
            }
        }
    }

    #[test]
    fn values_and_the_forms_of_words_are_put_in() {
        let text = "{name}: {stars} {stars|one=star|other=stars}";
        let polish = "{stars} {stars|one=gwiazdka|few=gwiazdki|many=gwiazdek} ({name})";
        let game = game(&[(text, polish)]);
        let shown = |stars: i64, code: &str| {
            let filled = with_values(text, &[("name", &"A|{b}"), ("stars", &stars)]);
            assert_eq!(without_values(&filled), text);
            let words = game.in_language(&filled, code).into_owned();
            let letters = crate::pieces(&words).into_iter().map(|piece| match piece {
                crate::Piece::Letters(letters) => letters.into_owned(),
                other => panic!("{other:?}"),
            });
            letters.collect::<String>()
        };
        assert_eq!(shown(1, ""), "A|{b}: 1 star");
        assert_eq!(shown(-3, "nl"), "A|{b}: -3 stars");
        assert_eq!(shown(1, "pl"), "1 gwiazdka (A|{b})");
        assert_eq!(shown(22, "pl"), "22 gwiazdki (A|{b})");
        assert_eq!(shown(12, "pl"), "12 gwiazdek (A|{b})");
        // Before a rule has put a value in, as in the editor.
        assert_eq!(game.in_language("{stars|one=star|other=stars}", ""), "stars");
    }

    #[test]
    fn a_form_can_also_be_for_a_word_or_an_exact_number() {
        let game = Scene::default();
        let text = "{who|she=Her|he=His|other=Their} {n|0=empty bag|one=coin|other=coins}";
        for (who, n, words) in
            [("he", 0, "His empty bag"), ("she", 1, "Her coin"), ("it", 2, "Their coins")]
        {
            let filled = with_values(text, &[("who", &who), ("n", &n)]);
            assert_eq!(game.in_language(&filled, ""), words);
        }
        let halves = with_values("{n|one=coin|other=coins}", &[("n", &"1.5")]);
        assert_eq!(game.in_language(&halves, ""), "coins");
    }

    #[test]
    fn languages_choose_their_forms() {
        let forms = |code: &str, numbers: &[u64]| {
            let forms = numbers.iter().map(|number| rule_of(code).form(*number));
            forms.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(forms("nl", &[0, 1, 2]), "other one other");
        assert_eq!(forms("fr-CA", &[0, 1, 2]), "one one other");
        assert_eq!(forms("ja", &[1, 2]), "other other");
        assert_eq!(forms("is", &[1, 11, 21, 2]), "one other one other");
        assert_eq!(
            forms("ru", &[1, 3, 5, 11, 12, 21, 24, 0]),
            "one few many many many one few many"
        );
        assert_eq!(forms("pl", &[1, 3, 5, 12, 21, 22]), "one few many many many few");
        assert_eq!(forms("cs", &[1, 4, 5, 22]), "one few other other");
        assert_eq!(forms("hr", &[1, 21, 11, 3, 13, 5]), "one one other few other other");
        assert_eq!(forms("sl", &[1, 101, 2, 3, 4, 5, 11]), "one one two few few other other");
        assert_eq!(forms("lt", &[1, 21, 11, 2, 12, 10]), "one one other few other other");
        assert_eq!(forms("lv", &[0, 1, 11, 21, 2, 10]), "zero one zero one other zero");
        assert_eq!(forms("ro", &[0, 1, 2, 19, 20, 101, 120]), "few one few few other few other");
        assert_eq!(forms("he", &[1, 2, 3]), "one two other");
        assert_eq!(forms("ar", &[0, 1, 2, 3, 11, 100, 103]), "zero one two few many other few");
        for code in Language::known() {
            let all: Vec<&str> = (0..200).map(|number| rule_of(code).form(number)).collect();
            let known = Language::forms(code);
            assert!(all.iter().all(|form| known.contains(form)), "{code}");
            let is_used = |form: &&str| *form == "other" || all.contains(form);
            assert!(known.iter().all(is_used), "{code}");
        }
    }

    #[test]
    fn the_language_of_the_computer_is_found() {
        let codes = ["de", "nl", "pt-BR", "zh-Hans"].map(Language::new);
        let game = Scene { languages: codes.to_vec(), ..Scene::default() };
        for (wanted, found) in [
            (&["nl_NL.UTF-8"][..], "nl"),
            (&["pt-PT"], "pt-BR"),
            (&["zh_CN"], "zh-Hans"),
            (&["en-GB", "nl"], "en"),
            (&["C", "fi", "de@euro"], "de"),
            (&["fi"], "en"),
            (&[], "en"),
        ] {
            assert_eq!(game.best_language(wanted), found, "{wanted:?}");
        }
        assert_eq!(game.languages().collect::<Vec<_>>(), ["en", "de", "nl", "pt-BR", "zh-Hans"]);
    }

    #[test]
    fn a_mistake_in_a_file_is_named_with_its_line() {
        for (text, line) in [
            ("text Play", 1),
            ("lindworm-language 1\n  as Speel", 2),
            ("lindworm-language 1\ntext Play\n  is Speel", 3),
            ("lindworm-language 1\ntext Play\n\ntext Play", 4),
        ] {
            assert_eq!(Language::parse("nl", text).unwrap_err().line, line, "{text}");
        }
    }
}
