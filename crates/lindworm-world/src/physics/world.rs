//! What a tick of physics reads about the world.

use alloc::sync::Arc;
use core::mem::take;

use lindworm_sim::{EntityId, StateHash, StateHasher, Table, Vec2};

use super::fine::Fine2;
use super::list::{List, at};
use super::map::Map;
use super::touches::HoldKind;
use super::{Moving, is_solid};
use crate::layers::Meets;
use crate::{Body, Collider, Hinge, Objects, Place, Rail, Rope, Scene, Tiles};
use crate::{Others, Pathfinder};

/// Where the ends of a rope are tied.
pub struct Tied {
    pub start: Fine2,
    /// The end on the object, and the far one.
    pub near: Vec2,
    pub far: Vec2,
    /// What the far end is on, if that is an object.
    pub target: Option<EntityId>,
    /// Sums up all that the rope hangs on.
    pub seal: u64,
}

/// The tables that a tick works with. It takes them out of the world and puts them back, so that
/// they are its own meanwhile, and several threads can read them at the same time.
///
/// If a tick panics, they are gone. The world is not used any more then.
pub struct World {
    pub objects: Objects,
    pub place: Table<Place>,
    pub body: Table<Body>,
    pub collider: Table<Collider>,
    pub hinge: Table<Hinge>,
    pub rail: Table<Rail>,
    pub rope: Table<Rope>,
    tiles: Table<Tiles>,
    pathfinder: Table<Pathfinder>,
    pub scenes: Arc<Scene>,
    maps: List<Known>,
}

/// A map that something can meet. Without solid tiles, a map only is something to look at.
struct Known {
    object: EntityId,
    /// Which sheet of the scenes it has.
    sheet: u32,
    /// The same as in a [`Map`].
    place: Place,
    size: Vec2,
    is_solid: bool,
    /// Whether it is solid and belongs to no body.
    is_wall: bool,
}

/// A collider that a tick looks at.
pub struct Own {
    pub id: EntityId,
    pub place: Place,
    /// The object whose body it belongs to.
    pub body: Option<EntityId>,
}

impl World {
    pub fn take(moving: &mut Moving) -> World {
        let mut world = World {
            objects: take(moving.objects),
            place: take(moving.place),
            body: take(moving.body),
            collider: take(moving.collider),
            hinge: take(moving.hinge),
            rail: take(moving.rail),
            rope: take(moving.rope),
            tiles: take(moving.tiles),
            pathfinder: take(moving.pathfinder),
            scenes: Arc::clone(moving.scenes),
            maps: List::new(),
        };
        world.maps =
            world.tiles.iter().filter_map(|(id, tiles)| world.look_at(id, tiles)).collect();
        world
    }

    fn look_at(&self, object: EntityId, tiles: &Tiles) -> Option<Known> {
        let mut sheets = (0..).zip(&self.scenes.sheets);
        let (number, sheet) = sheets.find(|(_, sheet)| sheet.picture == tiles.picture.0)?;
        if sheet.forms.is_empty() {
            return None;
        }
        let place = self.objects.place(&self.place, object);
        let Map { place, size, .. } = Map::new(object, tiles, Some(sheet), &place);
        let is_solid = is_solid(&self.collider, object);
        let is_wall = is_solid && self.body_of(object).is_none();
        Some(Known { object, sheet: number, place, size, is_solid, is_wall })
    }

    pub fn put_back(self, moving: &mut Moving) {
        *moving.objects = self.objects;
        *moving.place = self.place;
        *moving.body = self.body;
        *moving.collider = self.collider;
        *moving.hinge = self.hinge;
        *moving.rail = self.rail;
        *moving.rope = self.rope;
        *moving.tiles = self.tiles;
        *moving.pathfinder = self.pathfinder;
    }

