use crate::names::ComponentNames;

/// The list in `main.rs` that says what a game is made of. Only the lines that
/// have to change are touched, so that everything else stays as it was written,
/// except that all lines end with `\n` afterwards.
pub struct Listing {
    lines: Vec<String>,
}

/// A `mod` line of `main.rs`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Module {
    pub name: String,
    /// Relative to `src`, if the line above says so.
    pub file: Option<String>,
}

/// A line in `components` or `tables`, such as `moth: moth::Moth,`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Listed {
    /// What it is called in the world.
    pub name: String,
    pub module: String,
}

impl Listing {
    pub fn new(code: &str) -> Listing {
        Listing { lines: code.lines().map(str::to_owned).collect() }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n") + "\n"
    }

    pub fn modules(&self) -> Vec<Module> {
        let modules = self.lines.iter().enumerate().filter_map(|(at, line)| {
            let name = module_name(line)?.to_owned();
            let above = at.checked_sub(1).and_then(|above| path_attribute(&self.lines[above]));
            Some(Module { name, file: above.map(str::to_owned) })
        });
        modules.collect()
    }

    pub fn components(&self) -> Vec<Listed> {
        self.listed("components")
    }

    /// The tables of data.
    pub fn tables(&self) -> Vec<Listed> {
        self.listed("tables")
    }

    fn listed(&self, block: &str) -> Vec<Listed> {
        let Some((start, end)) = self.block(block) else { return Vec::new() };
        let listed = self.lines[start..end].iter().filter_map(|line| {
            let (name, path) = line.trim().split_once(':')?;
            let (module, _) = path.trim().split_once("::")?;
            Some(Listed { name: name.trim().to_owned(), module: module.to_owned() })
        });
        listed.collect()
    }

    /// Where the lines of a block in `project!` start and end.
    fn block(&self, name: &str) -> Option<(usize, usize)> {
        let project = self.project()?;
        let is_start = |line: &String| line.trim() == format!("{name} {{");
        let start = self.lines[project..].iter().position(is_start)? + project + 1;
        let end = self.lines[start..].iter().position(|line| line.trim() == "}")? + start;
        Some((start, end))
    }

    fn project(&self) -> Option<usize> {
        self.lines.iter().position(|line| line.contains("project!"))
    }

    /// `file` is relative to `src`.
    pub fn add_module(&mut self, name: &str, file: &str) {
        let end = self.project().unwrap_or(self.lines.len());
        let last = self.lines[..end].iter().rposition(|line| module_name(line).is_some());
        let mut new = vec![format!("mod {name};")];
        if file != format!("{name}.rs") {
            new.insert(0, attribute(file));
        }
        let at = match last {
            Some(last) => last + 1,
            None => {
                new.push(String::new());
                end
            }
        };
        self.lines.splice(at..at, new);
    }

    /// Adds a component and its system, but not its module. Returns nothing if
    /// the list does not look like one that the editor made.
    pub fn add_component(&mut self, names: &ComponentNames) -> Option<()> {
        let ComponentNames { table, type_name } = names;
        let (_, components) = self.block("components")?;
        let (start, end) = self.block("systems")?;
        // Movement comes after everything that decides about it.
        let is_physics = |line: &String| line.trim() == "lindworm::physics,";
        let end = self.lines[start..end].iter().position(is_physics).map_or(end, |at| start + at);
        // From the bottom to the top, so that the places stay right.
        let mut new = [
            (end, format!("{table}::update,")),
            (components, format!("{table}: {table}::{type_name},")),
        ];
        new.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        for (at, line) in new {
            self.lines.insert(at, format!("        {line}"));
        }
        Some(())
    }

    /// Adds a table of data, but not its module. Returns nothing if the list does not look
    /// like one that the editor made.
    pub fn add_table(&mut self, names: &ComponentNames) -> Option<()> {
        let ComponentNames { table, type_name } = names;
        let line = format!("        {table}: {table}::{type_name},");
        if let Some((_, end)) = self.block("tables") {
            self.lines.insert(end, line);
            return Some(());
        }
        let (_, end) = self.block("components")?;
        // Below the closing brace of the components.
        let new = ["    tables {".to_owned(), line, "    }".to_owned()];
        self.lines.splice(end + 1..end + 1, new);
        Some(())
    }

    /// Removes a module, and the components, tables and systems that come from it.
    pub fn remove_module(&mut self, name: &str) {
        let path = format!("{name}::");
        for block in ["generate", "checks", "bots", "systems", "always", "tables", "components"] {
            let Some((start, end)) = self.block(block) else { continue };
            let is_from_it = |line: &str| {
                let line = line.trim();
                let after = line.split_once("=> ").or_else(|| line.split_once(": "));
                let after = after.map_or(line, |(_, path)| path);
                after.starts_with(&path)
            };
            let kept: Vec<String> =
                self.lines[start..end].iter().filter(|line| !is_from_it(line)).cloned().collect();
            self.lines.splice(start..end, kept);
        }
        let Some(at) = self.lines.iter().position(|line| module_name(line) == Some(name)) else {
            return;
        };
        // An attribute that stayed behind would change the next module.
        let above = self.lines[..at].iter().rev().take_while(|line| line.starts_with("#["));
        let start = at - above.count();
        // The empty line below the last module goes as well.
        let is_alone = (start == 0 || self.lines[start - 1].is_empty())
            && self.lines.get(at + 1).is_some_and(String::is_empty);
        self.lines.drain(start..=at + usize::from(is_alone));
    }

