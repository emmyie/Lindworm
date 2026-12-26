//! Tables of data, such as all weapons of a game with their prices.

use std::collections::{BTreeMap, HashMap};

use lindworm_document::Change;
use lindworm_link::{ComponentInfo, FieldInfo, FieldKind};
use lindworm_world::{DataRow, DataTable, Scene};

use crate::checks::{forget_cell, is_checked_here};
use crate::code::mentions;
use crate::findings::{Finding, Goal, Repair, warning};
use crate::names::title;
use crate::project::{FileChange, TABLES};
use crate::values::{Owner, Value, names_in, renamed, values, values_of_rows};
use crate::workspace::{Workspace, check};

/// The name of the table that a file belongs to.
pub fn table_name(path: &str) -> Option<&str> {
    path.strip_prefix(TABLES)?.strip_prefix('/')?.strip_suffix(".table")
}

/// What a row has in a field, from itself, from a row that it builds on, or by default.
pub fn value_of<'a>(table: &'a DataTable, row: &'a DataRow, field: &'a FieldInfo) -> &'a str {
    let own = row.field(&field.name);
    own.or_else(|| table.inherited(row, &field.name)).unwrap_or(&field.default)
}

/// Sets a field, or lets it have what the base or the code says.
pub fn set_value(row: &mut DataRow, field: &str, value: Option<String>) {
    let place = row.fields.iter().position(|(name, _)| name == field);
    match (place, value) {
        (Some(place), Some(value)) => row.fields[place].1 = value,
        (Some(place), None) => _ = row.fields.remove(place),
        (None, Some(value)) => row.fields.push((field.to_owned(), value)),
        (None, None) => {}
    }
}

/// A name that no row has yet.
pub fn free_name(table: &DataTable, wanted: &str) -> String {
    let stem = wanted.trim_end_matches(|letter: char| letter.is_ascii_digit()).trim_end();
    let numbered = (2..).map(|number| format!("{stem} {number}"));
    let mut names = std::iter::once(wanted.to_owned()).chain(numbered);
    names.find(|name| table.row(name).is_none()).unwrap_or_default()
}

/// Whether a row can have this name.
pub fn checked_row_name(table: &DataTable, typed: &str) -> Result<String, String> {
    let name = typed.trim();
    if name.is_empty() {
        return Err("A row needs a name.".to_owned());
    }
    if table.row(name).is_some() {
        return Err(format!("There already is a row called {name}."));
    }
    Ok(name.to_owned())
}

/// Lets everything follow a row to its new name, apart from the code.
pub fn renaming_row(
    all: &Scene,
    components: &[ComponentInfo],
    tables: &[ComponentInfo],
    table: &str,
    [old, new]: [&str; 2],
) -> Vec<Change> {
    let mut all = all.clone();
    if let Some(table) = all.tables.iter_mut().find(|other| other.name == table) {
        for row in &mut table.rows {
            if row.name == old {
                new.clone_into(&mut row.name);
            }
            if row.base.as_deref() == Some(old) {
                row.base = Some(new.to_owned());
            }
        }
    }
    let names = [(old.to_owned(), new.to_owned())];
    let kind = FieldKind::Row(table.to_owned());
    let own = all.table(table).cloned();
    let mut changes = renaming_values(&all, components, tables, &kind, &names);
    // If a row has the name of another one, the change has the new name of this row as well.
    let has_own = changes
        .iter()
        .any(|change| matches!(change, Change::SetTable { name, .. } if name == table));
    if !has_own {
        changes.push(Change::SetTable { name: table.to_owned(), table: own });
    }
    changes
}

