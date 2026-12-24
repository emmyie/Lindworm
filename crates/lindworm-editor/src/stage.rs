//! Where the objects of a scene are, and the changes that move them.
//!
//! The editor has a world of its own with nothing but the building blocks. It is
//! never run, so scenes can be seen and edited while the code does not build.

use std::collections::{HashMap, HashSet};

use lindworm_document::{Change, Document};
use lindworm_link::{Scenery, number, point, radians};
use lindworm_world::{
    Align, Cell, EntityId, FieldValue, Form, Fx, Objects, Place, Project, Scene, Sheet, Tiles,
    Vec2, edges,
};

lindworm_world::project! {
    components {}
    systems {}
}

/// The smallest size that dragging can make.
const SMALLEST: f32 = 0.05;

pub struct Stage {
    world: World,
    ids: HashMap<u32, EntityId>,
    pub scenery: Scenery,
    /// What the user does not want to see at the moment.
    hidden: HashSet<u32>,
    /// The main scene, which is not on this stage, has a camera.
    pub has_outer_camera: bool,
}

/// A box around an object in the world, turned like the object.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bounds {
    pub center: [f32; 2],
    /// In radians.
    pub angle: f32,
    pub half: [f32; 2],
}

/// What dragging a corner changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sized {
    Shape,
    Sprite,
    Collider,
    Text,
    Camera,
    /// Painted, and not resized. It can be moved and turned.
    Tiles,
    /// A copy with nothing to show itself, but with things inside of it that have.
    /// It can be moved and turned, but not resized.
    Contents,
    /// It has nothing to show, only a place.
    Nothing,
}

impl Stage {
    pub fn new(scene: &Scene) -> Stage {
        Stage::without(scene, HashSet::new())
    }

    pub fn without(scene: &Scene, hidden: HashSet<u32>) -> Stage {
        // What the game's own components hold does not matter here.
        let (world, _) = World::load(0, scene);
        let own = world.objects.iter().filter(|(_, object)| object.part_of.is_none());
        let ids = own.filter_map(|(id, object)| Some((object.scene_id?, id))).collect();
        let mut scenery = lindworm_link::picture(&world.picture());
        if !hidden.is_empty() {
            let id = |entity| placed(&world.objects, EntityId::from_bits(entity));
            scenery.items.retain(|item| id(item.object).is_none_or(|id| !hidden.contains(&id)));
        }
        Stage { world, ids, scenery, hidden, has_outer_camera: false }
    }

    pub fn has_camera(&self) -> bool {
        self.world.camera.iter().next().is_some()
    }

    /// Whether the game looks through this camera. It takes the first one, and
    /// those of the main scene are there before those of a level.
    pub fn is_looked_through(&self, id: u32) -> bool {
        let first = self.world.camera.iter().next().map(|(entity, _)| entity);
        !self.has_outer_camera && first.is_some() && first == self.entity(id)
    }

    pub fn is_hidden(&self, id: u32) -> bool {
        self.hidden.contains(&id)
    }

    pub fn entity(&self, id: u32) -> Option<EntityId> {
        self.ids.get(&id).copied()
    }

    /// The object of the scene that something in the scenery belongs to. For what is
    /// inside of a copy, that is the copy.
    pub fn object(&self, entity: u64) -> Option<u32> {
        placed(&self.world.objects, EntityId::from_bits(entity))
    }

    /// Where the object is in the world.
    pub fn place(&self, id: u32) -> Place {
        let entity = self.entity(id);
        entity.map(|entity| self.world.objects.place(&self.world.place, entity)).unwrap_or_default()
    }

    /// Where things inside of `parent` are measured from.
    fn outer(&self, parent: Option<u32>) -> Place {
        parent.map(|parent| self.place(parent)).unwrap_or_default()
    }

    /// Where the point of the object is that moving it sets.
    pub fn position(&self, id: u32) -> [f32; 2] {
        point(self.place(id).position)
    }

