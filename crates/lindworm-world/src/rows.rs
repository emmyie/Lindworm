//! Tables of data, such as items, waves and prices.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::marker::PhantomData;
use core::ops::Index;

use lindworm_sim::{Rng, StateHash, StateHasher};

use crate::text::{escape, unescape};
use crate::{Component, Field, FieldValue, Kind, Objects, SceneError};

const HEADER: &str = "lindworm-table 1";

/// One row of a table of data. Derive it with `#[derive(Row)]`, and name the table in
/// [`project!`](crate::project).
pub trait Row: Component {}

/// A [`Row`] that a game has a table for. [`project!`](crate::project) takes care of it.
pub trait InTable: Row {
    const TABLE: &'static str;
}

/// A table of data that the editor shows, such as all items of a game. Rules only read it,
/// and it never changes while the game runs.
///
/// ```
/// use lindworm_world::{DataTable, Fx, Project, Row, Scene, fx};
/// # extern crate lindworm_world as lindworm;
///
/// #[derive(Row)]
/// pub struct Weapon {
///     #[default(10)]
///     pub damage: Fx,
///     pub price: i32,
/// }
///
/// lindworm::project! {
///     components {}
///     tables { weapons: Weapon }
///     systems {}
/// }
///
/// # fn main() {
/// # let text = "lindworm-table 1\n\nrow bow\n  price 30\n\nrow axe\n  damage 16\n";
/// # let tables = vec![DataTable::parse("weapons", text).unwrap()];
/// # let (world, issues) = World::load(0, &Scene { tables, ..Scene::default() });
/// # assert_eq!(issues, []);
/// assert_eq!(world.weapons["axe"].damage, fx!(16));
/// let cheap = world.weapons.iter().filter(|(_, weapon)| weapon.price < 20);
/// # assert_eq!(cheap.map(|(name, _)| name).collect::<Vec<_>>(), ["axe"]);
/// # }
/// ```
pub struct Rows<T>(Arc<Filled<T>>);

struct Filled<T> {
    /// In the order of the file.
    rows: Vec<(String, T)>,
    places: BTreeMap<String, u32>,
}

impl<T> Clone for Rows<T> {
    fn clone(&self) -> Rows<T> {
        Rows(self.0.clone())
    }
}

impl<T> Default for Rows<T> {
    fn default() -> Rows<T> {
        Rows(Arc::new(Filled { rows: Vec::new(), places: BTreeMap::new() }))
    }
}

impl<T> Rows<T> {
    pub fn is_empty(&self) -> bool {
        self.0.rows.is_empty()
    }

    pub fn len(&self) -> i32 {
        self.0.rows.len() as i32
    }

    /// Every row with its name, in the order of the table.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&str, &T)> {
        self.0.rows.iter().map(|(name, row)| (name.as_str(), row))
    }

    pub fn get(&self, name: &str) -> Option<&T> {
        self.0.places.get(name).and_then(|place| self.at(*place as i32))
    }

    /// The row that a field of a component names, if it names one.
    pub fn of(&self, row: &RowOf<T>) -> Option<&T> {
        self.get(&row.name)
    }

    /// A row by its number, counted from 0. This suits waves and levels.
    pub fn at(&self, number: i32) -> Option<&T> {
        self.with_name(number).map(|(_, row)| row)
    }

    /// The name of the row with a number.
    pub fn name_at(&self, number: i32) -> Option<&str> {
        self.with_name(number).map(|(name, _)| name)
    }

    /// Any row with its name, as in `world.weapons.random(&mut world.random)`. There is none
    /// if the table is empty.
    pub fn random(&self, random: &mut Rng) -> Option<(&str, &T)> {
        if self.is_empty() {
            return None;
        }
        self.with_name(random.below(self.len() as u32) as i32)
    }

    #[expect(clippy::disallowed_types, reason = "turns a number into a place in a list")]
    fn with_name(&self, number: i32) -> Option<(&str, &T)> {
        let place = usize::try_from(number).ok()?;
        self.0.rows.get(place).map(|(name, row)| (name.as_str(), row))
    }
}

impl<T: InTable> Index<&str> for Rows<T> {
    type Output = T;

    /// # Panics
    ///
    /// If there is no such row.
    #[track_caller]
    fn index(&self, name: &str) -> &T {
        match self.get(name) {
            Some(row) => row,
            None => panic!("the table `{}` has no row called `{name}`", T::TABLE),
        }
    }
}

impl<T: InTable> Index<&RowOf<T>> for Rows<T> {
    type Output = T;

    /// # Panics
    ///
    /// If there is no such row, also if none was chosen.
    #[track_caller]
    fn index(&self, row: &RowOf<T>) -> &T {
        &self[row.name.as_str()]
    }
}