/// Lets the values of objects and rows follow whatever they name to its new name.
pub fn renaming_values(
    all: &Scene,
    components: &[ComponentInfo],
    tables: &[ComponentInfo],
    wanted: &FieldKind,
    names: &[(String, String)],
) -> Vec<Change> {
    let mut scenes: BTreeMap<&str, Vec<Change>> = BTreeMap::new();
    let mut changed: BTreeMap<&str, DataTable> = BTreeMap::new();
    for Value { owner, field, kind, text } in values(all, components, tables) {
        let Some(new) = renamed(kind, text, wanted, names) else { continue };
        match owner {
            Owner::Object { scene, object, component } => {
                let set = crate::stage::set(object, component, field, new);
                scenes.entry(scene).or_default().push(set);
            }
            Owner::Row { table, row } => {
                let known = all.table(table).cloned().unwrap_or_default();
                let table = changed.entry(table).or_insert(known);
                let row = table.rows.iter_mut().find(|other| other.name == row);
                if let Some(row) = row {
                    set_value(row, field, Some(new));
                }
            }
        }
    }
    let scenes =
        scenes.into_iter().map(|(scene, changes)| Change::In { scene: scene.to_owned(), changes });
    let tables = changed
        .into_iter()
        .map(|(name, table)| Change::SetTable { name: name.to_owned(), table: Some(table) });
    scenes.chain(tables).collect()
}

impl Workspace {
    /// What the game says about its tables. They are known as soon as it was built once.
    pub fn tables(&self) -> &[ComponentInfo] {
        self.run.tables()
    }

    pub fn table_info(&self, name: &str) -> Option<&ComponentInfo> {
        self.tables().iter().find(|table| table.name == name)
    }

    pub fn table(&self, name: &str) -> Option<&DataTable> {
        self.document.all().table(name)
    }

    /// All tables in the order of the code, and then those that the game does not know.
    pub fn table_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.tables().iter().map(|table| table.name.clone()).collect();
        // Not built yet.
        let written = self.own_code.iter().flat_map(|own| &own.tables);
        let stored = self.document.all().tables.iter().map(|table| &table.name);
        for name in written.chain(stored) {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        names
    }

    /// Changes the rows of a table. Everything with the same `gesture` is undone at once.
    pub fn change_table(
        &mut self,
        step: &str,
        name: &str,
        gesture: Option<u64>,
        change: impl FnOnce(&mut DataTable),
    ) {
        let mut table = self.table(name).cloned().unwrap_or_else(|| DataTable::new(name));
        change(&mut table);
        let change = Change::SetTable { name: name.to_owned(), table: Some(table) };
        self.apply(step, vec![change], gesture);
    }

    /// Adds a row below another one, or at the end. Returns its name.
    pub fn add_row(&mut self, table: &str, below: Option<&str>, new: DataRow) -> String {
        let known = self.table(table).cloned().unwrap_or_default();
        let name = free_name(&known, &new.name);
        let row = DataRow { name: name.clone(), ..new };
        let place = known.rows.iter().position(|row| Some(row.name.as_str()) == below);
        let place = place.map_or(known.rows.len(), |place| place + 1);
        self.change_table(&format!("Add {name}"), table, None, |table| {
            table.rows.insert(place, row);
        });
        name
    }

    pub fn remove_row(&mut self, table: &str, name: &str) {
        self.change_table(&format!("Remove {name}"), table, None, |table| {
            table.rows.retain(|row| row.name != name);
        });
    }

    /// Moves a row up or down by some places.
    pub fn move_row(&mut self, table: &str, name: &str, by: isize) {
        self.change_table(&format!("Move {name}"), table, None, |table| {
            let place = table.rows.iter().position(|row| row.name == name);
            let to = place.and_then(|place| place.checked_add_signed(by));
            if let (Some(place), Some(to)) = (place, to.filter(|to| *to < table.rows.len())) {
                let row = table.rows.remove(place);
                table.rows.insert(to, row);
            }
        });
    }

    /// Lets a row build on another one, or on none.
    pub fn set_base(&mut self, table: &str, name: &str, base: Option<String>) {
        self.change_table(&format!("Change what {name} builds on"), table, None, |table| {
            if let Some(row) = table.rows.iter_mut().find(|row| row.name == name) {
                row.base = base;
            }
        });
    }

    /// Changes a field of a row. Nothing stands for what its base or the code says.
    pub fn set_cell(
        &mut self,
        table: &str,
        name: &str,
        field: &str,
        value: Option<String>,
        gesture: Option<u64>,
    ) {
        let step = format!("Change {} of {name}", title(field).to_lowercase());
        self.change_table(&step, table, gesture, |table| {
            if let Some(row) = table.rows.iter_mut().find(|row| row.name == name) {
                set_value(row, field, value);
            }
        });
    }