    /// Says where the code of a module is now. `file` is relative to `src`.
    pub fn set_file(&mut self, name: &str, file: &str) {
        let Some(mut at) = self.lines.iter().position(|line| module_name(line) == Some(name))
        else {
            return;
        };
        if at > 0 && path_attribute(&self.lines[at - 1]).is_some() {
            at -= 1;
            self.lines.remove(at);
        }
        if file != format!("{name}.rs") {
            self.lines.insert(at, attribute(file));
        }
    }
}

fn attribute(file: &str) -> String {
    format!("#[path = \"{file}\"]")
}

/// The name in `mod name;`.
fn module_name(line: &str) -> Option<&str> {
    let line = line.split("//").next().unwrap_or(line).trim_start();
    let line = line.strip_prefix("pub ").unwrap_or(line);
    line.strip_prefix("mod ")?.trim_end().strip_suffix(';')
}

fn path_attribute(line: &str) -> Option<&str> {
    line.trim().strip_prefix("#[path = \"")?.strip_suffix("\"]")
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: &str = include_str!("../../template/main.rs");

    fn with(names: &[&str]) -> Listing {
        let mut listing = Listing::new(EMPTY);
        for name in names {
            let names = ComponentNames::new(name).unwrap();
            listing.add_module(&names.table, &format!("{}.rs", names.table));
            listing.add_component(&names).unwrap();
        }
        listing
    }

    #[test]
    fn components_are_added_to_the_list() {
        let expected = "mod moth;
mod fire_fly;

lindworm::project! {
    components {
        moth: moth::Moth,
        fire_fly: fire_fly::FireFly,
    }
    // They run one after the other, 60 times per second.
    systems {
        moth::update,
        fire_fly::update,
        lindworm::physics,
    }
}
";
        let text = with(&["Moth", "Fire fly"]).text();
        assert!(text.contains(expected), "{text}");
        let names = ComponentNames::new("moth").unwrap();
        assert_eq!(Listing::new("fn main() {}").add_component(&names), None);
    }

    #[test]
    fn tables_get_a_list_of_their_own_with_the_first_one() {
        let mut listing = with(&["Moth"]);
        for name in ["weapons", "enemies"] {
            let names = ComponentNames::of_table(name).unwrap();
            listing.add_module(&names.table, &format!("{name}.rs"));
            listing.add_table(&names).unwrap();
        }
        let expected = "        moth: moth::Moth,
    }
    tables {
        weapons: weapons::Weapon,
        enemies: enemies::Enemy,
    }
    // They run";
        assert!(listing.text().contains(expected), "{}", listing.text());
        assert_eq!(listing.tables().len(), 2);
        listing.remove_module("weapons");
        listing.remove_module("enemies");
        assert_eq!(
            listing.text(),
            with(&["Moth"])
                .text()
                .replace("    }\n    // They", "    }\n    tables {\n    }\n    // They")
        );
    }

    #[test]
    fn removing_a_module_leaves_no_trace() {
        let mut listing = with(&["Moth", "Fire fly"]);
        listing.remove_module("moth");
        assert_eq!(listing.text(), with(&["Fire fly"]).text());
        listing.remove_module("fire_fly");
        assert_eq!(listing.text(), EMPTY);

        let bots = |list: &str| {
            EMPTY.replace(
                "physics,\n    }\n",
                &format!("physics,\n    }}\n    bots {{\n{list}    }}\n"),
            )
        };
        let mut listing = Listing::new(&bots("        moth::fly,\n        pilot::careful,\n"));
        listing.remove_module("moth");
        assert_eq!(listing.text(), bots("        pilot::careful,\n"));
        let checks = bots("        moth::lives,\n").replace("bots {", "checks {");
        let mut listing = Listing::new(&checks);
        listing.remove_module("moth");
        assert_eq!(listing.text(), bots("").replace("bots {", "checks {"));
        let land = bots("        \"island\" => moth::island,\n").replace("bots {", "generate {");
        let mut listing = Listing::new(&land);
        listing.remove_module("moth");
        assert_eq!(listing.text(), bots("").replace("bots {", "generate {"));
    }

    #[test]
    fn files_can_be_moved_without_changing_the_code() {
        let mut listing = with(&["Moth", "Fire fly"]);
        listing.set_file("moth", "insects/moth.rs");
        listing.set_file("moth", "animals/moth.rs");
        let text = listing.text();
        assert!(
            text.contains("\n#[path = \"animals/moth.rs\"]\nmod moth;\nmod fire_fly;"),
            "{text}"
        );
        let file = Some("animals/moth.rs".to_owned());
        assert_eq!(listing.modules()[0], Module { name: "moth".to_owned(), file });
        assert_eq!(listing.components().len(), 2);
        listing.set_file("moth", "moth.rs");
        assert_eq!(listing.text(), with(&["Moth", "Fire fly"]).text());
        listing.set_file("moth", "a/moth.rs");
        listing.remove_module("moth");
        assert_eq!(listing.text(), with(&["Fire fly"]).text());
    }
}
