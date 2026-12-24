//! Values that an AI names, and what they are when a game ends.

use std::fmt::Write;

use lindworm_link::{ComponentInfo, Moment, ObjectInfo, ValueName, Whose};
use serde::Deserialize;

use super::edits::no_such_field;
use super::game::{Game, find};
use super::overview::find_component;

/// More texts than this are not counted one by one.
const MOST_TEXTS: usize = 5;

/// One field of an object, or all of a component. Without an object, how many objects
/// have the component.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wanted {
    pub object: Option<String>,
    component: String,
    field: Option<String>,
    /// See [`Condition`](super::when::Condition).
    pub when: Option<String>,
}

impl Wanted {
    /// The name of the component, and of each field that is meant. A number of objects
    /// has a single field without a name.
    pub fn fields<'a>(
        &self,
        components: &'a [ComponentInfo],
    ) -> Result<(&'a str, Vec<&'a str>), String> {
        let component = find_component(components, &self.component)?;
        if self.object.is_none() {
            return match &self.field {
                None => Ok((&component.name, vec![""])),
                Some(field) => Err(format!(
                    "Whose `{field}`? Name an `object`, or leave out the `field` to count the \
                     objects with `{}`.",
                    component.name
                )),
            };
        }
        let mut names: Vec<&str> =
            component.fields.iter().map(|field| field.name.as_str()).collect();
        if let Some(wanted) = &self.field {
            if !names.contains(&wanted.as_str()) {
                return Err(no_such_field(&component.name, wanted, names.into_iter()));
            }
            names.retain(|name| name == wanted);
        }
        Ok((&component.name, names))
    }
}

/// Such as `Hero.health.now`, or `number of mob`.
pub fn title_of(object: Option<&str>, component: &str, field: &str) -> String {
    match object {
        Some(object) => format!("{object}.{component}.{field}"),
        None => format!("number of {component}"),
    }
}

/// The values to tell at the end of each game.
#[derive(Default)]
pub struct Asked(Vec<ValueOf>);

struct ValueOf {
    object: Option<String>,
    component: String,
    field: String,
}

impl ValueOf {
    fn title(&self) -> String {
        title_of(self.object.as_deref(), &self.component, &self.field)
    }

    /// Nothing if there is no such object. Of several with a name, the first one counts.
    fn name(&self, objects: &[ObjectInfo]) -> Option<ValueName> {
        let object = match &self.object {
            Some(wanted) => Some(Whose::Object(find(objects, wanted).first()?.id)),
            None => None,
        };
        Some(ValueName { object, component: self.component.clone(), field: self.field.clone() })
    }
}

/// One text for each value that was asked for, or nothing if there was no such object
/// or component.
pub type End = Vec<Option<String>>;

impl Asked {
    pub fn new(wanted: &[Wanted], components: &[ComponentInfo]) -> Result<Asked, String> {
        let mut all = Vec::new();
        for wanted in wanted {
            if wanted.when.is_some() {
                return Err("Only `history` can tell `when` something was true.".to_owned());
            }
            let (component, fields) = wanted.fields(components)?;
            all.extend(fields.into_iter().map(|field| ValueOf {
                object: wanted.object.clone(),
                component: component.to_owned(),
                field: field.to_owned(),
            }));
        }
        Ok(Asked(all))
    }

    pub fn read(&self, game: &mut Game, last: &Moment) -> Result<End, String> {
        let names: Vec<_> = self.0.iter().map(|value| value.name(&last.objects)).collect();
        let there: Vec<ValueName> = names.iter().flatten().cloned().collect();
        if there.is_empty() {
            return Ok(vec![None; names.len()]);
        }
        let (mut rows, _) = game.history(there, last.tick, last.tick)?;
        let mut texts = rows.pop().unwrap_or_default().into_iter();
        Ok(names.into_iter().map(|name| name.and_then(|_| texts.next().flatten())).collect())
    }

    /// Such as `Hero.health.now: 3, Hero.score.points: 120`.
    pub fn tell(&self, end: &End) -> String {
        let texts = self.0.iter().zip(end).map(|(value, text)| {
            let text = match text.as_deref() {
                None => "not there",
                Some("") => "nothing",
                Some(text) => text,
            };
            format!("{}: {text}", value.title())
        });
        texts.collect::<Vec<_>>().join(", ")
    }