    pub fn sized(&self, id: u32) -> Sized {
        let Some(entity) = self.entity(id) else { return Sized::Nothing };
        match self.sized_entity(entity) {
            Sized::Nothing if self.contents(id).next().is_some() => Sized::Contents,
            sized => sized,
        }
    }

    fn sized_entity(&self, entity: EntityId) -> Sized {
        let world = &self.world;
        if world.shape.has(entity) {
            Sized::Shape
        } else if world.sprite.has(entity) {
            Sized::Sprite
        } else if world.text.has(entity) {
            Sized::Text
        } else if world.tiles.get(entity).is_some_and(|tiles| !tiles.cells.is_empty()) {
            Sized::Tiles
        } else if world.collider.has(entity) {
            Sized::Collider
        } else if world.camera.has(entity) {
            Sized::Camera
        } else {
            Sized::Nothing
        }
    }

    pub fn bounds(&self, id: u32) -> Bounds {
        match self.entity(id) {
            Some(_) if self.sized(id) == Sized::Contents => self.around_contents(id),
            Some(entity) => self.entity_bounds(entity),
            None => Bounds { center: [0.0; 2], angle: 0.0, half: [0.0; 2] },
        }
    }

    fn entity_bounds(&self, entity: EntityId) -> Bounds {
        if self.sized_entity(entity) == Sized::Tiles
            && let Some(area) = self.world.tiles.get(entity).and_then(|tiles| tiles.cells.bounds())
        {
            return self.around_cells(entity, area);
        }
        let place = self.world.objects.place(&self.world.place, entity);
        let size = self.size(entity).unwrap_or([0.0; 2]);
        let scale = point(place.scale);
        let half = [0, 1].map(|axis| (size[axis] * scale[axis]).abs() / 2.0);
        let bounds = Bounds { center: point(place.position), angle: radians(place.angle), half };
        let is_text = self.sized_entity(entity) == Sized::Text;
        let anchor = if is_text { self.anchor(entity) } else { 0.0 };
        Bounds { center: bounds.outer([-anchor * half[0], 0.0]), ..bounds }
    }

    /// Which part of a text is at the place of its object, as in [`DrawnLook::Text`].
    fn anchor(&self, entity: EntityId) -> f32 {
        match self.world.text.get(entity).map(|text| text.align) {
            Some(Align::Left) => -1.0,
            Some(Align::Right) => 1.0,
            Some(Align::Center) | None => 0.0,
        }
    }

    /// What has a size inside of a copy. The frame of a camera is not a part of how
    /// something looks.
    fn contents(&self, id: u32) -> impl Iterator<Item = Bounds> {
        let top = self.entity(id);
        let entities = self.world.objects.iter().map(|(entity, _)| entity);
        let inside = entities.filter(move |entity| {
            Some(*entity) != top && placed(&self.world.objects, *entity) == Some(id)
        });
        let sized = inside
            .filter(|entity| !matches!(self.sized_entity(*entity), Sized::Camera | Sized::Nothing));
        sized.map(|entity| self.entity_bounds(entity))
    }

    /// A box around everything inside of a copy, turned like the copy.
    fn around_contents(&self, id: u32) -> Bounds {
        let place = self.place(id);
        let turned =
            Bounds { center: point(place.position), angle: radians(place.angle), half: [0.0; 2] };
        let corners = self.contents(id).flat_map(|bounds| bounds.corners());
        let (mut least, mut most) = ([f32::MAX; 2], [f32::MIN; 2]);
        for corner in corners.map(|corner| turned.inner(corner)) {
            least = [0, 1].map(|axis| least[axis].min(corner[axis]));
            most = [0, 1].map(|axis| most[axis].max(corner[axis]));
        }
        Bounds {
            center: turned.outer([0, 1].map(|axis| (least[axis] + most[axis]) / 2.0)),
            half: [0, 1].map(|axis| (most[axis] - least[axis]) / 2.0),
            ..turned
        }
    }

