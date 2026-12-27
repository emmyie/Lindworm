//! Turns names in code into names for people, and the other way round.

use std::time::SystemTime;

/// Fields that every world already has.
const TAKEN: [&str; 45] = [
    "place",
    "shape",
    "sprite",
    "animation",
    "tiles",
    "text",
    "body",
    "collider",
    "hinge",
    "rail",
    "rope",
    "acoustics",
    "camera",
    "sound",
    "lifetime",
    "particles",
    "tween",
    "transition",
    "drawing",
    "backdrop",
    "trail",
    "line",
    "far",
    "pathfinder",
    "follower",
    "track",
    "overlay",
    "pin",
    "stack",
    "pages",
    "button",
    "slider",
    "picker",
    "entry",
    "bar",
    "sounds",
    "debug",
    "tick",
    "objects",
    "keys",
    "settings",
    "saved",
    "random",
    "touches",
    "log",
];

/// Everything that Rust uses itself or keeps for later.
const KEYWORDS: [&str; 51] = [
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Files that Windows does not allow, whatever they end with.
const DEVICES: [&str; 22] = [
    "aux", "con", "nul", "prn", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Names in the code of every component, and libraries that are always there.
const IN_CODE: [&str; 20] = [
    "alloc",
    "angle",
    "button",
    "choice",
    "color",
    "component",
    "core",
    "direction",
    "entity_id",
    "form",
    "fx",
    "id",
    "lindworm",
    "main",
    "project",
    "std",
    "touch",
    "update",
    "vec2",
    "world",
];

/// Folders that cargo makes, and the library that every game uses.
const PACKAGES: [&str; 5] = ["build", "deps", "examples", "incremental", "lindworm"];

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

/// Whether a search means this component. "Fire fly", "firefly" and `fire_fly`
/// are all the same.
pub fn fits(component: &str, search: &str) -> bool {
    let letters = |text: &str| text.replace([' ', '_', '-'], "").to_lowercase();
    letters(component).contains(&letters(search))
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
        let names = ComponentNames::of_existing(typed)?;
        check(&names.table, &[&TAKEN, &KEYWORDS, &DEVICES, &IN_CODE])?;
        Ok(names)
    }

    /// The same for a table of data, such as `weapons` with the struct `Weapon` for a row.
    pub fn of_table(typed: &str) -> Result<ComponentNames, String> {
        ComponentNames::new(typed).map(ComponentNames::for_rows)
    }

    /// Calls the struct what a single row is.
    pub fn for_rows(self) -> ComponentNames {
        let type_name = type_name(&single(&self.table));
        ComponentNames { type_name, ..self }
    }

    /// Also accepts names that a new component could not have.
    pub fn of_existing(typed: &str) -> Result<ComponentNames, String> {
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
        let type_name = type_name(&table);
        Ok(ComponentNames { table, type_name })
    }
}

/// What one of many is called. A name that does not look like many gets `row` at its end.
fn single(many: &str) -> String {
    let short = |end: &str| many.strip_suffix(end).filter(|short| !short.is_empty());
    if let Some(short) = short("ies").filter(|short| short.len() > 1) {
        return format!("{short}y");
    }
    let has_long_end = ["ches", "shes", "sses", "xes"].iter().any(|end| many.ends_with(end));
    match short(if has_long_end { "es" } else { "s" }) {
        Some(short) if !many.ends_with("ss") => short.to_owned(),
        _ => format!("{many}_row"),
    }
}

fn check(name: &str, taken: &[&[&str]]) -> Result<(), String> {
    if taken.iter().any(|names| names.contains(&name)) {
        return Err(format!("`{name}` already means something else. Choose another name."));
    }
    Ok(())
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
    let names = ComponentNames::of_existing(typed)?;
    check(&names.table, &[&KEYWORDS, &DEVICES, &PACKAGES])?;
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
        for typed in
            ["", "2d", "body", "loop", "While", "World", "Fx", "Con", "Com1", "lpt9", "Räv", "a/b"]
        {
            assert!(ComponentNames::new(typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn a_row_is_called_what_one_of_its_kind_is() {
        for (table, row) in [
            ("weapons", "Weapon"),
            ("Enemies", "Enemy"),
            ("boxes", "Box"),
            ("glasses", "Glass"),
            ("fire flies", "FireFly"),
            ("ties", "Tie"),
            ("armor", "ArmorRow"),
            ("glass", "GlassRow"),
        ] {
            assert_eq!(ComponentNames::of_table(table).unwrap().type_name, row);
        }
    }

    #[test]
    fn no_component_can_replace_one_of_the_engine() {
        for component in lindworm_link::describe::<crate::stage::World>() {
            let name = component.name;
            assert!(ComponentNames::new(&name).is_err(), "{name}");
        }
    }

    #[test]
    fn games_can_be_called_like_components() {
        assert_eq!(package("Camera").as_deref(), Ok("camera"));
        assert_eq!(package("Night garden").as_deref(), Ok("night-garden"));
        for typed in ["Lindworm", "Build", "Match", "Nul", "COM3"] {
            assert!(package(typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn a_search_finds_every_way_to_write_a_name() {
        for typed in ["Fire fly", "FireFly", "fire_fly", "firef", "", "e f"] {
            assert!(fits("fire_fly", typed), "{typed}");
        }
        assert!(!fits("fire_fly", "fire fox"));
    }

    #[test]
    fn titles_are_for_people() {
        assert_eq!(title("border_color"), "Border color");
        assert_eq!(title(""), "");
    }
}
