mod area;
mod block;
mod chain;
mod colors;
mod convex;
mod driven;
pub(crate) mod fine;
mod hung;
mod index;
mod inside;
mod joint;
mod line;
mod list;
mod lists;
mod live;
mod map;
mod matrix;
mod near;
mod one_way;
mod pairs;
mod parts;
mod rope;
mod shapes;
mod sleep;
mod solid;
mod solver;
mod squares;
mod steps;
mod still;
mod surface;
mod sweep;
mod tick;
mod touches;
mod world;

use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{Angle, EntityId, Table};

use crate::project::hide;
use crate::{
    Body, Collider, Hinge, Log, Objects, Pathfinder, Place, Project, Rail, Resting, Rope, Scene,
    Tiles,
};
pub(crate) use convex::Convex;
use fine::Fine;
pub use index::{Index, Indexed};
pub(crate) use inside::Inside;
pub use line::{Hit, on_line};
pub(crate) use list::Marks;
pub use near::near;
pub(crate) use solver::STEP as SUBSTEP;
pub(crate) use solver::STEPS as SUBSTEPS;
use solver::{Mover, STEPS};
pub use touches::{Touch, Touches};

/// What [`physics`] reads and changes.
pub struct Moving<'a> {
    pub objects: &'a mut Objects,
    pub place: &'a mut Table<Place>,
    pub body: &'a mut Table<Body>,
    pub collider: &'a mut Table<Collider>,
    pub hinge: &'a mut Table<Hinge>,
    pub rail: &'a mut Table<Rail>,
    pub rope: &'a mut Table<Rope>,
    pub tiles: &'a mut Table<Tiles>,
    pub pathfinder: &'a mut Table<Pathfinder>,
    pub scenes: &'a Arc<Scene>,
    pub touches: &'a mut Touches,
    pub resting: &'a mut Resting,
    pub index: &'a mut Index,
    pub log: &'a mut Log,
}

/// Moves every [`Body`], keeps solid colliders apart, holds hinges together, and
/// finds out what touches what. Put it into the list of systems, after those that
/// set velocities.
pub fn physics(world: &mut impl Project) {
    // This function is generic, so it is compiled as a part of the game. `advance`
    // is not, so it is compiled with the engine, which is optimized even while the
    // game is worked on.
    // Physics looks at everything, and leaves alone what is far by itself.
    let unseen = world.blocks().resting.unseen();
    hide(world, None);
    tick::advance(world.moving());
    hide(world, unseen);
}

/// Whether a collider or a map stops bodies. A map needs no collider, but one that is not solid
/// also counts for its tiles.
pub fn is_solid(collider: &Table<Collider>, id: EntityId) -> bool {
    collider.get(id).is_none_or(|collider| collider.solid)
}

/// The forms of a collider, where they are in the world while nothing moves it. Ways go around
/// them.
pub(crate) fn outlines(id: EntityId, collider: &Collider, place: &Place) -> Vec<Convex> {
    let placed = |part: solver::Part| {
        let along = fine::Fine2::from_turn(part.turn);
        let (center, half, is_round) = (part.offset, part.half, part.is_round);
        let solid = solid::Solid { center, along, half, is_round };
        match part.convex {
            Some(form) => form.placed(&solid),
            None if is_round => Convex::circle(half.x).placed(&solid),
            None => Convex::rect(half).placed(&solid),
        }
    };
    parts::still_parts(id, collider, place).into_iter().map(placed).collect()
}

/// How far a mover can get in the small steps of a tick, for something that reaches
/// this far out, and in one more step, for what speeds up meanwhile. 1/10 is for what
/// stands still at first.
fn haste_of(mover: &Mover, reach: Fine) -> Fine {
    mover.haste(reach) * Fine::ratio(i64::from(STEPS) + 1, 1) + Fine::ratio(1, 10)
}

fn turn(angle: Angle) -> u32 {
    u32::from(angle.raw()) << 16
}

/// The closest angle.
fn angle(turn: u32) -> Angle {
    Angle::from_raw((turn.wrapping_add(1 << 15) >> 16) as u16)
}
