//! Finds what is wrong with the tables of data, and names of rows, files and scenes that are
//! not there.

use std::collections::BTreeMap;

use lindworm_link::{ComponentInfo, FieldInfo, FieldKind};
use lindworm_world::{DataRow, DataTable, FontFile, MAIN};

use super::{Checked, what_there_is};
use crate::assets::Asset;
use crate::code::mentions::RowMention;
use crate::findings::{Finding, Goal, Repair, in_scene, warning};
use crate::names::title;
use crate::project::TABLES;
use crate::values::{Owner, names_in, values};
use crate::workspace::check;

impl Checked<'_> {
    pub(super) fn mistakes_in_tables(&self) -> Vec<Finding> {
        let mut findings = self.damaged_tables();
        findings.extend(self.columns_without_a_field());
        findings.extend(self.missing_names());
        findings.extend(self.missing_rows_in_code());
        findings
    }

    fn damaged_tables(&self) -> Vec<Finding> {
        let damaged = self.damaged.tables.iter().map(|(name, problem)| {
            let details = format!("In {problem}. Until it is repaired, the table is empty.");
            let text = format!("{TABLES}/{name}.table is damaged");
            Finding { is_error: true, ..warning(text, details) }
        });
        damaged.collect()
    }

    /// Fields that the code does not have any more. Each is found once, however many rows
    /// have a value.
    fn columns_without_a_field(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for table in &self.scene.tables {
            let info = self.tables.iter().find(|info| info.name == table.name);
            let Some(info) = info else { continue };
            let mut gone: BTreeMap<&str, Vec<&DataRow>> = BTreeMap::new();
            for row in &table.rows {
                for (field, _) in &row.fields {
                    if info.fields.iter().all(|known| known.name != *field) {
                        gone.entry(field).or_default().push(row);
                    }
                }
            }
            for (field, rows) in gone {
                findings.push(column_gone(info, field, &rows));
            }
        }
        findings
    }

    /// Files, scenes and rows that are not there. For those that objects name, only what is in
    /// a list and rows are looked for, because the rest is found elsewhere.
    fn missing_names(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for value in values(self.scene, self.components, self.tables) {
            let is_plain = !matches!(value.kind, FieldKind::Row(_) | FieldKind::List(_));
            if is_plain && matches!(value.owner, Owner::Object { .. }) {
                continue;
            }
            let Some((problem, details)) = self.missing_name(value.kind, value.text) else {
                continue;
            };
            let field = title(value.field).to_lowercase();
            let finding = match value.owner {
                Owner::Row { table, row } => Finding {
                    goal: Goal::Row(table.to_owned(), row.to_owned()),
                    repair: forget_cell(table, row, value.field),
                    ..warning(format!("{}, {row}, {field}: {problem}", title(table)), details)
                },
                Owner::Object { scene, object, component } => {
                    let found =
                        if scene == MAIN { Some(self.scene) } else { self.scene.other(scene) };
                    let found = found.and_then(|scene| scene.get(object));
                    let name = found.map_or("", |object| &object.name);
                    let place = in_scene(self.scene, scene);
                    let text = format!("{name}, {}, {field}: {problem}{place}", title(component));
                    let repair = Repair::ForgetValue {
                        scene: scene.to_owned(),
                        object,
                        component: component.to_owned(),
                        field: value.field.to_owned(),
                    };
                    Finding {
                        goal: Goal::Objects(scene.to_owned(), vec![object]),
                        repair: Some(("Use the default", repair)),
                        ..warning(text, details)
                    }
                }
            };
            findings.push(finding);
        }
        findings
    }

    /// The first name in a value that nothing has, and what helps.
    fn missing_name(&self, kind: &FieldKind, value: &str) -> Option<(String, String)> {
        let wanted = innermost(kind);
        let mut names = names_in(kind, value, wanted).into_iter();
        match wanted {
            FieldKind::Row(table) => {
                let missing = names.find(|name| !self.has_row(table, name))?;
                let problem = format!("the table {table} has no row called {missing}");
                Some((problem, self.other_row(table, &missing)))
            }
            FieldKind::Scene => {
                let missing = names.find(|name| !self.is_scene(name))?;
                let help = self.other_scene(&missing).trim_start().to_owned();
                Some((format!("there is no scene called {missing}"), help))
            }
            kind => {
                let asset = Asset::ALL.into_iter().find(|asset| asset.field() == *kind)?;
                let is_there = |name: &String| {
                    let is_built_in = asset == Asset::Font && FontFile::BUILT_IN.contains(&&**name);
                    is_built_in || self.has(asset, name)
                };
                let missing = names.find(|name| !is_there(name))?;
                let help = self.other_file(asset, &missing, 0).trim_start().to_owned();
                Some((format!("there is no {} {missing}", asset.word()), help))
            }
        }
    }

    /// Whether a table has a row, or could have it, because its file is damaged.
    fn has_row(&self, table: &str, row: &str) -> bool {
        let rows = self.scene.table(table);
        self.damaged.tables.contains_key(table) || rows.is_some_and(|rows| rows.row(row).is_some())
    }

    /// Tells about a row with almost the same name, or about all there are.
    fn other_row(&self, table: &str, row: &str) -> String {
        let rows = self.scene.table(table).map_or(&[][..], |table: &DataTable| &table.rows);
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        if names.is_empty() { "It has none yet.".to_owned() } else { what_there_is(row, &names) }
    }

    fn missing_rows_in_code(&self) -> Vec<Finding> {
        let is_table = |name: &str| self.tables.iter().any(|table| table.name == name);
        let missing = self
            .code
            .rows()
            .filter(|(_, row)| is_table(&row.table) && !self.has_row(&row.table, &row.name));
        let finding = |(file, row): (&str, &RowMention)| {
            let (table, name) = (&row.table, &row.name);
            let goal = Goal::Code(file.to_owned(), row.line, row.column);
            let text = format!("The table {table} has no row called {name}");
            Finding { goal, ..warning(text, self.other_row(table, name)) }
        };
        missing.map(finding).collect()
    }
}