    /// Width and height, without the scale of the object.
    fn size(&self, entity: EntityId) -> Option<[f32; 2]> {
        let world = &self.world;
        match self.sized_entity(entity) {
            Sized::Shape => Some(point(world.shape.get(entity)?.size)),
            Sized::Sprite => Some(point(world.sprite.get(entity)?.size)),
            Sized::Collider => Some(point(world.collider.get(entity)?.size)),
            Sized::Text => {
                let text = world.text.get(entity)?;
                let height = number(text.size);
                Some([lindworm_draw::Canvas::text_width(height, &text.text), height])
            }
            // A common shape of screens.
            Sized::Camera => {
                let height = number(world.camera.get(entity)?.height);
                Some([height * lindworm_player::NORMAL_RATIO, height])
            }
            Sized::Tiles | Sized::Contents | Sized::Nothing => None,
        }
    }

    /// The map of an object with its tiles, and what is known about their picture.
    pub fn map(&self, id: u32) -> Option<(EntityId, &Tiles, Option<&Sheet>)> {
        let entity = self.entity(id)?;
        let tiles = self.world.tiles.get(entity)?;
        Some((entity, tiles, self.sheet_of(tiles)))
    }

    fn sheet_of(&self, tiles: &Tiles) -> Option<&Sheet> {
        let sheets = self.world.blocks().sheets;
        sheets.iter().find(|sheet| sheet.picture == tiles.picture.0)
    }

    /// The place where the cells of a map begin, and the way from one cell to the next
    /// one to the right and up.
    fn grid_of(&self, map: EntityId) -> (Bounds, [f32; 2]) {
        let place = self.world.objects.place(&self.world.place, map);
        let (size, scale) = (point(self.world.tiles[map].size), point(place.scale));
        let corner =
            Bounds { center: point(place.position), angle: radians(place.angle), half: [0.0; 2] };
        (corner, [size[0] * scale[0], size[1] * scale[1]])
    }

    /// The cell of a map at a point in the world.
    pub fn cell_at(&self, map: EntityId, at: [f32; 2]) -> Cell {
        self.world.cell_at(map, to_vec(at))
    }

    /// A box around the cells of a map between two corners.
    pub fn around_cells(&self, map: EntityId, [low, high]: [Cell; 2]) -> Bounds {
        let (corner, side) = self.grid_of(map);
        let sum = [low.x + high.x + 1, low.y + high.y + 1].map(|sum| sum as f32 / 2.0);
        let count = [high.x - low.x + 1, high.y - low.y + 1].map(|count| count as f32);
        Bounds {
            center: corner.outer([sum[0] * side[0], sum[1] * side[1]]),
            half: [0, 1].map(|axis| (count[axis] * side[axis]).abs() / 2.0),
            ..corner
        }
    }

    /// The sides of solid tiles that things can touch, as lines in the world. Only those
    /// of cells that are at least partly in `view`.
    pub fn solid_sides(&self, view: Bounds) -> Vec<[[f32; 2]; 2]> {
        let mut sides = Vec::new();
        for (entity, tiles) in self.world.tiles.iter() {
            let is_hidden =
                placed(&self.world.objects, entity).is_some_and(|id| self.is_hidden(id));
            let Some(sheet) = self.sheet_of(tiles).filter(|_| !is_hidden) else { continue };
            let (corner, side) = self.grid_of(entity);
            let corners = view.corners().map(|corner| self.cell_at(entity, corner));
            let [xs, ys] = [corners.map(|cell| cell.x), corners.map(|cell| cell.y)];
            let least = |values: [i32; 4]| values.into_iter().fold(i32::MAX, i32::min);
            let most = |values: [i32; 4]| values.into_iter().fold(i32::MIN, i32::max);
            let low = Cell::new(least(xs), least(ys));
            let high = Cell::new(most(xs), most(ys));
            let corners_at = |cell| {
                let tile = tiles.cells.get(cell)?;
                Some(sheet.form(tile.number)?.corners_of(tile))
            };
            for (cell, _) in tiles.cells.within(low, high) {
                // Corners are counted in halves of a tile.
                let place = |[x, y]: [i8; 2]| {
                    let [x, y] = [(x, cell.x), (y, cell.y)]
                        .map(|(half, cell)| cell as f32 + f32::from(half) / 2.0);
                    corner.outer([x * side[0], y * side[1]])
                };
                let open = edges(cell, corners_at).into_iter().filter(|edge| edge.is_open);
                sides.extend(open.map(|edge| [place(edge.start), place(edge.end)]));
            }
        }
        sides
    }