    /// The titles of the values that no game had, perhaps because of a wrong name.
    pub fn missing(&self, ends: &[End]) -> Vec<String> {
        let is_missing = |place: usize| ends.iter().all(|end| end[place].is_none());
        let missing = self.0.iter().enumerate().filter(|(place, _)| is_missing(*place));
        missing.map(|(_, value)| value.title()).collect()
    }

    /// One line for each value over many games.
    pub fn sum_up(&self, ends: &[End]) -> String {
        let mut text = String::new();
        for (place, value) in self.0.iter().enumerate() {
            let there: Vec<&str> = ends.iter().filter_map(|end| end[place].as_deref()).collect();
            let mut parts = parts_of(&there);
            if there.len() < ends.len() {
                parts.push(format!("not there in {} of {}", ends.len() - there.len(), ends.len()));
            }
            let _ = writeln!(text, "  {}: {}", value.title(), parts.join(", "));
        }
        text
    }
}

/// The range of numbers, or how often there was each text.
pub fn summary(texts: &[&str]) -> String {
    parts_of(texts).join(", ")
}

fn parts_of(texts: &[&str]) -> Vec<String> {
    spread(texts).unwrap_or_else(|| counted(texts))
}

/// Nothing unless all of them are numbers.
fn spread(texts: &[&str]) -> Option<Vec<String>> {
    let numbers = texts.iter().map(|text| Some((text.parse::<f64>().ok()?, *text)));
    let mut numbers = numbers.collect::<Option<Vec<_>>>()?;
    numbers.sort_by(|(one, _), (other, _)| one.total_cmp(other));
    let ((_, smallest), (_, largest)) = (numbers.first()?, numbers.last()?);
    let (_, middle) = numbers[numbers.len() / 2];
    Some(vec![
        format!("smallest {smallest}"),
        format!("middle {middle}"),
        format!("largest {largest}"),
    ])
}

/// How often each text is there, beginning with the most frequent one.
fn counted(texts: &[&str]) -> Vec<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for text in texts {
        match counts.iter_mut().find(|(known, _)| known == text) {
            Some((_, count)) => *count += 1,
            None => counts.push((text, 1)),
        }
    }
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let rest = counts.len().saturating_sub(MOST_TEXTS);
    let shown = counts.iter().take(MOST_TEXTS).map(|(text, count)| {
        let text = if text.is_empty() { "nothing" } else { text };
        format!("{text} in {count}")
    });
    let mut shown: Vec<String> = shown.collect();
    if rest > 0 {
        shown.push(format!("{rest} other values"));
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_of_many_games_are_put_together() {
        let value = |field: &str| ValueOf {
            object: Some("Hero".to_owned()),
            component: "life".to_owned(),
            field: field.to_owned(),
        };
        let asked = Asked(vec![value("health"), value("has_won")]);
        let end = |health: &str, has_won: &str| -> End {
            vec![Some(health.to_owned()), Some(has_won.to_owned())]
        };
        let mut ends = vec![end("9", "false"), end("10", "true"), end("-0.5", "false")];
        let told = asked.sum_up(&ends);
        assert_eq!(
            told,
            "  Hero.life.health: smallest -0.5, middle 9, largest 10\n  \
             Hero.life.has_won: false in 2, true in 1\n"
        );
        ends.push(vec![None, None]);
        let told = asked.sum_up(&ends);
        assert!(told.contains("largest 10, not there in 1 of 4\n"), "{told}");
        assert_eq!(
            asked.tell(&ends[3]),
            "Hero.life.health: not there, Hero.life.has_won: not there"
        );
        assert!(asked.missing(&ends).is_empty());
        assert_eq!(asked.missing(&ends[3..]), ["Hero.life.health", "Hero.life.has_won"]);
        assert_eq!(asked.sum_up(&ends[3..]).matches(": not there in 1 of 1\n").count(), 2);
    }

    #[test]
    fn rare_texts_are_only_counted() {
        let texts = ["a", "b", "c", "d", "e", "f", "g", "g", ""];
        let told = counted(&texts).join(", ");
        assert!(told.starts_with("g in 2, a in 1, "), "{told}");
        assert!(told.ends_with(", 3 other values"), "{told}");
    }
}