/// What is in a list, or the kind itself.
fn innermost(kind: &FieldKind) -> &FieldKind {
    match kind {
        FieldKind::List(inner) => innermost(inner),
        kind => kind,
    }
}

/// Whether the editor finds names of this kind that are missing, so that the game does not have
/// to say it as well.
pub fn is_checked_here(kind: &FieldKind) -> bool {
    matches!(innermost(kind), FieldKind::Row(_) | FieldKind::Scene)
}

pub fn forget_cell(table: &str, row: &str, field: &str) -> Option<(&'static str, Repair)> {
    let (table, row, field) = (table.to_owned(), row.to_owned(), field.to_owned());
    Some(("Use the default", Repair::ForgetCell { table, row, field }))
}

fn column_gone(info: &ComponentInfo, field: &str, rows: &[&DataRow]) -> Finding {
    let table = &info.name;
    let fits = |to: &&FieldInfo| {
        rows.iter().any(|row| {
            let value = row.field(field).unwrap_or_default();
            row.field(&to.name).is_none() && check(&to.kind, value).is_some()
        })
    };
    let moving = info.fields.iter().filter(fits).map(|to| {
        let (table, field, to) = (table.clone(), field.to_owned(), to.name.clone());
        (format!("Move to {}", title(&to)), Repair::MoveColumn { table, field, to })
    });
    let mut ways: Vec<(String, Repair)> = moving.collect();
    let forget = Repair::ForgetColumn { table: table.clone(), field: field.to_owned() };
    let repair = if ways.is_empty() {
        ("Remove the values", forget)
    } else {
        ways.push(("Remove them".to_owned(), forget));
        ("Move the values", Repair::Choose(ways))
    };
    let names: Vec<&str> = rows.iter().take(3).map(|row| row.name.as_str()).collect();
    let more = rows.len().saturating_sub(names.len());
    let more = if more == 0 { String::new() } else { format!(" and {more} more") };
    let details = format!("The game leaves out the values of {}{more}.", names.join(", "));
    let text = format!("{} has no field {}", title(table), title(field).to_lowercase());
    Finding {
        goal: Goal::Row(table.clone(), rows[0].name.clone()),
        repair: Some(repair),
        ..warning(text, details)
    }
}
