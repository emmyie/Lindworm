//! Lines and circles for the person who makes the game.

use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{Fx, StateHash, StateHasher, Vec2, hash_fields};

use crate::Color;
use crate::rebuild::Rebuild;

/// Draws over the game what cannot be seen otherwise, such as the way that an enemy
/// wants to go. Everything stays for one tick, so draw it in every tick. The editor
/// shows it, also in runs that you look at again. Exported games do not.
#[derive(Clone, Default)]
pub struct DebugDrawing {
    marks: Vec<Mark>,
}
hash_fields!(DebugDrawing { marks });

impl Rebuild for DebugDrawing {
    fn rebuilt(&self) -> DebugDrawing {
        DebugDrawing { marks: self.marks.clone() }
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

    fn add(&mut self, form: MarkForm, color: Color) {
        self.marks.push(Mark { color, form });
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub(crate) fn begin_tick(&mut self) {
        self.marks.clear();
    }
}
