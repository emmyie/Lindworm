use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{StateHash, StateHasher};

use crate::{FieldValue, Kind, Objects};

/// Names of layers, such as `player, enemy`. A [`Collider`](crate::Collider) says with them
/// what it is, and what it meets.
///
/// ```
/// use lindworm_world::Layers;
///
/// let layers = Layers::from("enemy, flying");
/// assert!(layers.has("enemy") && !layers.has("player"));
/// ```
///
/// There can be as many as you like. Copies share them.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Layers(Option<Arc<[String]>>);

impl Layers {
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn has(&self, name: &str) -> bool {
        self.iter().any(|own| own == name)
    }

    /// The names in the order of the alphabet, each of them once.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().flat_map(|names| names.iter().map(String::as_str))
    }

    /// Whether something that looks for these layers meets something that is in `others`.
    /// Without any names, it looks for everything.
    fn find(&self, others: &Layers) -> bool {
        self.is_empty() || self.iter().any(|name| others.has(name))
    }
}

impl From<&str> for Layers {
    /// Spaces around the names do not matter.
    fn from(text: &str) -> Layers {
        let names = text.split(',').map(str::trim).filter(|name| !name.is_empty());
        let mut names: Vec<String> = names.map(str::to_owned).collect();
        names.sort();
        names.dedup();
        Layers((!names.is_empty()).then(|| names.into()))
    }
}

impl StateHash for Layers {
    fn hash_into(&self, hasher: &mut StateHasher) {
        (self.iter().count() as u32).hash_into(hasher);
        for name in self.iter() {
            name.as_bytes().hash_into(hasher);
        }
    }
}

impl FieldValue for Layers {
    const KIND: Kind = Kind::Layers;

    fn to_text(&self, _: &Objects) -> String {
        self.iter().collect::<Vec<_>>().join(", ")
    }

    fn from_text(text: &str, _: &Objects) -> Option<Layers> {
        Some(Layers::from(text))
    }
}

/// What a collider or a map is, and what it meets.
#[derive(Clone, Copy, PartialEq)]
pub struct Meets<'a> {
    pub layers: &'a Layers,
    pub meets: &'a Layers,
}

impl Meets<'_> {
    /// Whether it says nothing about any layer. Two of these always notice each other.
    pub fn is_plain(self) -> bool {
        self.layers.is_empty() && self.meets.is_empty()
    }

    /// Whether two colliders notice each other. Both have to look for the other one, so that
    /// a shot that only meets enemies passes a player who meets everything.
    pub fn agree(self, other: Meets) -> bool {
        self.meets.find(other.layers) && other.meets.find(self.layers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted_and_there_only_once() {
        let objects = Objects::new();
        let text = |text: &str| Layers::from(text).to_text(&objects);
        assert_eq!(text(" wall,enemy ,, wall,"), "enemy, wall");
        assert_eq!(text(" , "), "");
        assert_eq!(Layers::from("a, b"), Layers::from("b,a"));
        assert_eq!(Layers::from(" "), Layers::default());
    }

    #[test]
    fn both_have_to_look_for_the_other() {
        let new = |layers: &str, meets: &str| [layers, meets].map(Layers::from);
        for (one, other, agree) in [
            (new("", ""), new("", ""), true),
            (new("player", ""), new("enemy", ""), true),
            (new("shot", "enemy, wall"), new("enemy", ""), true),
            (new("shot", "enemy, wall"), new("player", ""), false),
            (new("shot", "enemy"), new("", ""), false),
            (new("shot", "enemy"), new("enemy", "player"), false),
            (new("ghost", "player"), new("player", "ghost, wall"), true),
        ] {
            let [one, other] = [&one, &other].map(|[layers, meets]| Meets { layers, meets });
            assert_eq!((one.agree(other), other.agree(one)), (agree, agree));
            assert!(agree || !one.is_plain() || !other.is_plain());
        }
    }
}
