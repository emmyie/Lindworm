use std::fmt::Write;
use std::iter::repeat_n;

use lindworm_world::{Field, StateHasher};
use serde::{Deserialize, Serialize};

/// Numbers for the state of a whole run, to find where another run differs.
#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Hashes {
    /// Half of the hash of the state, first of the start and then after each tick. Two
    /// runs that differ would have to give the same half on each tick to look the same.
    pub all: Vec<u32>,
    pub tables: Vec<TableHashes>,
    /// The same for the parts of the state that are no component, such as the random
    /// numbers.
    pub parts: Vec<TableHashes>,
}

/// The same for one part of the state, such as all values of one component. These are
/// shorter, because a run has many of them, and only have to say which part differs.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TableHashes {
    /// For a part that is no component, this is its name.
    pub component: String,
    /// Another number if the component has other fields.
    fields: u32,
    /// Four digits for each tick with another hash than before, and `=5` for five ticks
    /// with the same one.
    hashes: String,
}

impl TableHashes {
    pub fn new(component: &str, fields: &[Field], hashes: &[u16]) -> TableHashes {
        let mut hasher = StateHasher::new();
        for field in fields {
            hasher.write(format!("{} {:?}\n", field.name, field.kind).as_bytes());
        }
        let mut text = String::new();
        for same in hashes.chunk_by(|one, next| one == next) {
            let _ = write!(text, " {:04x}", same[0]);
            if same.len() > 1 {
                let _ = write!(text, " ={}", same.len() - 1);
            }
        }
        TableHashes {
            component: component.to_owned(),
            fields: hasher.finish() as u32,
            hashes: text.trim_start().to_owned(),
        }
    }

    pub fn has_same_fields(&self, other: &TableHashes) -> bool {
        self.fields == other.fields
    }

    /// The first tick with other values, of those that both have.
    pub fn first_difference(&self, other: &TableHashes) -> Option<usize> {
        self.numbers().zip(other.numbers()).position(|(one, other)| one != other)
    }

    fn numbers(&self) -> impl Iterator<Item = u16> {
        let mut last = 0;
        self.hashes.split_whitespace().flat_map(move |word| {
            if let Some(count) = word.strip_prefix('=') {
                return repeat_n(last, count.parse().unwrap_or(0));
            }
            last = u16::from_str_radix(word, 16).unwrap_or_default();
            repeat_n(last, 1)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_hashes_are_only_counted() {
        let table = |hashes: &[u16]| TableHashes::new("place", &[], hashes);
        let one = table(&[7, 7, 7, 65535, 0, 0]);
        assert_eq!(one.hashes, "0007 =2 ffff 0000 =1");
        assert_eq!(one.numbers().collect::<Vec<_>>(), [7, 7, 7, 65535, 0, 0]);
        assert_eq!(one.first_difference(&table(&[7, 7, 7, 65535, 0, 1])), Some(5));
        assert_eq!(one.first_difference(&table(&[7, 7])), None, "it has no more ticks");
        assert_eq!(one.first_difference(&table(&[])), None);
    }
}
