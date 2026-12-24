//! Turns names in code into names for people, and the other way round.

use std::time::SystemTime;

/// Fields that every world already has.
const TAKEN: [&str; 13] = [
    "place", "shape", "text", "body", "collider", "hinge", "camera", "tick", "objects", "keys",
    "random", "touches", "log",
];

const KEYWORDS: [&str; 39] = [
    "as", "async", "await", "box", "break", "const", "continue", "crate", "do", "dyn", "else",
    "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop",
    "main", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "static", "struct",
    "super", "trait", "true", "type", "use",
];

/// `border_color` becomes "Border color".
pub fn title(name: &str) -> String {
    let text = name.replace(['_', '-'], " ");
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => text,
    }
}

/// `fire_fly` becomes `FireFly`.
pub fn type_name(table: &str) -> String {
    table.split('_').map(title).collect()
}

/// How a component is called in the code.
#[derive(PartialEq, Debug)]
pub struct ComponentNames {
    /// The table, the module and the file, such as `fire_fly`.
    pub table: String,
    /// The struct, such as `FireFly`.
    pub type_name: String,
}

impl ComponentNames {
    /// Accepts "Fire fly", "FireFly" and `fire_fly` alike.
    pub fn new(typed: &str) -> Result<ComponentNames, String> {
        let mut table = String::new();
        let mut after_small = false;
        for letter in typed.trim().chars() {
            match letter {
                ' ' | '_' | '-' if !table.ends_with('_') => table.push('_'),
                ' ' | '_' | '-' => {}
                _ if letter.is_ascii_alphanumeric() => {
                    if letter.is_ascii_uppercase() && after_small {
                        table.push('_');
                    }
                    table.push(letter.to_ascii_lowercase());
                }
                _ => return Err("Use only letters a to z, digits and spaces.".to_owned()),
            }
            after_small = letter.is_ascii_lowercase() || letter.is_ascii_digit();
        }
        let table = table.trim_matches('_').to_owned();
        if !table.starts_with(|first: char| first.is_ascii_lowercase()) {
            return Err("The name must start with a letter.".to_owned());
        }
        if TAKEN.contains(&table.as_str()) || KEYWORDS.contains(&table.as_str()) {
            return Err(format!("`{table}` already means something else. Choose another name."));
        }
        let type_name = type_name(&table);
        Ok(ComponentNames { table, type_name })
    }
}

/// Such as "3 days ago".
pub fn time_since(time: SystemTime) -> String {
    // Clocks may be set back.
    let minutes = time.elapsed().map_or(0, |time| time.as_secs() / 60);
    let (count, unit) = match minutes {
        0 => return "just now".to_owned(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        1440..43200 => (minutes / 1440, "day"),
        43200..525_600 => (minutes / 43200, "month"),
        _ => (minutes / 525_600, "year"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

/// A name for a package, such as `night-garden`.
pub fn package(typed: &str) -> Result<String, String> {
    let names = ComponentNames::new(typed)?;
    Ok(names.table.replace('_', "-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_can_be_named_in_any_way() {
        for typed in ["Fire fly", "FireFly", "fire_fly", " fire  fly ", "Fire-Fly"] {
            let names = ComponentNames::new(typed).unwrap();
            assert_eq!((names.table.as_str(), names.type_name.as_str()), ("fire_fly", "FireFly"));
        }
        assert_eq!(ComponentNames::new("HP").unwrap().table, "hp");
        for typed in ["", "2d", "body", "loop", "Räv", "a/b"] {
            assert!(ComponentNames::new(typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn titles_are_for_people() {
        assert_eq!(title("border_color"), "Border color");
        assert_eq!(title(""), "");
    }
}
