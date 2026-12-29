//! Lets many objects look at the world and decide something, on all cores.
//!
//! While they do, nothing in the world changes, so it does not matter who decides first. The
//! rule then goes through what they decided, in the order of the list, and changes the world.

use alloc::vec::Vec;
use core::mem::replace;
use core::ops::Range;

use lindworm_crew::each_block;
use lindworm_sim::EntityId;

use crate::Project;

/// The list is cut into about this many blocks. Fewer would leave threads idle, and more would
/// take turns too often. With fewer objects than this, each is a block of its own, which is what
/// a few long decisions need.
const BLOCKS: u32 = 64;

/// What [`project!`](crate::project) makes `world.think_together` of. `empty` takes the place of
/// the world while the threads have it.
pub fn think_together<W, T>(
    world: &mut W,
    empty: W,
    ids: Vec<EntityId>,
    decide: impl Fn(&W, EntityId) -> T + Send + Sync + 'static,
) -> Vec<(EntityId, T)>
where
    W: Project + Send + Sync + 'static,
    T: Send + 'static,
{
    let count = ids.len() as u32;
    let size = count.div_ceil(BLOCKS).max(1);
    world.indexed().index.share(true);
    let data = (replace(world, empty), ids);
    let ((shared, ids), decided) = each_block(data, count, size, move |(world, ids), some| {
        some_of(ids, some).map(|id| decide(world, *id)).collect::<Vec<T>>()
    });
    *world = shared;
    world.indexed().index.share(false);
    ids.into_iter().zip(decided.into_iter().flatten()).collect()
}

pub(crate) fn some_of<T>(items: &[T], places: Range<u32>) -> impl Iterator<Item = &T> {
    items.iter().skip(places.start as _).take(places.len())
}