    /// The part of the world that a camera stays inside of, if it has edges on all
    /// sides.
    pub fn area_of(&self, id: u32) -> Option<Bounds> {
        let camera = self.world.camera.get(*self.ids.get(&id)?)?;
        let half = point(camera.area).map(|side| side / 2.0);
        let bounds = Bounds { center: point(camera.area_center), angle: 0.0, half };
        half.iter().all(|half| *half > 0.0).then_some(bounds)
    }

    /// Every collider as a box in the world, and whether it is round.
    pub fn colliders(&self) -> impl Iterator<Item = (Bounds, bool)> {
        let is_shown = |(entity, _): &(EntityId, &_)| {
            placed(&self.world.objects, *entity).is_none_or(|id| !self.is_hidden(id))
        };
        self.world.collider.iter().filter(is_shown).map(|(entity, collider)| {
            let place = self.world.objects.place(&self.world.place, entity);
            let (size, scale) = (point(collider.size), point(place.scale));
            let mut half = [0, 1].map(|axis| (size[axis] * scale[axis]).abs() / 2.0);
            let is_round = collider.form == Form::Round;
            if is_round {
                half = [half[0].max(half[1]); 2];
            }
            let bounds =
                Bounds { center: point(place.position), angle: radians(place.angle), half };
            (bounds, is_round)
        })
    }

    /// The point where a hinge holds the object, and the middle of the other
    /// object that it hangs on.
    pub fn hinge(&self, id: u32) -> Option<([f32; 2], Option<[f32; 2]>)> {
        let hinge = self.world.hinge.get(self.entity(id)?)?;
        let other = hinge.to.map(|to| self.world.objects.place(&self.world.place, to));
        Some((point(self.place(id).point(hinge.at)), other.map(|place| point(place.position))))
    }

    /// Holds an object at another point in the world.
    pub fn hinge_at(&self, id: u32, at: [f32; 2]) -> Change {
        let place = self.place(id);
        set(id, "hinge", "at", vector(point(place.inner_point(to_vec(at)))))
    }

    /// Puts an object at a place in the world.
    pub fn move_to(&self, document: &Document, id: u32, position: [f32; 2]) -> Change {
        let outer = self.outer(document.parent(id));
        set(id, "place", "position", vector(point(outer.inner_point(to_vec(position)))))
    }

    /// Turns an object to an angle in the world, in radians.
    pub fn turn_to(&self, document: &Document, id: u32, angle: f32) -> Change {
        let outer = radians(self.outer(document.parent(id)).angle);
        let degrees = (angle - outer).to_degrees().rem_euclid(360.0);
        set(id, "place", "angle", decimal(degrees, 1))
    }

    /// Gives an object a new size, and puts its middle at a place.
    pub fn resize_to(&self, document: &Document, id: u32, bounds: Bounds) -> Vec<Change> {
        let scale = point(self.place(id).scale);
        let size = [0, 1].map(|axis| {
            let scale = if scale[axis] == 0.0 { 1.0 } else { scale[axis].abs() };
            bounds.half[axis] * 2.0 / scale
        });
        let anchor = self.entity(id).filter(|_| self.sized(id) == Sized::Text);
        let anchor = anchor.map_or(0.0, |entity| self.anchor(entity));
        let place = bounds.outer([anchor * bounds.half[0], 0.0]);
        let mut changes = vec![self.move_to(document, id, place)];
        match self.sized(id) {
            Sized::Shape => {
                changes.push(set(id, "shape", "size", vector(size)));
                changes.extend(self.resize_collider(id, size));
            }
            Sized::Sprite => {
                changes.push(set(id, "sprite", "size", vector(size)));
                changes.extend(self.resize_collider(id, size));
            }
            Sized::Collider => changes.push(set(id, "collider", "size", vector(size))),
            Sized::Text => changes.push(set(id, "text", "size", decimal(size[1], 2))),
            Sized::Camera => changes.push(set(id, "camera", "height", decimal(size[1], 2))),
            Sized::Tiles | Sized::Contents | Sized::Nothing => {}
        }
        changes
    }

