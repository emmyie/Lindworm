//! Objects, components and building blocks for games made with the editor.
//!
//! A game is a list of components and a list of systems, given to [`project!`].
//! It makes the [`World`](project!) struct with one [`Table`] per component. A
//! [`Scene`] is what the editor saves, and what a world starts from.
//!
//! Everything here is part of the rules and follows `docs/DETERMINISM.md`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
// The derives refer to this crate by the name that games use for it.
extern crate self as lindworm;

mod actions;
mod blocks;
mod color;
mod component;
mod field;
mod keys;
mod load;
mod objects;
mod physics;
mod picture;
mod project;
mod scene;
mod sheet;
mod sprite;

pub use actions::{Action, ActionKind, Actions, Binding, Key, Stick, Translation, is_action_name};
pub use blocks::{Body, Camera, Collider, Form, Hinge, Place, Shape, Text};
pub use color::Color;
pub use component::{AnyTable, Component};
pub use field::{Field, FieldValue, Kind};
pub use keys::{Asked, Button, Keys, Pad, Wish, way_of_keys};
pub use lindworm_derive::{Choice, Component};
pub use lindworm_sim::{
    Angle, EntityId, Fx, Game, Rng, Sim, StateHash, StateHasher, System, Table, Tick, Vec2, fx,
    vec2,
};
pub use load::{Issue, check};
pub use objects::{Log, Object, Objects};
pub use physics::{Moving, Touch, Touches, physics};
pub use picture::{Frame, Item, Look, Picture};
pub use project::{Blocks, Bot, Project, STEP, TICKS_PER_SECOND};
pub use scene::{MAIN, Part, Scene, SceneError, SceneFile, SceneObject};
pub use sheet::{Clip, Sheet, is_clip_name};
pub use sprite::{Animation, Frames, PictureFile, Sprite};

/// What the macros need.
#[doc(hidden)]
pub mod __private {
    pub use crate::field::{unknown_field, write_field};
    pub use crate::load::{add_scene, load, open_level};
    pub use crate::project::{
        Beginning, Next, begin_tick, end_system, end_tick, know_actions, restart,
    };
    pub use crate::sprite::Animated;
    pub use alloc::format;
    pub use alloc::string::String;
    pub use alloc::sync::Arc;
    pub use alloc::vec::Vec;
}
