//! What a game remembers from one time to the next.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::str::FromStr;

use lindworm_sim::{StateHash, StateHasher};

use crate::rebuild::Rebuild;
use crate::text::{escape, unescape};

/// Progress that stays when the game is closed, such as gold, best scores and what is
/// unlocked. Every value has a name. An exported game finds them again the next time.
///
/// Whole numbers, [`Fx`](crate::Fx), `bool` and `String` can be saved, and lists of them.
///
/// ```
/// # let mut world_saved = lindworm_world::Saved::default();
/// # let saved = &mut world_saved;
/// let gold = saved.get("gold").unwrap_or(0);
/// saved.set("gold", gold + 120);
/// assert_eq!(saved.get("gold"), Some(120));
///
/// saved.set_list("heroes", ["knight", "mage"]);
/// assert!(saved.list::<String>("heroes").contains(&"mage".to_owned()));
/// ```
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Saved {
    /// A single value is a list with one.
    values: BTreeMap<String, Vec<String>>,
}

impl Rebuild for Saved {
    fn rebuilt(&self) -> Saved {
        Saved { values: self.values.clone() }
    }
}

impl StateHash for Saved {
    fn hash_into(&self, hasher: &mut StateHasher) {
        // Games that save nothing keep the hashes that they had before they could.
        if self.values.is_empty() {
            return;
        }
        let lines: Vec<String> = self.lines().collect();
        lines.hash_into(hasher);
    }
}

impl Saved {
    /// The value with this name. There is none if it was never saved, and also if it is
    /// something else than asked for, such as a number that is too large for an `i32`.
    pub fn get<T: FromStr>(&self, name: &str) -> Option<T> {
        match self.values.get(name)?.as_slice() {
            [value] => value.parse().ok(),
            _ => None,
        }
    }

    pub fn set(&mut self, name: &str, value: impl ToString) {
        self.set_list(name, [value]);
    }

    /// The list with this name, which is empty if it was never saved. What is something
    /// else than asked for is left out.
    pub fn list<T: FromStr>(&self, name: &str) -> Vec<T> {
        let values = self.values.get(name).into_iter().flatten();
        values.filter_map(|value| value.parse().ok()).collect()
    }

    /// Replaces the whole list.
    pub fn set_list(&mut self, name: &str, values: impl IntoIterator<Item = impl ToString>) {
        let values: Vec<String> = values.into_iter().map(|value| value.to_string()).collect();
        if values.is_empty() {
            self.remove(name);
        } else {
            self.values.insert(name.to_string(), values);
        }
    }

    pub fn remove(&mut self, name: &str) {
        self.values.remove(name);
    }

    /// Forgets everything, for a player who wants to start over.
    pub fn clear(&mut self) {
        self.values.clear();
    }

    /// The word that its lines start with.
    pub(crate) const WORD: &str = "saved";

    /// One line for each value, such as `saved gold = 120`. A list has several with the
    /// same name.
    pub(crate) fn lines(&self) -> impl Iterator<Item = String> {
        self.values.iter().flat_map(|(name, values)| {
            // Then the first ` = ` is always the one after the name.
            let name = escape(name).replace('=', "\\=");
            values.iter().map(move |value| format!("{} {name} = {}", Self::WORD, escape(value)))
        })
    }

    /// Takes over what follows the word in one of the lines.
    pub(crate) fn read(&mut self, rest: &str) -> Option<()> {
        let (name, value) = rest.split_once(" = ")?;
        self.values.entry(unescape(name)).or_default().push(unescape(value));
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use lindworm_sim::{Fx, fx};

    use super::*;

    fn read_again(saved: &Saved) -> Saved {
        let mut read = Saved::default();
        for line in saved.lines() {
            let rest = line.strip_prefix("saved ").unwrap();
            read.read(rest).unwrap();
        }
        read
    }

    #[test]
    fn every_kind_of_value_is_found_again() {
        let mut saved = Saved::default();
        saved.set("gold", i64::MAX);
        saved.set("speed", fx!(-0.1));
        saved.set("has won", true);
        saved.set("name", "Two\nlines = \\ and an end ");
        saved.set("a = b\\", "");
        saved.set_list("best", [30, 20, 10]);
        let read = read_again(&saved);
        assert_eq!(read, saved);
        assert_eq!(read.get("gold"), Some(i64::MAX));
        assert_eq!(read.get::<Fx>("speed"), Some(fx!(-0.1)));
        assert_eq!(read.get("has won"), Some(true));
        assert_eq!(read.get("name"), Some("Two\nlines = \\ and an end ".to_string()));
        assert_eq!(read.get("a = b\\"), Some(String::new()));
        assert_eq!(read.list::<i32>("best"), [30, 20, 10]);
    }

    #[test]
    fn what_is_not_there_is_not_invented() {
        let mut saved = Saved::default();
        assert_eq!((saved.get::<i32>("gold"), saved.list::<i32>("gold")), (None, Vec::new()));
        saved.set("gold", 3_000_000_000_u64);
        assert_eq!((saved.get::<i32>("gold"), saved.get("gold")), (None, Some(3_000_000_000_i64)));
        saved.set_list("gold", [1, 2]);
        assert_eq!((saved.get::<i32>("gold"), saved.list("gold")), (None, [1, 2].to_vec()));
        saved.set_list("gold", Vec::<i32>::new());
        assert_eq!(saved, Saved::default());
    }

    #[test]
    fn an_empty_one_does_not_change_the_hash() {
        let hash = |saved: &Saved| {
            let mut hasher = StateHasher::default();
            7_u32.hash_into(&mut hasher);
            saved.hash_into(&mut hasher);
            hasher.finish()
        };
        let mut without = StateHasher::default();
        7_u32.hash_into(&mut without);
        let mut saved = Saved::default();
        assert_eq!(hash(&saved), without.finish());
        saved.set("gold", 1);
        let one = hash(&saved);
        saved.set("gold", 2);
        assert!(one != hash(&saved) && one != without.finish());
    }
}
