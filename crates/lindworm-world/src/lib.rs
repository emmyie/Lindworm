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

mod acoustics;
mod actions;
mod blocks;
mod camera;
mod color;
mod component;
mod debug;
mod difference;
mod drawing;
mod field;
mod form;
mod game_settings;
mod interface;
mod keys;
mod languages;
mod layers;
mod line;
mod list;
mod load;
mod objects;
mod pads;
mod particles;
mod path;
mod physics;
mod picture;
mod project;
mod random_player;
mod rebuild;
mod regions;
mod resting;
mod rows;
mod run_file;
mod saved;
mod scene;
mod settings;
mod sheet;
mod sound;
mod sprite;
mod text;
mod think;
mod tiles;
mod timer;
mod trail;
mod transition;
mod tween;
mod view;
mod ways;
mod writing;

pub use acoustics::{Acoustics, Effects};
pub use actions::{Action, ActionKind, Actions, Binding, Key, Stick, Translation, is_action_name};
pub use blocks::{Body, Collider, Hinge, Place, Rail, Rope, Shape};
pub use camera::Camera;
pub use color::Color;
pub use component::{AnyTable, Component};
pub use debug::{DebugDrawing, DebugValue, Mark, MarkForm};
pub use drawing::{Backdrop, Drawing};
pub use field::{Field, FieldValue, Kind};
pub use form::{Form, Outline, Points};
pub use game_settings::{GameSettings, is_code as is_language_code};
pub use interface::{
    Area, Bar, Does, Entry, Liveliness, Overlay, Pages, Picker, Pin, PushButton, Sets, Side,
    Slider, Stack,
};
pub use keys::{Asked, Button, Keys, Pad, PadBits, Pointer, Ways, Wish, way_of_keys};
pub use languages::{Language, Translated, without_values};
pub use layers::Layers;
pub use lindworm_derive::{Choice, Component, Row};
pub use lindworm_sim::{
    Angle, Before, EntityId, Fx, Game, Rng, Sim, StateHash, StateHasher, System, Table, Tick, Vec2,
    Watch, fx, vec2,
};
pub use line::Line;
pub use list::{quoted as list_item, split as split_list};
pub use load::{Issue, check, rewrite};
pub use objects::{Log, Object, Objects};
pub use pads::Pads;
pub use particles::{AreaForm, Dot, Particles};
pub use path::Path;
pub use physics::{Hit, Moving, Touch, Touches, physics};
pub use picture::{Frame, Item, Look, Painted, Picture, Swap, Swarm, Writing, longest};
pub use project::{Blocks, Bot, Check, Project, STEP, TICKS_PER_SECOND};
pub use random_player::RandomPlayer;
pub use regions::{
    FarObjects, Generator, Land, LandRef, Layer, MemoryLand, NewLand, NewObject, Patch, Region,
    RegionKey, Regions, Seeded, between, join, split,
};
pub use resting::{Far, Resting, WhenFar};
pub use rows::{AnyRows, DataRow, DataTable, InTable, Row, RowOf, Rows};
pub use run_file::{ENGINE_VERSION, RunFile};
pub use saved::Saved;
pub use scene::{MAIN, Part, Scene, SceneError, SceneFile, SceneObject};
pub use settings::{Chosen, Settings};
pub use sheet::{Clip, Ground, Sheet, TileMotion, is_clip_name};
pub use sound::{Going, Heard, Play, Sound, SoundFile, Sounds, Soundscape};
pub use sprite::{Animation, Frames, PictureFile, Sprite};
pub use tiles::{
    Cell, CellRow, CellSide, Cells, CellsWriter, Edge, Grid, Joints, Mapped, Paint, Quarters, Tile,
    TileForm, TileKind, Tiles, edges, paint, paint_while,
};
pub use timer::{Lifetime, Timer};
pub use trail::{Bend, Ribbon, Trail};
pub use transition::Transition;
pub use tween::{Ease, Plays, Tween};
pub use ways::{AtEnd, Follower, Others, Pathfinder, Route, RouteEnd, Track, Walk};
pub use writing::{Align, FontFile, Piece, Text, Vertical, pieces, with_values};

/// What the macros need.
#[doc(hidden)]
pub mod __private {
    pub use crate::camera::Filming;
    pub use crate::difference::describe_difference;
    pub use crate::drawing::drift;
    pub use crate::field::{unknown_field, write_field};
    pub use crate::interface::{
        Arranged, Interface, TABLES as INTERFACE_TABLES, arrange, finish_interface, held_by,
        is_in_sight, order_by_place, pinned, show_at_rest, use_interface,
    };
    pub use crate::keys::rebuilt_keys;
    pub use crate::load::{add_scene, load, open_level};
    pub use crate::particles::{Emitting, Loose, emit_for_editor, keep_for_editor};
    pub use crate::physics::{Index, Indexed};
    pub use crate::project::{
        Beginning, EFFECT_TABLES, Next, Pause, begin_effects, begin_system, begin_tick, bytes,
        end_system, end_tick, move_world, prepare, restart,
    };
    pub use crate::rebuild::Rebuild;
    pub use crate::regions::is_loaded;
    pub use crate::sound::Sounding;
    pub use crate::sprite::Animated;
    pub use crate::think::think_together;
    pub use crate::tiles::{
        cell_at, cell_center, cell_distance, cell_route, cells_beside, cells_in_reach,
        cells_of_kind, set_tile, tile_kind,
    };
    pub use crate::timer::Aging;
    pub use crate::transition::begin_transition;
    pub use crate::tween::{TweenPart, Tweening};
    pub use crate::ways::{Routing, Ways, route, route_of};
    pub use alloc::format;
    pub use alloc::string::String;
    pub use alloc::sync::Arc;
    pub use alloc::vec::Vec;
}