    /// Renames a row, also in the scenes, in other tables, and where the code asks the table
    /// for it.
    pub fn rename_row(&mut self, table: &str, old: &str, typed: &str) -> Result<(), String> {
        let Some(known) = self.table(table).filter(|_| typed.trim() != old) else { return Ok(()) };
        let new = checked_row_name(known, typed)?;
        let (all, names) = (self.document.all(), [old, new.as_str()]);
        let changes = renaming_row(all, self.components(), self.tables(), table, names);
        self.code.save_all()?;
        let mut files = Vec::new();
        for file in &self.code_files {
            let path = format!("src/{file}");
            let before = self.folder.read(&path).map_err(|error| format!("{path}: {error}"))?;
            if let Some(after) = mentions::rename_row(&before, table, names) {
                files.push(FileChange::Write { path, before: Some(before), after });
            }
        }
        let step = format!("Rename {old} to {new}");
        if files.is_empty() {
            self.document.apply(&step, changes);
        } else {
            self.change_files(&step, files, changes)?;
        }
        self.tell_where_code_still_says(old);
        Ok(())
    }

    // What is wrong

    /// What only a run or the list in `main.rs` tells about tables.
    pub fn findings_of_tables(&self) -> Vec<Finding> {
        let mut findings = self.tables_without_code();
        findings.extend(self.cells_that_do_not_fit());
        findings
    }

    fn tables_without_code(&self) -> Vec<Finding> {
        let is_listed = |name: &String| self.own_code.iter().any(|own| own.tables.contains(name));
        let lost = self.document.all().tables.iter().filter(|table| {
            self.run.is_ready() && self.table_info(&table.name).is_none() && !is_listed(&table.name)
        });
        let finding = |table: &DataTable| {
            let name = &table.name;
            let details = format!("Its file is {TABLES}/{name}.table, and nothing reads it.");
            Finding {
                goal: Goal::Row(name.clone(), String::new()),
                repair: Some(("Remove the table", Repair::RemoveTable(name.clone()))),
                ..warning(format!("The game has no table called {name}"), details)
            }
        };
        lost.map(finding).collect()
    }

    /// What the game said about the tables, as far as it is still so.
    fn cells_that_do_not_fit(&self) -> Vec<Finding> {
        let found = self.run.issues.iter().filter_map(|issue| {
            let [table, row] = issue.row.as_ref()?;
            let (info, stored) = (self.table_info(table)?, self.table(table)?.row(row)?);
            let goal = Goal::Row(table.clone(), row.clone());
            if issue.field.is_empty() {
                stored.base.as_ref()?;
                let repair = Repair::ForgetBase { table: table.clone(), row: row.clone() };
                return Some(Finding {
                    goal,
                    repair: Some(("Build on nothing", repair)),
                    ..warning(format!("{}, {row}: {}", title(table), issue.problem), String::new())
                });
            }
            let value = stored.field(&issue.field)?;
            let field = info.fields.iter().find(|field| field.name == issue.field)?;
            if is_checked_here(&field.kind) && check(&field.kind, value).is_some() {
                return None;
            }
            let shown = title(&issue.field).to_lowercase();
            let text = format!("{}, {row}, {shown}: {}", title(table), issue.problem);
            let repair = forget_cell(table, row, &issue.field);
            Some(Finding { goal, repair, ..warning(text, String::new()) })
        });
        found.collect()
    }

