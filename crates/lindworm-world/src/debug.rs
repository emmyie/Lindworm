//! Lines and circles for the person who makes the game.

use alloc::borrow::ToOwned;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use lindworm_sim::{Fx, StateHash, StateHasher, Vec2, hash_fields};

use crate::Color;
use crate::rebuild::Rebuild;

/// Draws over the game what cannot be seen otherwise, such as the way that an enemy
/// wants to go. Everything stays for one tick, so draw it in every tick. The editor
/// shows it, also in runs that you look at again. Exported games do not.
#[derive(Clone, Default)]
pub struct DebugDrawing {
    marks: Vec<Mark>,
    values: Vec<DebugValue>,
}

/// One of the values of [`DebugDrawing::value`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DebugValue {
    pub name: String,
    pub value: String,
}
hash_fields!(DebugValue { name, value });

impl StateHash for DebugDrawing {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.marks.hash_into(hasher);
        // They came with 0.2.0.
        if !self.values.is_empty() {
            "values".as_bytes().hash_into(hasher);
            self.values.hash_into(hasher);
        }
    }
}

impl Rebuild for DebugDrawing {
    fn rebuilt(&self) -> DebugDrawing {
        DebugDrawing { marks: self.marks.clone(), values: self.values.clone() }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mark {
    pub color: Color,
    pub form: MarkForm,
}
hash_fields!(Mark { color, form });

#[derive(Clone, PartialEq, Debug)]
pub enum MarkForm {
    Line {
        from: Vec2,
        to: Vec2,
    },
    Rect {
        center: Vec2,
        /// Width and height.
        size: Vec2,
    },
    Circle {
        center: Vec2,
        radius: Fx,
    },
    Text {
        center: Vec2,
        text: String,
    },
}

impl StateHash for MarkForm {
    fn hash_into(&self, hasher: &mut StateHasher) {
        match self {
            MarkForm::Line { from, to } => {
                0u8.hash_into(hasher);
                from.hash_into(hasher);
                to.hash_into(hasher);
            }
            MarkForm::Rect { center, size } => {
                1u8.hash_into(hasher);
                center.hash_into(hasher);
                size.hash_into(hasher);
            }
            MarkForm::Circle { center, radius } => {
                2u8.hash_into(hasher);
                center.hash_into(hasher);
                radius.hash_into(hasher);
            }
            MarkForm::Text { center, text } => {
                3u8.hash_into(hasher);
                center.hash_into(hasher);
                text.hash_into(hasher);
            }
        }
    }
}

impl DebugDrawing {
    pub fn line(&mut self, from: Vec2, to: Vec2, color: Color) {
        self.add(MarkForm::Line { from, to }, color);
    }

    /// The outline of a box. `size` is its width and height.
    pub fn rect(&mut self, center: Vec2, size: Vec2, color: Color) {
        self.add(MarkForm::Rect { center, size }, color);
    }

    pub fn circle(&mut self, center: Vec2, radius: Fx, color: Color) {
        self.add(MarkForm::Circle { center, radius }, color);
    }

    /// Small words. They are as large on the screen in every game.
    pub fn text(&mut self, center: Vec2, text: impl Into<String>, color: Color) {
        self.add(MarkForm::Text { center, text: text.into() }, color);
    }

    /// Something that the statistics of the editor show with its name, such as how many
    /// enemies there are. With the same name again, it takes the place of the one before.
    pub fn value(&mut self, name: &str, value: impl fmt::Display) {
        let value = value.to_string();
        match self.values.iter_mut().find(|known| known.name == name) {
            Some(known) => known.value = value,
            None => self.values.push(DebugValue { name: name.to_owned(), value }),
        }
    }

    pub fn values(&self) -> &[DebugValue] {
        &self.values
    }

    fn add(&mut self, form: MarkForm, color: Color) {
        self.marks.push(Mark { color, form });
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub(crate) fn begin_tick(&mut self) {
        self.marks.clear();
        self.values.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_takes_the_place_of_the_one_before() {
        let mut debug = DebugDrawing::default();
        for (name, value) in [("Stars", 3), ("Lives", 1), ("Stars", 4)] {
            debug.value(name, value);
        }
        let values = debug.values().iter().map(|it| (it.name.as_str(), it.value.as_str()));
        assert!(values.eq([("Stars", "4"), ("Lives", "1")]));
        assert_eq!(debug.rebuilt().values(), debug.values());
        debug.begin_tick();
        assert!(debug.values().is_empty());
    }
}