    /// A collider that has the size of the shape or sprite keeps it.
    fn resize_collider(&self, id: u32, size: [f32; 2]) -> Option<Change> {
        let entity = self.entity(id)?;
        let is_same = point(self.world.collider.get(entity)?.size) == self.size(entity)?;
        is_same.then(|| set(id, "collider", "size", vector(size)))
    }

    /// Puts objects inside of `parent` without moving them in the world. `before`
    /// is the object that they come before, or nothing for the end.
    pub fn put_into(
        &self,
        document: &Document,
        ids: &[u32],
        parent: Option<u32>,
        before: Option<u32>,
    ) -> Vec<Change> {
        let order = |id: u32| document.scene().objects.iter().position(|object| object.id == id);
        let end = document.scene().objects.len();
        let outer = self.outer(parent);
        let mut changes = Vec::new();
        for id in ids {
            // Every move shifts the ones that follow. Objects from before the
            // target leave a gap, so that the target moves up by one.
            let target = before.and_then(order).unwrap_or(end);
            let own = order(*id).unwrap_or(end);
            let earlier = ids.iter().take_while(|other| *other != id);
            let from_after =
                earlier.filter(|id| order(**id).is_some_and(|at| at >= target)).count();
            let place = if own < target { target - 1 } else { target + from_after };
            if document.parent(*id) != parent {
                let global = self.place(*id);
                let inner = outer.inner_point(global.position);
                changes.push(set(*id, "place", "position", vector(point(inner))));
                // The others stay as they are if nothing around them is turned or
                // scaled in another way. A copy may take them from its scene.
                let old = self.outer(document.parent(*id));
                if old.angle != outer.angle {
                    let angle = radians(global.angle - outer.angle).to_degrees();
                    changes.push(set(*id, "place", "angle", decimal(angle, 1)));
                }
                if old.scale != outer.scale {
                    let scale = divide(point(global.scale), point(outer.scale));
                    changes.push(set(*id, "place", "scale", vector(scale)));
                }
            }
            changes.push(Change::Move { object: *id, parent, place });
        }
        changes
    }
}

/// The object of the open scene that this one is, or that it came with.
fn placed(objects: &Objects, entity: EntityId) -> Option<u32> {
    let mut object = objects.get(entity)?;
    while let Some(outer) = object.part_of {
        object = objects.get(outer)?;
    }
    object.scene_id
}

impl Bounds {
    /// A point from the world, seen from the middle of the box.
    pub fn inner(&self, at: [f32; 2]) -> [f32; 2] {
        turn([at[0] - self.center[0], at[1] - self.center[1]], -self.angle)
    }

    /// The reverse of [`Bounds::inner`].
    pub fn outer(&self, inner: [f32; 2]) -> [f32; 2] {
        let turned = turn(inner, self.angle);
        [turned[0] + self.center[0], turned[1] + self.center[1]]
    }

    pub fn contains(&self, at: [f32; 2], margin: f32) -> bool {
        let inner = self.inner(at);
        (0..2).all(|axis| inner[axis].abs() <= self.half[axis] + margin)
    }

    pub fn corners(&self) -> [[f32; 2]; 4] {
        [[-1.0, 1.0], [1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]]
            .map(|side: [f32; 2]| self.outer([side[0] * self.half[0], side[1] * self.half[1]]))
    }