/// The name of a row in a table, for a field that says which weapon somebody has. The editor
/// shows a list of all rows for it.
///
/// ```
/// # use lindworm_world::{Component, Row, RowOf};
/// # extern crate lindworm_world as lindworm;
/// # #[derive(Row)]
/// # pub struct Weapon { pub price: i32 }
/// # lindworm::project! { components { hero: Hero } tables { weapons: Weapon } systems {} }
/// #[derive(Component)]
/// pub struct Hero {
///     #[default("bow")]
///     pub weapon: RowOf<Weapon>,
/// }
///
/// fn price(world: &World, hero: &Hero) -> i32 {
///     world.weapons[&hero.weapon].price
/// }
/// # fn main() {}
/// ```
pub struct RowOf<T> {
    name: String,
    row: PhantomData<fn() -> T>,
}

impl<T> RowOf<T> {
    /// Empty if none was chosen.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_empty(&self) -> bool {
        self.name.is_empty()
    }
}

impl<T> From<&str> for RowOf<T> {
    fn from(name: &str) -> RowOf<T> {
        RowOf { name: name.to_owned(), row: PhantomData }
    }
}

// Derived ones would ask for the same of the type of the row.
impl<T> Clone for RowOf<T> {
    fn clone(&self) -> RowOf<T> {
        RowOf::from(self.name())
    }
}

impl<T> Default for RowOf<T> {
    fn default() -> RowOf<T> {
        RowOf::from("")
    }
}

impl<T> PartialEq for RowOf<T> {
    fn eq(&self, other: &RowOf<T>) -> bool {
        self.name == other.name
    }
}

impl<T> Eq for RowOf<T> {}

impl<T> fmt::Debug for RowOf<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.name)
    }
}

impl<T> StateHash for RowOf<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.name.hash_into(hasher);
    }
}

impl<T: InTable> FieldValue for RowOf<T> {
    const KIND: Kind = Kind::Row(T::TABLE);

    fn to_text(&self, _: &Objects) -> String {
        self.name.clone()
    }

    fn from_text(text: &str, _: &Objects) -> Option<RowOf<T>> {
        Some(text.into())
    }
}

/// The [`Rows`] of any table, for code that treats all of them alike.
pub trait AnyRows {
    fn doc(&self) -> &'static str;
    fn fields(&self) -> &'static [Field];

    /// What a new row has in this field.
    fn default_of(&self, field: &str) -> Option<String>;

    /// Takes over the rows of a file, and says what does not fit: the row, the field, and
    /// what is wrong.
    fn fill(&mut self, rows: &[DataRow]) -> Vec<(String, String, String)>;
}

impl<T: Row> AnyRows for Rows<T> {
    fn doc(&self) -> &'static str {
        T::DOC
    }

    fn fields(&self) -> &'static [Field] {
        T::FIELDS
    }

    fn default_of(&self, field: &str) -> Option<String> {
        T::default().read(field, &Objects::new())
    }

    fn fill(&mut self, rows: &[DataRow]) -> Vec<(String, String, String)> {
        let mut problems = Vec::new();
        let mut filled = Filled { rows: Vec::new(), places: BTreeMap::new() };
        // A table belongs to no scene, so its fields cannot name an object.
        let objects = Objects::new();
        for (row, place) in rows.iter().zip(0..) {
            let mut values = T::default();
            let (bases, problem) = bases(row, rows);
            problems.extend(problem.map(|problem| (row.name.clone(), String::new(), problem)));
            for from in bases.iter().rev() {
                for (field, text) in &from.fields {
                    let written = values.write(field, text, &objects);
                    // A row that builds on this one has the same problem.
                    if let Some(problem) = written.err().filter(|_| from.name == row.name) {
                        problems.push((row.name.clone(), field.clone(), problem));
                    }
                }
            }
            filled.places.insert(row.name.clone(), place);
            filled.rows.push((row.name.clone(), values));
        }
        self.0 = Arc::new(filled);
        problems
    }
}

/// A row, the one that it builds on, the one that this builds on, and so on. If that leads
/// nowhere or in a circle, it also says so.
fn bases<'a>(row: &'a DataRow, rows: &'a [DataRow]) -> (Vec<&'a DataRow>, Option<String>) {
    let mut bases = Vec::from([row]);
    let mut next = row.base.as_ref();
    while let Some(name) = next {
        if bases.iter().any(|known| known.name == *name) {
            return (bases, Some("it builds on itself, through the rows it is based on".into()));
        }
        let Some(base) = rows.iter().find(|other| other.name == *name) else {
            return (bases, Some(format!("there is no row `{name}` for it to build on")));
        };
        bases.push(base);
        next = base.base.as_ref();
    }
    (bases, None)
}

/// The rows of a table as text. The editor keeps each table in a file of its own, such as
/// `tables/weapons.table`.
///
/// ```
/// use lindworm_world::DataTable;
///
/// let text = "lindworm-table 1
///
/// row bow
///   price 30
///
/// row long bow
///   as bow
///   damage 16
/// ";
/// let weapons = DataTable::parse("weapons", text).unwrap();
/// assert_eq!(weapons.row("long bow").unwrap().field("damage"), Some("16"));
/// assert_eq!(weapons.write(), text);
/// ```
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct DataTable {
    /// The name that rules know it by, such as `weapons`.
    pub name: String,
    pub rows: Vec<DataRow>,
}

