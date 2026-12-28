//! Finds what is wrong with the translations.

use std::collections::BTreeSet;

use lindworm_world::Language;

use super::Checked;
use crate::findings::{Finding, Goal, warning};
use crate::project::LANGUAGES;

impl Checked<'_> {
    pub(super) fn mistakes_in_languages(&self) -> Vec<Finding> {
        let damaged = self.damaged.languages.iter().map(|(code, problem)| {
            let text = format!("{LANGUAGES}/{code}.language is damaged");
            let details = format!(
                "In {problem}. Until it is repaired, the game does not have this language."
            );
            Finding { is_error: true, ..warning(text, details) }
        });
        let mut findings: Vec<Finding> = damaged.collect();
        for language in &self.scene.languages {
            for (text, translated) in &language.texts {
                let known = names_in_braces(text);
                let names = names_in_braces(&translated.words).into_iter();
                findings.extend(
                    names
                        .filter(|name| !known.contains(name))
                        .map(|name| unknown_name(language, text, name)),
                );
            }
        }
        findings
    }
}

fn unknown_name(language: &Language, text: &str, name: &str) -> Finding {
    let details = format!(
        "It says {{{name}}}, which is not in \u{201c}{text}\u{201d}. Players would see it as it is, \
         or without its value."
    );
    let name = Language::name(&language.code);
    Finding {
        goal: Goal::Text(text.to_owned()),
        ..warning(format!("The {name} translation of \u{201c}{text}\u{201d} does not fit"), details)
    }
}

/// The values, keys and pictures in a text. Colors can differ, and notes are for whoever
/// translates it.
fn names_in_braces(text: &str) -> BTreeSet<&str> {
    let parts = text.split('{').skip(1).filter_map(|part| part.split_once('}'));
    let names = parts.map(|(inside, _)| inside.split(['|', '=']).next().unwrap_or_default());
    names.filter(|name| !name.starts_with('#') && !name.starts_with("note:")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_and_pictures_are_the_same_in_every_language() {
        let names = |text| names_in_braces(text).into_iter().collect::<Vec<_>>();
        let text = "{#ff0000}Get {stars|one={stars} star|other={stars} stars}{#} {coin.png 2}{note: a goal}";
        assert_eq!(names(text), ["coin.png 2", "stars"]);
        assert!(names("Nothing").is_empty());
    }
}