    /// Moves the side or corner in the direction `side` to a point in the world.
    /// The other side stays, or moves the other way with `both_sides`.
    pub fn drag(&self, side: [f32; 2], to: [f32; 2], ratio: bool, both_sides: bool) -> Bounds {
        let inner = self.inner(to);
        let mut half = self.half;
        for axis in 0..2 {
            if side[axis] != 0.0 {
                let reach = inner[axis] * side[axis];
                let half_size = if both_sides { reach } else { (reach + self.half[axis]) / 2.0 };
                half[axis] = half_size.max(SMALLEST / 2.0);
            }
        }
        if ratio && self.half.iter().all(|half| *half > 0.0) {
            let growth = [0, 1].map(|axis| half[axis] / self.half[axis]);
            let growth = match (side[0] != 0.0, side[1] != 0.0) {
                (true, false) => growth[0],
                (false, true) => growth[1],
                _ => growth[0].max(growth[1]),
            };
            half = self.half.map(|half| half * growth);
        }
        let shift = [0, 1]
            .map(|axis| if both_sides { 0.0 } else { side[axis] * (half[axis] - self.half[axis]) });
        Bounds { center: self.outer(shift), half, ..*self }
    }
}

pub fn set(object: u32, component: &str, field: &str, value: String) -> Change {
    let (component, field) = (component.to_owned(), field.to_owned());
    Change::SetField { object, component, field, value: Some(value) }
}

/// The closest point on a grid.
pub fn snap(value: f32, step: f32) -> f32 {
    (value / step).round() * step
}

/// A number the way it is stored, with at most this many digits after the point.
pub fn decimal(value: f32, digits: usize) -> String {
    let text = format!("{:.digits$}", value.clamp(-32_000.0, 32_000.0));
    let short = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text.as_str()
    };
    if short == "-0" { "0".to_owned() } else { short.to_owned() }
}

pub fn vector([x, y]: [f32; 2]) -> String {
    format!("{} {}", decimal(x, 3), decimal(y, 3))
}

fn turn([x, y]: [f32; 2], angle: f32) -> [f32; 2] {
    let (sin, cos) = angle.sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

fn divide(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|axis| if b[axis] == 0.0 { a[axis] } else { a[axis] / b[axis] })
}

/// The closest value that rules can use. Only for editing: rules never see a
/// float.
fn from_f32(value: f32) -> Fx {
    Fx::from_raw((value * 65_536.0).round() as i32)
}

fn to_vec(point: [f32; 2]) -> Vec2 {
    Vec2::new(from_f32(point[0]), from_f32(point[1]))
}

/// Reads a value the way the game will, and returns it in its shortest form.
pub fn check<T: FieldValue>(text: &str) -> Option<String> {
    let objects = Objects::new();
    T::from_text(text.trim(), &objects).map(|value| value.to_text(&objects))
}

#[cfg(test)]
mod tests {
    use lindworm_world::Fx;

    use super::*;

    const SCENE: &str = "lindworm-scene 1

object 00000001 Cart
  place
    position 10 0
    angle 90
    scale 2 2
  shape
    size 4 2

object 00000002 Lamp
  in 00000001
  place
    position 1 0
  shape
  collider

object 00000003 Moon
  place
    position -5 3
";