/// A row with the fields that differ from the defaults, or from the row that it builds on.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct DataRow {
    pub name: String,
    /// Another row of the same table, whose values it has where it has none of its own.
    pub base: Option<String>,
    pub fields: Vec<(String, String)>,
}

impl DataRow {
    pub fn field(&self, name: &str) -> Option<&str> {
        let (_, value) = self.fields.iter().find(|(field, _)| field == name)?;
        Some(value)
    }
}

/// In front of the row that another one builds on. No field can have this name, because it is
/// a word of Rust.
const BASE: &str = "as";

impl DataTable {
    pub fn new(name: &str) -> DataTable {
        DataTable { name: name.to_owned(), rows: Vec::new() }
    }

    pub fn row(&self, name: &str) -> Option<&DataRow> {
        self.rows.iter().find(|row| row.name == name)
    }

    /// What a row has from the rows that it builds on. Nothing if none of them says anything
    /// about this field.
    pub fn inherited(&self, row: &DataRow, field: &str) -> Option<&str> {
        let base = self.row(row.base.as_deref()?)?;
        bases(base, &self.rows).0.into_iter().find_map(|base| base.field(field))
    }

    /// Whether a row builds on another one, also through others. It then cannot be the base
    /// of that one.
    pub fn builds_on(&self, row: &str, other: &str) -> bool {
        let row = self.row(row);
        row.is_some_and(|row| bases(row, &self.rows).0.iter().any(|base| base.name == other))
    }

    /// # Errors
    ///
    /// If the text is something else, with the first line that is wrong.
    pub fn parse(name: &str, text: &str) -> Result<DataTable, SceneError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(SceneError { line: 1, problem: "expected `lindworm-table 1`" });
        }
        let mut table = DataTable::new(name);
        for (line, number) in lines.zip(2..) {
            table.read_line(line).map_err(|problem| SceneError { line: number, problem })?;
        }
        Ok(table)
    }

    pub fn write(&self) -> String {
        let lines = self.lines().into_iter();
        let lines = lines.map(|line| {
            let gap = if line.starts_with(' ') { "" } else { "\n" };
            format!("{gap}{line}\n")
        });
        format!("{HEADER}\n{}", lines.collect::<String>())
    }

    pub(crate) fn read_line(&mut self, line: &str) -> Result<(), &'static str> {
        let content = line.trim_start_matches(' ');
        if content.trim().is_empty() {
            return Ok(());
        }
        let (word, rest) = content.split_once(' ').unwrap_or((content, ""));
        match line.len() - content.len() {
            0 if word == "row" => {
                let name = unescape(rest);
                if name.is_empty() || self.row(&name).is_some() {
                    return Err("expected `row` and a name that no other row has");
                }
                self.rows.push(DataRow { name, ..DataRow::default() });
            }
            2 => {
                let row = self.rows.last_mut().ok_or("expected a `row` first")?;
                if word == BASE {
                    let is_first = row.base.is_none() && row.fields.is_empty();
                    row.base = Some(unescape(rest)).filter(|name| is_first && !name.is_empty());
                    return row.base.as_ref().map(|_| ()).ok_or(
                        "expected `as` and the name of another row before all fields, and only once",
                    );
                }
                if row.field(word).is_some() {
                    return Err("the row already has this field");
                }
                row.fields.push((word.to_owned(), unescape(rest)));
            }
            _ => return Err("expected `row` and its name, or two spaces and a field"),
        }
        Ok(())
    }

    /// The lines of its file, without the first one and without gaps.
    pub(crate) fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for DataRow { name, base, fields } in &self.rows {
            lines.push(format!("row {}", escape(name)));
            lines.extend(base.iter().map(|base| format!("  {BASE} {}", escape(base))));
            for (field, value) in fields {
                lines.push(format!("  {field} {}", escape(value)));
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use super::*;

    fn table(text: &str) -> Result<DataTable, SceneError> {
        DataTable::parse("items", &format!("{HEADER}\n{text}"))
    }

    #[test]
    fn a_damaged_table_names_the_line() {
        for (text, line) in [
            ("row", 2),
            ("row bow\nrow bow", 3),
            ("  price 3", 2),
            ("row bow\n  price 3\n  price 4", 4),
            ("row bow\n    price 3", 3),
            ("row bow\n  as", 3),
            ("row bow\n  as axe\n  as axe", 4),
            ("row bow\n  price 3\n  as axe", 4),
            ("bow\n", 2),
        ] {
            assert_eq!(table(text).unwrap_err().line, line, "{text}");
        }
        assert_eq!(DataTable::parse("items", "row bow").unwrap_err().line, 1);
    }

    #[test]
    fn every_name_and_value_survives_its_file() {
        let field = |value: &str| ("about".to_owned(), value.to_string());
        let rows = ["bow", "two words", " \\n", "Größe"].map(|name| DataRow {
            name: name.to_owned(),
            base: Some("another \\ one".to_owned()),
            fields: vec![field("one\ntwo \\ three ")],
        });
        let table = DataTable { name: "items".to_owned(), rows: rows.to_vec() };
        assert_eq!(DataTable::parse("items", &table.write()), Ok(table));
    }
}