    /// Where the two ends of a rope are tied. `start` is where the object was when the rope was
    /// first laid out, if it was.
    pub fn tied(&self, object: EntityId, rope: &Rope, start: Option<Fine2>) -> Tied {
        let own = self.objects.place(&self.place, object);
        let near = own.point(rope.at);
        let target = rope.to.filter(|to| *to != object && self.objects.get(*to).is_some());
        let start = start.unwrap_or_else(|| own.position.into());
        let far = match target {
            Some(to) => self.objects.place(&self.place, to).point(rope.there),
            None => (start + Fine2::from(rope.there)).to_vec(),
        };
        // Anything that is different here means that the rope has to move again. What has a body
        // says so itself, by moving its end of the rope.
        let mut hasher = StateHasher::new();
        rope.hash_into(&mut hasher);
        let ends = [(Some(object), near), (target, far)];
        for (end, at) in ends {
            if end.and_then(|end| self.body_of(end)).is_none() {
                at.hash_into(&mut hasher);
            }
        }
        Tied { start, near, far, target, seal: hasher.finish() }
    }

    /// Whether what a hinge or a rail of this object holds together can hit each other.
    pub fn collide(&self, object: EntityId, kind: HoldKind) -> bool {
        match kind {
            HoldKind::Hinge => self.hinge.get(object).is_some_and(|hinge| hinge.collides),
            HoldKind::Rail => self.rail.get(object).is_some_and(|rail| rail.collides),
        }
    }

    /// Whether two walk, and one of them walks through others, so that they do not stop each
    /// other.
    pub fn pass(&self, objects: [EntityId; 2]) -> bool {
        let [one, other] = objects.map(|id| self.pathfinder.get(id));
        one.zip(other).is_some_and(|(one, other)| {
            one.others == Others::Passes || other.others == Others::Passes
        })
    }

    /// The objects with a map that something can meet.
    pub fn with_maps(&self) -> impl Iterator<Item = EntityId> {
        self.maps.iter().map(|map| map.object)
    }

    /// Every map that something can meet. Whatever moves is where it was at the start of the tick.
    pub fn maps(&self) -> impl Iterator<Item = Map<'_>> {
        self.maps.iter().map(|map| self.map_of(map))
    }

    pub fn map(&self, number: u32) -> Map<'_> {
        self.map_of(&self.maps[number])
    }

    fn map_of(&self, known: &Known) -> Map<'_> {
        let Known { object, sheet, size, is_solid, .. } = *known;
        let sheet = at(&self.scenes.sheets, sheet);
        Map {
            object,
            tiles: &self.tiles[object],
            sheet,
            place: known.place.clone(),
            size,
            is_solid,
        }
    }

    /// The solid maps that have no body.
    pub fn walls(&self) -> impl Iterator<Item = Map<'_>> {
        self.maps.iter().filter(|map| map.is_wall).map(|map| self.map_of(map))
    }

    /// The object with the body that something belongs to: itself, or the closest one around it.
    pub fn body_of(&self, id: EntityId) -> Option<EntityId> {
        let mut around = core::iter::once(id).chain(self.objects.parents(id));
        around.find(|id| self.body.has(*id) && self.place.has(*id))
    }

    pub fn own(&self, id: EntityId) -> Own {
        Own { id, place: self.objects.place(&self.place, id), body: self.body_of(id) }
    }

    /// What a collider meets. One that is gone meets everything.
    pub fn agree(&self, objects: [EntityId; 2]) -> bool {
        let [one, other] = objects.map(|id| self.collider.get(id).map(Collider::meets));
        one.zip(other).is_none_or(|(one, other)| one.agree(other))
    }

    /// The same for a collider and a map.
    pub fn agree_with(&self, id: EntityId, map: Meets) -> bool {
        self.collider.get(id).is_none_or(|collider| collider.meets().agree(map))
    }

    /// Whether an object is inside of itself or of something that is gone. It can then be
    /// somewhere else without a change of any object around it.
    pub fn is_in_ring(&self, id: EntityId) -> bool {
        let outermost = self.objects.parents(id).last().unwrap_or(id);
        self.objects.get(outermost).is_none_or(|object| object.parent.is_some())
    }
}