    fn document() -> Document {
        Document::new(Scene::parse(SCENE).unwrap())
    }

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
    }

    #[test]
    fn objects_go_where_the_mouse_is_wherever_they_belong() {
        let mut document = document();
        let stage = Stage::new(document.scene());
        assert!(close(stage.bounds(2).center, [10.0, 2.0]));
        document.apply("Move", [stage.move_to(&document, 2, [7.0, 4.0])]);
        let stage = Stage::new(document.scene());
        assert!(close(stage.bounds(2).center, [7.0, 4.0]), "{:?}", stage.bounds(2));
        document.apply("Turn", [stage.turn_to(&document, 2, 0.0)]);
        assert_eq!(Stage::new(document.scene()).bounds(2).angle, 0.0);
    }

    #[test]
    fn changing_the_parent_keeps_the_place() {
        let mut document = document();
        let stage = Stage::new(document.scene());
        let before = stage.bounds(2);
        document.apply("Move", stage.put_into(&document, &[2], None, Some(1)));
        let order: Vec<u32> = document.scene().objects.iter().map(|object| object.id).collect();
        assert_eq!((order, document.parent(2)), (vec![2, 1, 3], None));
        let after = Stage::new(document.scene()).bounds(2);
        assert!(close(before.center, after.center) && close(before.half, after.half), "{after:?}");
        assert!((before.angle - after.angle).abs() < 0.01);
    }

    #[test]
    fn several_objects_keep_their_order_when_they_move() {
        let objects = (1..=5).map(|id| format!("object {id:08x} {id}\n")).collect::<String>();
        let scene = Scene::parse(&format!("lindworm-scene 1\n{objects}")).unwrap();
        for (moved, before, expected) in [
            (vec![1, 2], Some(5), [3, 4, 1, 2, 5]),
            (vec![4, 5], Some(2), [1, 4, 5, 2, 3]),
            (vec![1, 5], Some(3), [2, 1, 5, 3, 4]),
            (vec![2, 3], None, [1, 4, 5, 2, 3]),
        ] {
            let mut document = Document::new(scene.clone());
            let stage = Stage::new(document.scene());
            document.apply("Move", stage.put_into(&document, &moved, None, before));
            let order: Vec<u32> = document.scene().objects.iter().map(|object| object.id).collect();
            assert_eq!(order, expected, "{moved:?} before {before:?}");
        }
    }

    #[test]
    fn dragging_a_corner_keeps_the_opposite_one() {
        let bounds = Bounds { center: [0.0, 0.0], angle: 0.0, half: [1.0, 1.0] };
        let wider = bounds.drag([1.0, 0.0], [3.0, 9.0], false, false);
        assert_eq!((wider.center, wider.half), ([1.0, 0.0], [2.0, 1.0]));
        let both = bounds.drag([1.0, 1.0], [3.0, 2.0], false, true);
        assert_eq!((both.center, both.half), ([0.0, 0.0], [3.0, 2.0]));
        let ratio = bounds.drag([1.0, 1.0], [3.0, 1.0], true, false);
        assert_eq!((ratio.center, ratio.half), ([1.0, 1.0], [2.0, 2.0]));
        let turned = Bounds { angle: std::f32::consts::FRAC_PI_2, ..bounds };
        let corner = turned.outer([-1.0, -1.0]);
        let larger = turned.drag([1.0, 1.0], [-4.0, 5.0], false, false);
        assert!(close(larger.outer([-larger.half[0], -larger.half[1]]), corner), "{larger:?}");
        let tiny = bounds.drag([1.0, 0.0], [-9.0, 0.0], false, false);
        assert!(tiny.half[0] > 0.0, "it cannot be turned inside out");
    }

    #[test]
    fn a_collider_keeps_the_size_of_its_shape() {
        let mut document = document();
        let stage = Stage::new(document.scene());
        let bounds = Bounds { half: [2.0, 3.0], ..stage.bounds(2) };
        document.apply("Resize", stage.resize_to(&document, 2, bounds));
        let lamp = document.scene().get(2).unwrap();
        assert_eq!(lamp.part("shape").unwrap().field("size"), Some("2 3"));
        assert_eq!(lamp.part("collider").unwrap().field("size"), Some("2 3"));
    }

    const COPIES: &str = "lindworm-scene 1

object 00000001 Door
  from door
  place
    position 10 20
    angle 90

scene door

object 00000001 Door
  place
    position 5 5

object 00000002 Left
  in 00000001
  place
    position -1 0
  shape
    size 1 2

object 00000003 Right
  in 00000001
  place
    position 3 0
  shape
    size 1 2