    /// Returns what to say about it, if anything changed.
    pub fn repair_table(&mut self, repair: &Repair) -> Option<String> {
        let before = self.document.revision();
        let text = match repair {
            Repair::RemoveTable(name) => {
                let change = Change::SetTable { name: name.clone(), table: None };
                self.document.apply(&format!("Remove the table {name}"), [change]);
                format!("The table {name} is removed")
            }
            Repair::ForgetCell { table, row, field } => {
                self.set_cell(table, row, field, None, None);
                format!("{} uses the default", title(field))
            }
            Repair::ForgetBase { table, row } => {
                self.set_base(table, row, None);
                format!("{row} builds on nothing")
            }
            Repair::MoveColumn { table, field, to } => {
                self.change_table(&format!("Move {field} to {to}"), table, None, |table| {
                    for row in &mut table.rows {
                        let value = row.field(field).map(str::to_owned);
                        if row.field(to).is_none() && value.is_some() {
                            set_value(row, to, value);
                            set_value(row, field, None);
                        }
                    }
                });
                format!("The values moved to {}", title(to))
            }
            Repair::ForgetColumn { table, field } => {
                self.change_table(&format!("Remove {field}"), table, None, |table| {
                    table.rows.iter_mut().for_each(|row| set_value(row, field, None));
                });
                format!("The values of {} are removed", title(field))
            }
            _ => return None,
        };
        (self.document.revision() != before).then_some(text)
    }

    /// Every row that names something.
    pub fn rows_that_use(&self, wanted: &FieldKind, name: &str) -> Vec<(String, String)> {
        let mut rows: Vec<(String, String)> = Vec::new();
        for value in values_of_rows(self.document.all(), self.tables()) {
            let Owner::Row { table, row } = value.owner else { continue };
            let has_it = names_in(value.kind, value.text, wanted).iter().any(|other| other == name);
            let row = (table.to_owned(), row.to_owned());
            if has_it && rows.last() != Some(&row) {
                rows.push(row);
            }
        }
        rows
    }
}

// Spreadsheets

const NAME: &str = "name";
const BASE: &str = "builds on";

/// All rows as text that a spreadsheet takes, with tabs between the columns.
pub fn to_sheet(table: &DataTable, info: &ComponentInfo) -> String {
    let has_bases = table.rows.iter().any(|row| row.base.is_some());
    let mut lines = Vec::new();
    let first = [NAME].into_iter().chain(has_bases.then_some(BASE));
    let fields = info.fields.iter().map(|field| field.name.as_str());
    lines.push(first.chain(fields).map(cell).collect::<Vec<_>>());
    for row in &table.rows {
        let base = has_bases.then(|| row.base.as_deref().unwrap_or_default());
        let first = [row.name.as_str()].into_iter().chain(base);
        let values = info.fields.iter().map(|field| value_of(table, row, field));
        lines.push(first.chain(values).map(cell).collect());
    }
    lines.iter().map(|cells| cells.join("\t") + "\n").collect()
}