";

    /// The box of a copy whose top shows nothing goes around what is inside, and
    /// moving it sets where the top is, which need not be the middle of the box.
    #[test]
    fn a_copy_with_nothing_of_its_own_is_as_large_as_its_contents() {
        let mut document = Document::new(Scene::parse(COPIES).unwrap());
        let stage = Stage::new(document.all());
        let bounds = stage.bounds(1);
        assert_eq!(stage.sized(1), Sized::Contents);
        assert!(close(bounds.center, [10.0, 21.0]), "{bounds:?}");
        assert!(close(bounds.half, [2.5, 1.0]), "{bounds:?}");
        assert!(close(stage.position(1), [10.0, 20.0]));
        document.apply("Move", [stage.move_to(&document, 1, [0.0, 0.0])]);
        let moved = Stage::new(document.all()).bounds(1);
        assert!(close(moved.center, [0.0, 1.0]), "{moved:?}");
    }

    /// The frame goes around the letters, and pulling at one side of it leaves the other
    /// where it is.
    #[test]
    fn a_text_can_start_or_end_at_its_place() {
        for (align, anchor) in [("Left", -1.0), ("Center", 0.0), ("Right", 1.0)] {
            let text = format!(
                "lindworm-scene 1\n\nobject 00000001 Text\n  place\n    position 3 2\n    \
                 angle 90\n  text\n    align {align}\n    text Some words\n"
            );
            let mut document = Document::new(Scene::parse(&text).unwrap());
            let stage = Stage::new(document.scene());
            let bounds = stage.bounds(1);
            let drawn = crate::view::paint::bounds(&stage.scenery.items[0]);
            assert!(close(bounds.center, drawn.center), "{align}: {bounds:?} {drawn:?}");
            // It is turned, so that its letters go up.
            assert!(close(bounds.center, [3.0, 2.0 - anchor * bounds.half[0]]), "{bounds:?}");

            let half = [bounds.half[0] * 2.0, bounds.half[1] * 2.0];
            document.apply("Resize", stage.resize_to(&document, 1, Bounds { half, ..bounds }));
            let resized = Stage::new(document.scene()).bounds(1);
            assert!(close(resized.center, bounds.center), "{align}: {resized:?}");
            assert!(close(resized.half, half), "{align}: {resized:?}");
        }
    }

    const EXTREME: &str = "lindworm-scene 1

object 00000001 Giant
  place
    position 32767 -32768
    angle 45
    scale 100 -32768
  shape
    size 1000 -32768
    corner 32767
    border -32768

object 00000002 Child
  in 00000001
  place
    position -32768 32767
    scale 32767 32767
  sprite
    size 32767 -32768
  hinge
    at 32767 32767

object 00000003 Grandchild
  in 00000002
  place
    position 30000 30000
    scale 0 -32768
  text
    size -32768
  collider
    size 32767 32767

object 00000004 Flat
  place
    scale -32768 -32768
  shape
    size -32768 -32768
  camera
    height 32767
";

    /// Any scene that can be read can be shown and edited, whatever its numbers.
    #[test]
    fn extreme_places_scales_and_sizes_do_not_crash() {
        let mut document = Document::new(Scene::parse(EXTREME).unwrap());
        for id in 1..=4 {
            let stage = Stage::new(document.scene());
            assert_eq!(stage.scenery.items.len(), 4);
            let bounds = stage.bounds(id);
            assert!(bounds.center.iter().chain(&bounds.half).all(|value| value.is_finite()));
            assert_eq!(stage.colliders().count(), 1);
            stage.hinge(2);
            document.apply("Hinge", [stage.hinge_at(2, [-40_000.0, 40_000.0])]);
            document.apply("Move", [stage.move_to(&document, id, [40_000.0, -40_000.0])]);
            document.apply("Resize", stage.resize_to(&document, id, bounds));
            document.apply("Turn", [stage.turn_to(&document, id, 1.0)]);
        }
        let stage = Stage::new(document.scene());
        document.apply("Move", stage.put_into(&document, &[3], None, None));
        let stage = Stage::new(document.scene());
        document.apply("Move", stage.put_into(&document, &[4, 3], Some(1), None));
        assert_eq!(Stage::new(document.scene()).scenery.items.len(), 4);
    }

    #[test]
    fn numbers_are_written_short() {
        assert_eq!(decimal(1.500_01, 3), "1.5");
        assert_eq!(decimal(-0.0001, 3), "0");
        assert_eq!(decimal(100.0, 3), "100");
        assert_eq!(check::<Fx>(" 04.50 "), Some("4.5".to_owned()));
        assert_eq!(check::<Fx>("four"), None);
    }
}