/// A cell that a sheet would tear apart is in quotes.
pub fn cell(text: &str) -> String {
    if text.contains(['\t', '\n', '"']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// The table with the rows of a sheet in it: those with a name that it has already are
/// changed, and the others are new. Also returns how many those are.
///
/// # Errors
///
/// If something in the sheet does not fit. Then nothing of it is used.
pub fn from_sheet(
    text: &str,
    table: &DataTable,
    info: &ComponentInfo,
) -> Result<(DataTable, usize), String> {
    let mut lines = cells(text).into_iter();
    let titles = lines.next().unwrap_or_default();
    let titles: Vec<String> = titles.iter().map(|title| title.trim().to_lowercase()).collect();
    if !titles.iter().any(|title| title == NAME) {
        return Err("The first line has to say what is in each column, and one of them has to be \
                    called name."
            .to_owned());
    }
    let is_known = |title: &str| {
        [NAME, BASE].contains(&title) || info.fields.iter().any(|it| it.name == title)
    };
    if let Some(unknown) = titles.iter().find(|title| !title.is_empty() && !is_known(title)) {
        return Err(format!("{} has no field called {unknown}.", title(&info.name)));
    }
    let mut new = table.clone();
    let mut values = Vec::new();
    for line in lines.filter(|line| line.iter().any(|cell| !cell.trim().is_empty())) {
        let of = |wanted: &str| {
            let place = titles.iter().position(|title| title == wanted)?;
            line.get(place).map(|cell| cell.trim().to_owned())
        };
        let name = of(NAME).unwrap_or_default();
        if name.is_empty() {
            return Err("Every row needs a name.".to_owned());
        }
        if new.row(&name).is_none() {
            new.rows.push(DataRow { name: name.clone(), ..DataRow::default() });
        }
        if let (Some(base), Some(row)) =
            (of(BASE), new.rows.iter_mut().find(|row| row.name == name))
        {
            row.base = Some(base).filter(|base| !base.is_empty());
        }
        for field in &info.fields {
            if let Some(value) = of(&field.name) {
                let value = check(&field.kind, &value).ok_or_else(|| {
                    format!("{name}: \u{201c}{value}\u{201d} does not fit {}.", title(&field.name))
                })?;
                values.push((name.clone(), field, value));
            }
        }
    }
    let places: HashMap<String, usize> =
        new.rows.iter().zip(0..).map(|(row, place)| (row.name.clone(), place)).collect();
    for (name, field, value) in &values {
        set_value(&mut new.rows[places[name]], &field.name, Some(value.clone()));
    }
    // What a row has anyway does not have to be its own, unless it was before.
    for (name, field, value) in &values {
        let row = &new.rows[places[name]];
        let was_own = table.row(name).is_some_and(|old| old.field(&field.name).is_some());
        let anyway = new.inherited(row, &field.name).unwrap_or(&field.default);
        if !was_own && anyway == value {
            set_value(&mut new.rows[places[name]], &field.name, None);
        }
    }
    let count = new.rows.iter().filter(|row| table.row(&row.name) != Some(row)).count();
    Ok((new, count))
}

/// The lines and cells of text from a spreadsheet, with tabs, semicolons or commas between
/// them.
pub fn cells(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().next().unwrap_or_default();
    let between = ['\t', ';'].into_iter().find(|sign| first.contains(*sign)).unwrap_or(',');
    let mut lines = vec![vec![String::new()]];
    let mut is_quoted = false;
    let mut letters = text.chars().filter(|letter| *letter != '\r').peekable();
    while let Some(letter) = letters.next() {
        let line = lines.last_mut().expect("there is always one");
        let cell = line.last_mut().expect("there is always one");
        match letter {
            '"' if is_quoted && letters.next_if_eq(&'"').is_some() => cell.push('"'),
            '"' if is_quoted || cell.is_empty() => is_quoted = !is_quoted,
            '\n' if !is_quoted => lines.push(vec![String::new()]),
            letter if letter == between && !is_quoted => line.push(String::new()),
            letter => cell.push(letter),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::Asset;
    use crate::project::MAIN_FILE;
    use crate::trial::Bench;
    use lindworm_world::Part;

    fn field(name: &str, kind: FieldKind, default: &str) -> FieldInfo {
        let (name, default) = (name.to_owned(), default.to_owned());
        FieldInfo { name, doc: String::new(), kind, range: None, default }
    }

    fn weapons() -> ComponentInfo {
        let row = FieldKind::Row("weapons".to_owned());
        let fields = vec![
            field("damage", FieldKind::Number, "10"),
            field("sound", FieldKind::Sound, ""),
            field("next", row.clone(), ""),
            field("parts", FieldKind::List(Box::new(row)), ""),
            field("words", FieldKind::Text, ""),
        ];
        ComponentInfo { name: "weapons".to_owned(), doc: String::new(), fields }
    }

    fn row(name: &str, base: Option<&str>, fields: &[(&str, &str)]) -> DataRow {
        let fields = fields.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        DataRow { name: name.to_owned(), base: base.map(str::to_owned), fields: fields.collect() }
    }

    /// A game with a table that an object and a rule name a row of.
    fn armed(name: &str) -> Bench {
        let mut bench = Bench::empty(name, "Armed");
        let workspace = &mut bench.workspace;
        workspace.new_table("Weapons", "src").unwrap();
        let hero = ComponentInfo {
            name: "hero".to_owned(),
            doc: String::new(),
            fields: vec![field("holds", FieldKind::Row("weapons".to_owned()), "")],
        };
        let mut components = lindworm_link::describe::<crate::stage::World>();
        components.push(hero);
        workspace.run.know_components(components);
        workspace.run.know_tables(vec![weapons()]);
        workspace.add_row("weapons", None, row("bow", None, &[("damage", "12")]));
        let long = row("long bow", Some("bow"), &[("parts", "bow, \"a, b\"")]);
        workspace.add_row("weapons", None, long);
        workspace.add_row("weapons", None, row("a, b", None, &[("next", "bow")]));
        let holds = vec![("holds".to_owned(), "bow".to_owned())];
        let part = Part { component: "hero".to_owned(), fields: holds };
        workspace.add_object("Hero", None, [0.0; 2], vec![part]);
        let code = "\nfn price(world: &World) -> Fx {\n    let bow = &world.weapons[\"bow\"];\n    \
                    let other = names.get(\"bow\");\n    bow.damage\n}\n";
        workspace.show_code("weapons.rs", None);
        let file = workspace.code.current().unwrap();
        file.edit.move_to(usize::MAX, false);
        file.edit.insert(code);
        assert!(workspace.save());
        workspace.look_at_files();
        assert_eq!(problems(workspace), Vec::<String>::new());
        bench
    }

    fn problems(workspace: &Workspace) -> Vec<String> {
        workspace.findings().iter().map(|finding| finding.text.clone()).collect()
    }

    fn read(bench: &Bench, path: &str) -> String {
        bench.workspace.folder.read(path).unwrap()
    }

    #[test]
    fn a_table_is_made_renamed_copied_and_deleted_with_its_code() {
        let mut bench = armed("tables-life");
        assert!(read(&bench, MAIN_FILE).contains("tables {\n        weapons: weapons::Weapon,"));
        assert!(read(&bench, "src/weapons.rs").contains("#[derive(Row)]\npub struct Weapon {"));
        assert!(read(&bench, "tables/weapons.table").starts_with("lindworm-table 1\n\nrow bow\n"));
        let before = bench.state();

        let copy = bench.workspace.duplicate_file("src/weapons.rs").unwrap();
        assert_eq!(copy, "src/weapons_2.rs");
        assert_eq!(bench.workspace.table("weapons_2").unwrap().rows.len(), 3);
        bench.check_undo(&before);

        bench.workspace.rename_file("src/weapons.rs", "Tools").unwrap();
        assert!(read(&bench, MAIN_FILE).contains("tools: tools::Tool,"));
        assert!(read(&bench, "src/tools.rs").contains("&world.tools[\"bow\"]"));
        assert_eq!(bench.workspace.table("tools").unwrap().rows.len(), 3);
        assert!(!bench.exists("tables/weapons.table") && bench.exists("tables/tools.table"));
        bench.check_undo(&before);

        let deletion = bench.workspace.deletion("src/weapons.rs").unwrap();
        assert_eq!(deletion.tables, [("weapons".to_owned(), 3)]);
        bench.workspace.delete_file("src/weapons.rs").unwrap();
        assert!(bench.workspace.document.all().tables.is_empty());
        bench.check_undo(&before);
    }

    #[test]
    fn everything_follows_a_row_to_its_new_name() {
        let mut bench = armed("tables-rename");
        let before = bench.state();
        for wrong in ["", "long bow"] {
            assert!(bench.workspace.rename_row("weapons", "bow", wrong).is_err(), "{wrong}");
        }
        bench.workspace.rename_row("weapons", "bow", " war, bow ").unwrap();
        let all = bench.workspace.document.all().write();
        assert!(all.contains("holds war, bow\n"), "{all}");
        let table = bench.workspace.table("weapons").unwrap();
        assert_eq!(table.rows[1].base.as_deref(), Some("war, bow"));
        assert_eq!(table.rows[1].field("parts"), Some("\"war, bow\", \"a, b\""));
        assert_eq!(table.rows[2].field("next"), Some("war, bow"));
        let code = read(&bench, "src/weapons.rs");
        assert!(code.contains("weapons[\"war, bow\"]") && code.contains("get(\"bow\")"), "{code}");
        assert_eq!(problems(&bench.workspace), Vec::<String>::new());
        bench.check_undo(&before);
    }

    #[test]
    fn what_is_wrong_in_a_table_is_found_and_repaired() {
        let mut bench = armed("tables-wrong");
        let workspace = &mut bench.workspace;
        workspace.remove_row("weapons", "bow");
        workspace.set_cell("weapons", "a, b", "sound", Some("hit.wav".to_owned()), None);
        workspace.set_cell("weapons", "a, b", "weight", Some("3".to_owned()), None);
        let found = [
            "Weapons has no field weight",
            "Hero, Hero, holds: the table weapons has no row called bow",
            "Weapons, long bow, parts: the table weapons has no row called bow",
            "Weapons, a, b, next: the table weapons has no row called bow",
            "Weapons, a, b, sound: there is no sound hit.wav",
            "The table weapons has no row called bow",
        ];
        assert_eq!(problems(workspace), found);
        for _ in 0..5 {
            let findings = workspace.findings();
            let repair = match findings[0].repair.as_ref().unwrap() {
                // Its number fits the damage as well.
                (_, Repair::Choose(ways)) => ways[0].1.clone(),
                (_, repair) => repair.clone(),
            };
            workspace.repair(&repair);
        }
        assert_eq!(problems(workspace), found[5..], "the code is changed by hand");
        let table = workspace.table("weapons").unwrap();
        assert_eq!(table.row("a, b").unwrap().fields, [("damage".to_owned(), "3".to_owned())]);

        workspace.run.know_tables(Vec::new());
        assert_eq!(problems(workspace), Vec::<String>::new(), "it may only not be built yet");
        workspace.own_code.retain(|own| own.module != "weapons");
        assert_eq!(problems(workspace), ["The game has no table called weapons"]);
    }

    #[test]
    fn rows_follow_a_sound_to_its_new_name() {
        let mut bench = armed("tables-sounds");
        let sound = crate::sounds::tests::silence();
        std::fs::create_dir_all(bench.root.join("sounds")).unwrap();
        std::fs::write(bench.root.join("sounds/hit.wav"), sound).unwrap();
        let workspace = &mut bench.workspace;
        workspace.set_cell("weapons", "bow", "sound", Some("hit.wav".to_owned()), None);
        assert!(workspace.save());
        workspace.look_at_files();
        assert_eq!(problems(workspace), Vec::<String>::new());
        assert_eq!(workspace.users_of(Asset::Sound, "sounds/hit.wav"), ["bow in weapons"]);
        workspace.rename_file("sounds/hit.wav", "snap").unwrap();
        assert_eq!(workspace.table("weapons").unwrap().rows[0].field("sound"), Some("snap.wav"));
    }

    #[test]
    fn a_table_goes_to_a_spreadsheet_and_back() {
        let info = weapons();
        let mut table = DataTable::new("weapons");
        table.rows = vec![
            row("bow", None, &[("damage", "12"), ("words", "Say \"hi\"\tand go")]),
            row("long bow", Some("bow"), &[("damage", "12")]),
        ];
        let sheet = to_sheet(&table, &info);
        let first = "name\tbuilds on\tdamage\tsound\tnext\tparts\twords\n\
                     bow\t\t12\t\t\t\t\"Say \"\"hi\"\"\tand go\"\n";
        assert!(sheet.starts_with(first), "{sheet}");
        assert_eq!(from_sheet(&sheet, &table, &info), Ok((table.clone(), 0)));

        // Only what differs from its base becomes a value of its own, whatever comes first.
        let text = "Name;damage;builds on\nwar bow;20;bow\nshort bow;9;bow\n\nbow;20;\n";
        let (new, count) = from_sheet(text, &table, &info).unwrap();
        assert_eq!(count, 3);
        assert_eq!(new.rows[2], row("war bow", Some("bow"), &[]));
        assert_eq!(new.rows[3], row("short bow", Some("bow"), &[("damage", "9")]));
        assert_eq!(new.rows[1], table.rows[1], "it is not in the sheet");
        for (wrong, problem) in [
            ("", "one of them has to be called name"),
            ("bow,12\n", "one of them has to be called name"),
            ("name,weight\nbow,3\n", "no field called weight"),
            ("name,damage\nbow,much\n", "\u{201c}much\u{201d} does not fit Damage"),
            ("name,damage\n,3\n", "Every row needs a name"),
        ] {
            let found = from_sheet(wrong, &table, &info).unwrap_err();
            assert!(found.contains(problem), "{wrong}: {found}");
        }
    }
}
