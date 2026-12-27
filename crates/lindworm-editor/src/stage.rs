//! Where the objects of a scene are, and the changes that move them.
//!
//! The editor has a world of its own with nothing but the building blocks. It is
//! never run, so scenes can be seen and edited while the code does not build.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use lindworm_document::{Change, Document};
use lindworm_link::{Drawn, DrawnLook, Scenery, exact_point as point};
use lindworm_player::{KeyReader, Media, Pictures};
use lindworm_world::__private::{emit_for_editor, is_in_sight, keep_for_editor, show_at_rest};
use lindworm_world::{
    Align, Angle, AreaForm, Cell, Cells, EntityId, FieldValue, Form, Fx, Grid, Hinge, Objects,
    Outline, Part, Picture, Place, Points, Project, Quarters, Rail, Scene, Sheet, Swarm, Tile,
    TileForm, Tiles, Vec2, Vertical, edges,
};

use crate::outline::{self, At};

mod interface;

pub use interface::{Sight, Window};

lindworm_world::project! {
    components {}
    systems {}
}

/// After how many ticks particles that are over start again.
const ROUND: u32 = 90;

/// The smallest size that dragging can make.
const SMALLEST: f64 = 0.05;

/// Who looks through a camera.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SeenBy {
    Nobody,
    Everybody,
    Player(i32),
    /// It has a part of the window, over the others.
    Small,
}

pub struct Stage {
    pub lists: Lists,
    world: World,
    ids: HashMap<u32, EntityId>,
    /// Everything that is inside of a copy, also in others in there.
    contents: HashMap<u32, Vec<EntityId>>,
    pub scenery: Scenery,
    /// The objects that something in the scenery belongs to.
    drawn: HashSet<u32>,
    /// The middle of each text, and half its width and height, once they are measured.
    texts: HashMap<u64, [At; 2]>,
    /// What the user does not want to see at the moment.
    hidden: HashSet<u32>,
    /// What is on another page of an interface, or scrolled out of sight.
    unseen: HashSet<u32>,
    /// The objects whose pages are shown.
    wanted: Vec<u32>,
    /// The shape of the window that interfaces are arranged for.
    window: u16,
    /// The main scene, which is not on this stage, has a camera.
    pub has_outer_camera: bool,
    /// How long the particles have been flying.
    ticks: u32,
}

/// The objects of some kinds in the scene, each found when first asked for in a stage, because
/// a walk through all of a large scene in every frame takes long.
#[derive(Default)]
pub struct Lists {
    /// Those that would be invisible without a mark.
    pub marked: OnceCell<Vec<u32>>,
    pub cameras: OnceCell<Vec<u32>>,
    /// Those with sound effects.
    pub areas: OnceCell<Vec<u32>>,
    pub joints: OnceCell<Vec<u32>>,
    /// Those with a reach, an area, a ground line or a place where particles appear, which
    /// show while they are selected.
    pub decorated: OnceCell<HashSet<u32>>,
    pub maps: OnceCell<Vec<u32>>,
}

/// A box around an object in the world, turned like the object.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bounds {
    pub center: At,
    /// In radians.
    pub angle: f64,
    pub half: At,
}

/// The outline of a shape or a collider in the world.
#[derive(Clone, PartialEq, Debug)]
pub struct Figure {
    /// The box around it.
    pub bounds: Bounds,
    pub is_round: bool,
    /// In halves of the width and height of the box. There are none if it is a box itself,
    /// or round.
    pub corners: Vec<At>,
}

/// A side of something solid, as a line in the world.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Side {
    pub ends: [At; 2],
    /// Things go through it, because it belongs to a platform and does not point up.
    pub is_open: bool,
}

/// A side of a platform holds things if it points up at least this much, as in the physics.
const UPWARD: f64 = 0.5;

/// What dragging a corner changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sized {
    Shape,
    Sprite,
    Collider,
    Text,
    Camera,
    /// The area of sound effects, which is a frame as that of a camera.
    Acoustics,
    /// Its points are moved one by one.
    Line,
    /// Painted, and not resized. It can be moved and turned.
    Tiles,
    /// A copy with nothing to show itself, but with things inside of it that have.
    /// It can be moved and turned, but not resized.
    Contents,
    /// It has nothing to show, only a place.
    Nothing,
}

/// What a world shows without what the user hides, and the objects of the scene that something
/// of that belongs to.
fn shown(world: &World, origin: [i32; 2], hidden: &HashSet<u32>) -> (Scenery, HashSet<u32>) {
    let mut scenery = lindworm_link::picture_from(&world.picture(), origin);
    let owner = |item: &Drawn| placed(&world.objects, EntityId::from_bits(item.object));
    if !hidden.is_empty() {
        scenery.items.retain(|item| owner(item).is_none_or(|id| !hidden.contains(&id)));
    }
    let drawn = scenery.items.iter().filter_map(owner).collect();
    (scenery, drawn)
}

/// A field of an object that changed.
pub struct Followed {
    pub object: u32,
    pub component: String,
    pub field: String,
}

impl Followed {
    #[cfg(test)]
    pub fn position(object: u32) -> Followed {
        Followed { object, component: "place".to_owned(), field: "position".to_owned() }
    }
}

/// Whether a change of this field can be followed, which is so for those that dragging in the
/// scene changes, and that load nothing else.
pub fn can_follow(component: &str, field: &str) -> bool {
    matches!(
        (component, field),
        ("place", "position" | "angle")
            | ("shape" | "sprite" | "collider", "size")
            | ("shape" | "collider", "points")
            | ("line", "points")
            | ("text", "size" | "width")
    )
}

/// Where the scenery is seen from if the middle of the view is here. It stays the same for most
/// moves of the view.
fn origin_at(middle: At) -> [i32; 2] {
    middle.map(|at| (at / CLOSE).round() as i32 * CLOSE as i32)
}

/// So far away, a number with 32 bits still has steps of less than a thousandth.
const CLOSE: f64 = 2048.0;

impl Stage {
    pub fn new(scene: &Scene) -> Stage {
        Stage::seen(scene, Sight::default())
    }

    /// The scene as the user looks at it.
    pub fn seen(scene: &Scene, sight: Sight) -> Stage {
        let Sight { hidden, window, wanted, middle } = sight;
        // What the game's own components hold does not matter here.
        let (mut world, _) = World::load(0, scene);
        let own = world.objects.iter().filter(|(_, object)| object.part_of.is_none());
        let ids: HashMap<u32, EntityId> =
            own.filter_map(|(id, object)| Some((object.scene_id?, id))).collect();
        let entities: Vec<EntityId> = wanted.iter().filter_map(|id| ids.get(id).copied()).collect();
        let window = window.shape();
        show_at_rest(&mut world, window, &entities);
        // They are edited where they belong, wherever the camera is.
        world
            .backdrop
            .iter_mut()
            .for_each(|(_, backdrop)| backdrop.scroll = Vec2::new(Fx::ONE, Fx::ONE));
        let is_unseen = |(_, entity): &(&u32, &EntityId)| !is_in_sight(&world, **entity);
        let unseen = ids.iter().filter(is_unseen).map(|(id, _)| *id).collect();
        let mut contents: HashMap<u32, Vec<EntityId>> = HashMap::new();
        for (id, _) in world.objects.iter().filter(|(_, object)| object.part_of.is_some()) {
            if let Some(copy) = placed(&world.objects, id) {
                contents.entry(copy).or_default().push(id);
            }
        }
        let (scenery, drawn) = shown(&world, origin_at(middle), &hidden);
        Stage {
            lists: Lists::default(),
            world,
            ids,
            contents,
            scenery,
            drawn,
            texts: HashMap::new(),
            hidden,
            unseen,
            wanted,
            window,
            has_outer_camera: false,
            ticks: 0,
        }
    }

    /// Puts new tiles on a map. All else stays, so that nothing has to be read or loaded again,
    /// which takes long for a large map. Returns whether the object has a map.
    pub fn repaint(&mut self, id: u32, cells: &Cells) -> bool {
        let Some(entity) = self.entity(id) else { return false };
        let Some(tiles) = self.world.tiles.get_mut(entity) else { return false };
        tiles.cells = cells.clone();
        (self.scenery, self.drawn) = shown(&self.world, self.scenery.origin, &self.hidden);
        // An empty map has a mark, and one with tiles has none.
        self.lists = Lists::default();
        true
    }

    /// Gives the stage what these fields of objects say now, without reading the scene
    /// again, which takes long for a large one. Only for fields that [`can_follow`] allows.
    /// Returns false if one of them cannot be followed, and all has to be read.
    pub fn follow(&mut self, document: &Document, changed: &[Followed]) -> bool {
        for Followed { object: id, component, field } in changed {
            let (Some(entity), Some(object)) = (self.entity(*id), document.object(*id)) else {
                return false;
            };
            let is_position = component == "place" && field == "position";
            // A stack or a pin decides where it is from more than its position.
            if is_position && self.placed_by(*id).is_some() {
                return false;
            }
            let text = object.part(component).and_then(|part| part.field(field));
            let Some(text) = text.or(is_position.then_some("0 0")) else { return false };
            if !lindworm_world::rewrite(&mut self.world, entity, component, field, text) {
                return false;
            }
        }
        // What an interface arranges goes back to where that wants it.
        let wanted: Vec<EntityId> = self.wanted.iter().filter_map(|id| self.entity(*id)).collect();
        show_at_rest(&mut self.world, self.window, &wanted);
        if !self.redraw(changed) {
            (self.scenery, self.drawn) = shown(&self.world, self.scenery.origin, &self.hidden);
            self.lists = Lists::default();
        } else if changed.iter().any(|one| one.field != "position") {
            // A new size can make something invisible, which then gets a mark.
            self.lists.marked = OnceCell::new();
        }
        true
    }

    /// Makes the items of what changed anew and keeps all others, so that a move takes about
    /// as long in a large scene as in a small one. `false` if that could give another picture
    /// than making all of them.
    fn redraw(&mut self, changed: &[Followed]) -> bool {
        let world = &self.world;
        let changed = changed.iter().filter_map(|one| self.entity(one.object));
        let changed: BTreeSet<EntityId> = changed.collect();
        // What is inside of a changed object moves with it.
        let is_inside = |id| world.objects.parents(id).any(|outer| changed.contains(&outer));
        let inside = world.objects.iter().map(|(id, _)| id).filter(|id| is_inside(*id));
        let mut again: BTreeSet<EntityId> = inside.chain(changed.iter().copied()).collect();
        // Finding and replacing the items of most objects takes longer than making all of them.
        if again.len() > 8 && again.len() * 2 > self.scenery.items.len() {
            return false;
        }
        if again.iter().any(|id| self.changes_more_than_itself(*id)) {
            return false;
        }
        // Lines and ropes end on other objects.
        again.extend(world.line.iter().map(|(id, _)| id));
        again.extend(world.rope.iter().map(|(id, _)| id));
        let picture = Picture::of_objects(&world.blocks(), &again);
        let owner = |item: &Drawn| placed(&world.objects, EntityId::from_bits(item.object));
        let is_hidden = |item: &Drawn| owner(item).is_some_and(|id| self.hidden.contains(&id));
        let mut fresh: HashMap<u64, VecDeque<Drawn>> = HashMap::new();
        for item in lindworm_link::picture_from(&picture, self.scenery.origin).items {
            if !is_hidden(&item) {
                fresh.entry(item.object).or_default().push_back(item);
            }
        }
        let remade: HashSet<u64> = again.iter().map(|id| id.to_bits()).collect();
        for item in &mut self.scenery.items {
            if remade.contains(&item.object) {
                let Some(new) = fresh.get_mut(&item.object).and_then(VecDeque::pop_front) else {
                    return false;
                };
                *item = new;
            }
        }
        fresh.values().all(VecDeque::is_empty)
    }

    /// Whether moving an object can change more of the picture than what it shows itself:
    /// it takes a camera along, it is a part of an interface, which arranges the others,
    /// or what is in front follows from how high up it stands.
    fn changes_more_than_itself(&self, id: EntityId) -> bool {
        let world = &self.world;
        let mut around = std::iter::once(id).chain(world.objects.parents(id));
        world.camera.has(id)
            || around.any(|id| {
                world.overlay.has(id)
                    || world.drawing.get(id).is_some_and(|drawing| drawing.by_height)
            })
    }

    /// Lets the particles fly on, while nothing else moves. Those of chosen objects also
    /// show if they are off.
    pub fn flow(&mut self, ticks: u32, chosen: &[u32]) {
        if self.world.particles.iter().next().is_none() {
            return;
        }
        let of_chosen = |id| placed(&self.world.objects, id).is_some_and(|id| chosen.contains(&id));
        let with = self.world.particles.iter().map(|(id, _)| id).filter(|id| of_chosen(*id));
        let with: Vec<EntityId> = with.collect();
        for _ in 0..ticks {
            self.ticks = self.ticks.wrapping_add(1);
            let is_new_round = self.ticks.is_multiple_of(ROUND);
            emit_for_editor(self.world.emitting(), |id| with.contains(&id), is_new_round);
        }
        for item in &mut self.scenery.items {
            if let DrawnLook::Particles(swarm) = &mut item.look
                && let Some(now) = Swarm::of(&self.world.blocks(), EntityId::from_bits(item.object))
            {
                *swarm = lindworm_link::swarm(&now, self.scenery.origin);
            }
        }
    }

    /// Whether the view went so far that the scenery should be seen from somewhere else, so
    /// that nothing in it is less exact than the screen.
    pub fn is_far_from(&self, middle: At) -> bool {
        (0..2).any(|axis| (middle[axis] - f64::from(self.scenery.origin[axis])).abs() > CLOSE * 1.5)
    }

    /// Goes on with the particles that flew before something was changed.
    pub fn keep_particles(&mut self, before: &mut Stage) {
        keep_for_editor(before.world.emitting(), self.world.emitting());
        self.ticks = before.ticks;
        self.flow(0, &[]);
    }

    /// Whether something in the scenery belongs to the object.
    pub fn is_drawn(&self, id: u32) -> bool {
        self.drawn.contains(&id)
    }

    /// Finds out how large the texts are, and which keys they show. All of their letters
    /// are there from the start.
    pub fn measure(&mut self, keys: &KeyReader, media: Media) {
        for item in &mut self.scenery.items {
            if let DrawnLook::Text(words) = &mut item.look {
                words.shown = None;
            }
        }
        keys.fill_in(&mut self.scenery);
        media.fonts.measure(&mut self.scenery, media.pictures);
        let texts = self.scenery.items.iter().filter_map(|item| match &item.look {
            DrawnLook::Text(words) => {
                let [center, half] = words.area?;
                Some((item.object, [self.scenery.in_world(center), half.map(f64::from)]))
            }
            _ => None,
        });
        self.texts = texts.collect();
    }

    pub fn has_camera(&self) -> bool {
        self.world.camera.iter().next().is_some()
    }

    /// Who sees what this camera shows. The game takes the first one for everybody, and the
    /// first one of each player. Those of the main scene are there before those of a level.
    pub fn seen_by(&self, id: u32) -> SeenBy {
        let camera = self.entity(id).and_then(|entity| self.world.camera.get(entity));
        let Some(camera) = camera else { return SeenBy::Nobody };
        if camera.is_small() {
            return SeenBy::Small;
        }
        let large = || self.world.camera.iter().filter(|(_, camera)| !camera.is_small());
        let first = |player: i32| large().find(|(_, camera)| camera.player == player);
        let is_first = first(camera.player).map(|(entity, _)| entity) == self.entity(id);
        match camera.player {
            0 if is_first && !self.has_outer_camera && first(1).is_none() => SeenBy::Everybody,
            1.. if is_first => SeenBy::Player(camera.player),
            _ => SeenBy::Nobody,
        }
    }

    pub fn is_looked_through(&self, id: u32) -> bool {
        self.seen_by(id) != SeenBy::Nobody
    }

    pub fn is_hidden(&self, id: u32) -> bool {
        self.hidden.contains(&id) || self.unseen.contains(&id)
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
    pub fn position(&self, id: u32) -> At {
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
        } else if self.sides_of(entity).is_some() {
            Sized::Line
        } else if world.camera.has(entity) {
            Sized::Camera
        } else if world.acoustics.get(entity).is_some_and(|area| point(area.size) != [0.0; 2]) {
            Sized::Acoustics
        } else if world.stack.has(entity) {
            Sized::Contents
        } else {
            Sized::Nothing
        }
    }

    pub fn bounds(&self, id: u32) -> Bounds {
        match self.entity(id) {
            Some(entity) if self.world.stack.has(entity) => self.entity_bounds(entity),
            Some(_) if self.sized(id) == Sized::Contents => self.around_contents(id),
            Some(entity) => self.entity_bounds(entity),
            None => Bounds { center: [0.0; 2], angle: 0.0, half: [0.0; 2] },
        }
    }

    fn entity_bounds(&self, entity: EntityId) -> Bounds {
        if self.sized_entity(entity) == Sized::Tiles
            && let Some(area) = self.world.tiles.get(entity).and_then(|tiles| tiles.cells.bounds())
        {
            return self.around_area(entity, area);
        }
        if let Some(figure) = self.entity_figure(entity) {
            return figure.bounds;
        }
        if self.sized_entity(entity) == Sized::Contents
            && let Some(stack) = self.world.stack.get(entity)
        {
            return self.around_stack(entity, stack);
        }
        if self.sized_entity(entity) == Sized::Line
            && let Some(sides) = self.sides_of(entity)
        {
            return around_points(sides.as_flattened());
        }
        let place = self.world.objects.place(&self.world.place, entity);
        let angle = radians(place.angle);
        if self.sized_entity(entity) == Sized::Text
            && let Some(&[center, half]) = self.texts.get(&entity.to_bits())
        {
            return Bounds { center, angle, half };
        }
        let size = self.size(entity).unwrap_or([0.0; 2]);
        let scale = point(place.scale);
        // The area of sound effects does not turn.
        let angle = if self.sized_entity(entity) == Sized::Acoustics { 0.0 } else { angle };
        let half = [0, 1].map(|axis| (size[axis] * scale[axis]).abs() / 2.0);
        Bounds { center: point(place.position), angle, half }
    }

    /// The outline of what an object shows, if that is a shape or else its collider.
    pub fn figure(&self, id: u32) -> Option<Figure> {
        self.entity_figure(self.entity(id)?)
    }

    fn entity_figure(&self, entity: EntityId) -> Option<Figure> {
        let component = match self.sized_entity(entity) {
            Sized::Shape => "shape",
            Sized::Collider => "collider",
            _ => return None,
        };
        self.figure_of(entity, component)
    }

    fn figure_of(&self, entity: EntityId, component: &str) -> Option<Figure> {
        let (form, size, points, offset) = self.form_of(entity, component)?;
        let place = self.world.objects.place(&self.world.place, entity);
        let Outline { middle, size, corners } = form.outline(size, points, place.scale);
        let middle = middle + offset;
        let (size, scale) = (point(size), point(place.scale));
        let mut half = [0, 1].map(|axis| (size[axis] * scale[axis]).abs() / 2.0);
        // A round collider is a circle.
        if form == Form::Round && component == "collider" {
            half = [half[0].max(half[1]); 2];
        }
        let bounds =
            Bounds { center: point(place.point(middle)), angle: radians(place.angle), half };
        let is_round = matches!(form, Form::Round | Form::Capsule);
        Some(Figure { bounds, is_round, corners: corners.into_iter().map(point).collect() })
    }

    /// The form, size, points and offset of a shape or a collider.
    fn form_of(&self, entity: EntityId, component: &str) -> Option<(Form, Vec2, &Points, Vec2)> {
        let world = &self.world;
        if component == "shape" {
            let shape = world.shape.get(entity);
            shape.map(|shape| (shape.form, shape.size, &shape.points, Vec2::ZERO))
        } else {
            let collider = world.collider.get(entity).filter(|_| component == "collider");
            collider.map(|it| (it.form, it.size, &it.points, it.offset))
        }
    }

    /// The corners of a free form in the world, in the order in which they are written.
    /// Nothing if the component has another form, or no points.
    pub fn corners(&self, id: u32, component: &str) -> Option<Vec<At>> {
        let entity = self.entity(id)?;
        if component == "line" {
            let mut points = self.points_of_line(id)?;
            // The last one is wherever the other object is.
            points.truncate(points.len() - usize::from(self.world.line[entity].to.is_some()));
            return Some(points);
        }
        let (form, _, points, offset) = self.form_of(entity, component)?;
        let place = self.place(id);
        let corners: Vec<At> = points.iter().map(|at| point(place.point(at + offset))).collect();
        (form == Form::Free && !corners.is_empty()).then_some(corners)
    }

    /// What a free form has to go around to look like the form that it is now.
    pub fn corners_like(&self, id: u32, component: &str) -> Option<Vec<At>> {
        const ROUND: usize = 12;
        let entity = self.entity(id)?;
        if self.form_of(entity, component)?.0 == Form::Free {
            return self.corners(id, component);
        }
        let Figure { bounds, is_round, corners } = self.figure_of(entity, component)?;
        let [width, height] = bounds.half;
        if !is_round && corners.is_empty() {
            return Some(bounds.corners().to_vec());
        }
        let inner: Vec<At> = if is_round {
            // Two half circles, which make a whole one if the sides are equal.
            let radius = width.min(height);
            let ends = [width - radius, height - radius];
            let corner = |place: usize| {
                let angle = (place as f64 + 0.5) / ROUND as f64 * std::f64::consts::TAU;
                let way = [angle.cos(), angle.sin()];
                [0, 1].map(|axis| way[axis] * radius + ends[axis].copysign(way[axis]))
            };
            (0..ROUND).map(corner).collect()
        } else {
            corners.into_iter().map(|[x, y]| [x * width, y * height]).collect()
        };
        Some(inner.into_iter().map(|at| bounds.outer(at)).collect())
    }

    /// Makes a shape or a collider go around these points in the world. If the object has
    /// both and they are the same, they stay the same.
    pub fn go_around(&self, id: u32, component: &str, corners: &[At]) -> Vec<Change> {
        let place = self.place(id);
        let inner = corners.iter().map(|at| point(place.inner_point(to_vec(*at))));
        let text = points_text(&inner.collect::<Vec<At>>());
        let mut changes = Vec::new();
        for part in [Some(component), self.twin(id, component)].into_iter().flatten() {
            changes.push(set(id, part, "form", "Free".to_owned()));
            changes.push(set(id, part, "points", text.clone()));
            // The points say where it is from now on.
            if part == "collider" && self.offset_of(id) != [0.0; 2] {
                changes.push(set(id, part, "offset", vector([0.0; 2])));
            }
        }
        changes
    }

    /// All points of a line in the world, in the order in which they are written.
    pub fn points_of_line(&self, id: u32) -> Option<Vec<At>> {
        let line = self.world.line.get(self.entity(id)?)?;
        let place = self.place(id);
        let points: Vec<At> = line.points.iter().map(|at| point(place.point(at))).collect();
        (!points.is_empty()).then_some(points)
    }

    pub fn is_closed_line(&self, id: u32) -> bool {
        self.entity(id).and_then(|id| self.world.line.get(id)).is_some_and(|line| line.closed)
    }

    /// Every straight part of the line of an object, as it is drawn.
    pub fn line_sides(&self, id: u32) -> Vec<[At; 2]> {
        self.entity(id).and_then(|entity| self.sides_of(entity)).unwrap_or_default()
    }

    fn sides_of(&self, entity: EntityId) -> Option<Vec<[At; 2]>> {
        let line = self.world.line.get(entity)?;
        let bends = line.bends(entity, &self.world.blocks())?;
        let ends: Vec<At> = bends.iter().map(|bend| point(bend.at)).collect();
        Some(ends.windows(2).map(|ends| [ends[0], ends[1]]).collect())
    }

    /// Makes a line go through these points in the world.
    pub fn go_through(&self, id: u32, points: &[At]) -> Vec<Change> {
        let place = self.place(id);
        let inner = points.iter().map(|at| point(place.inner_point(to_vec(*at))));
        vec![set(id, "line", "points", points_text(&inner.collect::<Vec<At>>()))]
    }

    /// Like [`Stage::go_through`], with the points that [`Stage::corners`] told.
    pub fn move_points(&self, id: u32, points: &[At]) -> Vec<Change> {
        let mut points = points.to_vec();
        let has_end = self
            .entity(id)
            .and_then(|id| self.world.line.get(id))
            .is_some_and(|it| it.to.is_some());
        let last = self.points_of_line(id).and_then(|all| all.last().copied());
        points.extend(last.filter(|_| has_end));
        self.go_through(id, &points)
    }

    /// Where something stands that is sorted by height, as a line as wide as it is.
    pub fn ground_of(&self, id: u32) -> Option<[At; 2]> {
        let drawing = self.world.drawing.get(self.entity(id)?)?;
        let place = self.place(id);
        let height = point(place.position)[1] - number(drawing.foot) * point(place.scale)[1].abs();
        let Bounds { center, half, .. } = self.bounds(id);
        let across = half[0].max(half[1]);
        drawing.by_height.then_some([[center[0] - across, height], [center[0] + across, height]])
    }

    /// Whether an object can go around these points in the world.
    pub fn accepts(&self, id: u32, corners: &[At]) -> bool {
        let place = self.place(id);
        let inner = corners.iter().map(|at| point(place.inner_point(to_vec(*at))));
        outline::is_form(&inner.collect::<Vec<At>>())
    }

    /// Whether points are written in a component, also if its form does not use them.
    pub fn has_points(&self, id: u32, component: &str) -> bool {
        let form = self.entity(id).and_then(|entity| self.form_of(entity, component));
        form.is_some_and(|(_, _, points, _)| !points.is_empty())
    }

    /// How a component looks, if it is a free form with points.
    pub fn free(&self, id: u32, component: &str) -> Option<Figure> {
        self.corners(id, component)?;
        self.figure_of(self.entity(id)?, component)
    }

    /// A size in the world, as an object has to write it.
    pub fn unscaled(&self, id: u32, size: At) -> At {
        divide(size, point(self.place(id).scale)).map(f64::abs)
    }

    /// The outline of what the sprite of an object shows, in the world.
    pub fn traced(&self, id: u32, pictures: &Pictures, most: usize) -> Result<Vec<At>, String> {
        let entity = self.entity(id).ok_or("There is no such object")?;
        let sprites = self.scenery.items.iter().filter(|item| item.object == entity.to_bits());
        let mut sprites = sprites.filter_map(|item| match &item.look {
            DrawnLook::Sprite(frame) => Some((item, frame)),
            _ => None,
        });
        let (item, frame) =
            sprites.next().ok_or("It shows no picture whose outline could be found")?;
        let seen = pictures.seen(frame);
        let seen = seen.ok_or_else(|| format!("The picture {} is missing", frame.picture))?;
        let line = outline::trace(&seen);
        let line = line.ok_or_else(|| format!("Nothing can be seen in {}", frame.picture))?;
        let bounds = Bounds {
            center: self.scenery.in_world(item.center),
            angle: item.angle.into(),
            half: item.half.map(f64::from),
        };
        let mirror = if frame.flip { -1.0 } else { 1.0 };
        let pixel = [bounds.half[0] / seen.width as f64, bounds.half[1] / seen.height as f64];
        let line: Vec<At> = line
            .into_iter()
            .map(|[x, y]| {
                let x = (x * 2.0 - seen.width as f64) * pixel[0] * mirror;
                [x, (seen.height as f64 - y * 2.0) * pixel[1]]
            })
            .collect();
        // Close enough that no step between pixels is left, and at large pictures no
        // detail that nobody would notice.
        let pixels = (seen.width.max(seen.height) as f64 / 50.0).max(0.9);
        let closeness = pixels * 2.0 * pixel[0].max(pixel[1]);
        let found = outline::few(&line, closeness, most);
        let found = found.ok_or_else(|| format!("What {} shows is too small", frame.picture))?;
        let straight = outline::straightened(&found, pixel.map(|half| half * 2.0));
        Ok(straight.into_iter().map(|at| bounds.outer(at)).collect())
    }

    /// The offset of the collider of an object, which is 0 0 without one.
    fn offset_of(&self, id: u32) -> At {
        let collider = self.entity(id).and_then(|id| self.world.collider.get(id));
        collider.map_or([0.0; 2], |collider| point(collider.offset))
    }

    /// Where the object has to be so that its collider, which gives it its size, is inside of
    /// these bounds.
    fn place_beside_collider(&self, id: u32, bounds: Bounds) -> Option<At> {
        let is_sized = self.sized(id) == Sized::Collider;
        is_sized.then(|| self.place_for(id, "collider", bounds))
    }

    /// Where the object has to be so that the form of this component has its middle at that of
    /// these bounds: beside it by the offset, for a collider.
    pub fn place_for(&self, id: u32, component: &str, bounds: Bounds) -> At {
        if component != "collider" {
            return bounds.center;
        }
        let (offset, scale) = (self.offset_of(id), point(self.place(id).scale));
        bounds.outer([0, 1].map(|axis| -offset[axis] * scale[axis]))
    }

    /// The collider that looks like the shape of the same object, or the other way round.
    fn twin(&self, id: u32, component: &str) -> Option<&'static str> {
        let entity = self.entity(id)?;
        let twin = if component == "shape" { "collider" } else { "shape" };
        let is_same = self.form_of(entity, component)? == self.form_of(entity, twin)?;
        is_same.then_some(twin)
    }

    /// Whether a point is on what an object shows, and not only inside of the box around
    /// it.
    pub fn is_on(&self, id: u32, at: At) -> bool {
        self.figure(id).is_none_or(|figure| figure.contains(at))
    }

    /// Which part of a text is at the place of its object, as in [`lindworm_link::Words`].
    fn anchor(&self, entity: EntityId) -> At {
        let Some(text) = self.world.text.get(entity) else { return [0.0; 2] };
        let across = match text.align {
            Align::Left => -1.0,
            Align::Center => 0.0,
            Align::Right => 1.0,
        };
        let up = match text.vertical {
            Vertical::Top => 1.0,
            Vertical::Middle => 0.0,
            Vertical::Bottom => -1.0,
        };
        [across, up]
    }

    /// What has a size inside of a copy. The frame of a camera is not a part of how
    /// something looks.
    fn contents(&self, id: u32) -> impl Iterator<Item = Bounds> {
        let inside = self.contents.get(&id).into_iter().flatten().copied();
        let is_part = |entity: &EntityId| {
            let sized = self.sized_entity(*entity);
            !matches!(sized, Sized::Camera | Sized::Acoustics | Sized::Nothing)
        };
        let sized = inside.filter(is_part);
        sized.map(|entity| self.entity_bounds(entity))
    }

    /// A box around everything inside of a copy, turned like the copy.
    fn around_contents(&self, id: u32) -> Bounds {
        let place = self.place(id);
        let turned =
            Bounds { center: point(place.position), angle: radians(place.angle), half: [0.0; 2] };
        let corners = self.contents(id).flat_map(|bounds| bounds.corners());
        let (mut least, mut most) = ([f64::MAX; 2], [f64::MIN; 2]);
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
    fn size(&self, entity: EntityId) -> Option<At> {
        let world = &self.world;
        match self.sized_entity(entity) {
            Sized::Shape => Some(point(world.shape.get(entity)?.size)),
            Sized::Sprite => Some(point(world.sprite.get(entity)?.size)),
            // Until it is measured.
            Sized::Text => world.text.get(entity).map(|text| [number(text.size); 2]),
            // A common shape of screens.
            Sized::Camera => {
                let height = number(world.camera.get(entity)?.height);
                Some([height * f64::from(lindworm_player::NORMAL_RATIO), height])
            }
            Sized::Acoustics => Some(point(world.acoustics.get(entity)?.size)),
            Sized::Collider | Sized::Line | Sized::Tiles | Sized::Contents | Sized::Nothing => None,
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
    fn grid_of(&self, map: EntityId) -> (Bounds, At) {
        let place = self.world.objects.place(&self.world.place, map);
        let (place, size) = self.world.tiles[map].grid(&place);
        let (size, scale) = (point(size), point(place.scale));
        let corner =
            Bounds { center: point(place.position), angle: radians(place.angle), half: [0.0; 2] };
        (corner, [size[0] * scale[0], size[1] * scale[1]])
    }

    /// The cell of a map at a point in the world.
    pub fn cell_at(&self, map: EntityId, at: At) -> Cell {
        self.world.cell_at(map, to_vec(at))
    }

    /// How the cells of a map lie next to each other.
    pub fn grid(&self, map: EntityId) -> Grid {
        self.sheet_of(&self.world.tiles[map]).map_or(Grid::Square, |sheet| sheet.grid)
    }

    /// The box around a cell of a map.
    pub fn around_cell(&self, map: EntityId, cell: Cell) -> Bounds {
        let (corner, side) = self.grid_of(map);
        let middle = self.grid(map).middle(cell).map(|quarters| quarters as f64 / 4.0);
        Bounds {
            center: corner.outer([middle[0] * side[0], middle[1] * side[1]]),
            half: side.map(|side| side / 2.0),
            ..corner
        }
    }

    /// A box around all cells of a map from the first to the last one.
    fn around_area(&self, map: EntityId, area: [Cell; 2]) -> Bounds {
        let (corner, side) = self.grid_of(map);
        let [low, high] = self.grid(map).room(area).map(|at| at.map(|quarters| quarters as f64));
        let middle = [0, 1].map(|axis| (low[axis] + high[axis]) / 8.0 * side[axis]);
        let half = [0, 1].map(|axis| (high[axis] - low[axis]) / 8.0 * side[axis]);
        Bounds { center: corner.outer(middle), half, ..corner }
    }

    /// The part of a map that a box reaches, in quarters of its cells.
    fn part_in(&self, map: EntityId, view: Bounds) -> [Quarters; 2] {
        /// Further than any map goes.
        const FAR: f64 = 1e9;
        let (corner, side) = self.grid_of(map);
        let corners = view.corners().map(|at| corner.inner(at));
        let end = |axis: usize, pick: fn(f64, f64) -> f64| {
            let at = corners.iter().map(|at| at[axis]).reduce(pick).unwrap_or(0.0);
            if side[axis] > 0.0 { (at / side[axis] * 4.0).clamp(-FAR, FAR) } else { 0.0 }
        };
        [
            [0, 1].map(|axis| end(axis, f64::min).floor() as i64),
            [0, 1].map(|axis| end(axis, f64::max).ceil() as i64),
        ]
    }

    /// The line around the cells of a map from the first to the last one, as pieces.
    pub fn around_cells(&self, map: EntityId, area: [Cell; 2]) -> Vec<[At; 2]> {
        let [low, high] = area;
        let is_inside =
            |cell: Cell| (low.x..=high.x).contains(&cell.x) && (low.y..=high.y).contains(&cell.y);
        let is_at_edge = |cell: &Cell| {
            cell.x == low.x || cell.x == high.x || cell.y == low.y || cell.y == high.y
        };
        let rows = (low.y..=high.y).flat_map(|y| {
            // Between the first and the last row, only the ends are at the edge.
            let all = (y == low.y || y == high.y || low.x == high.x).then_some(low.x..=high.x);
            let ends = all.is_none().then_some([low.x, high.x]);
            all.into_iter().flatten().chain(ends.into_iter().flatten()).map(move |x| (x, y))
        });
        let cells = rows.map(|(x, y)| Cell::new(x, y)).filter(is_at_edge);
        cells.flat_map(|cell| self.cell_sides(map, cell, |next| !is_inside(next))).collect()
    }

    /// The lines between all cells of a map that are in a box. Nothing if there are too many to
    /// see any of them, or if the cells are smaller than `least`.
    pub fn cell_lines(&self, map: EntityId, view: Bounds, least: f64) -> Vec<[At; 2]> {
        let ((_, side), grid) = (self.grid_of(map), self.grid(map));
        if side.iter().any(|side| *side < least) {
            return Vec::new();
        }
        let [low, high] = self.part_in(map, view);
        let [first, last] = grid.around(low, high);
        let cells = (first.y..=last.y).flat_map(|y| (first.x..=last.x).map(move |x| [x, y]));
        let cells = cells.map(|[x, y]| Cell::new(x, y));
        // Each line belongs to two cells, and one of them is above or on the right.
        let is_first = |cell: Cell, next: Cell| {
            let [from, to] = [cell, next].map(|cell| grid.middle(cell));
            (to[1], to[0]) > (from[1], from[0])
        };
        let cells = cells.filter(|cell| grid.reaches(*cell, low, high));
        cells.flat_map(|cell| self.cell_sides(map, cell, |next| is_first(cell, next))).collect()
    }

    /// The sides of a cell that lie next to certain others.
    pub fn cell_sides(
        &self,
        map: EntityId,
        cell: Cell,
        is_wanted: impl Fn(Cell) -> bool,
    ) -> Vec<[At; 2]> {
        let ((corner, side), grid) = (self.grid_of(map), self.grid(map));
        let middle = grid.middle(cell);
        let place = |[x, y]: [i8; 2]| {
            let [x, y] = [middle[0] + i64::from(x), middle[1] + i64::from(y)];
            corner.outer([x as f64 / 4.0 * side[0], y as f64 / 4.0 * side[1]])
        };
        let sides = grid.sides();
        let next = sides.iter().cycle().skip(1);
        let sides = sides.iter().zip(next);
        let sides = sides.filter(|((_, steps), _)| is_wanted(grid.beside(cell, *steps)));
        sides.map(|((start, _), (end, _))| [place(*start), place(*end)]).collect()
    }

    /// The sides of solid tiles that things can touch. Only those of cells that are at least
    /// partly in `view`.
    pub fn solid_sides(&self, view: Bounds) -> Vec<Side> {
        let mut sides = Vec::new();
        for (entity, tiles) in self.world.tiles.iter() {
            let is_hidden =
                placed(&self.world.objects, entity).is_some_and(|id| self.is_hidden(id));
            let Some(sheet) = self.sheet_of(tiles).filter(|_| !is_hidden) else { continue };
            let (corner, side) = self.grid_of(entity);
            let grid = sheet.grid;
            let [least, most] = self.part_in(entity, view);
            let [low, high] = grid.around(least, most);
            let is_platform =
                |tile: Tile| sheet.form(tile.number).is_some_and(TileForm::is_platform);
            let is_seen = |(cell, _): &(Cell, Tile)| grid.reaches(*cell, least, most);
            for (cell, tile) in tiles.cells.within(low, high).filter(is_seen) {
                let is_wood = is_platform(tile);
                // What goes through a platform can touch the tiles next to it.
                let tile_at = |cell| {
                    let tile =
                        tiles.cells.get(cell).filter(|tile| is_wood || !is_platform(*tile))?;
                    Some((sheet.form(tile.number)?, tile))
                };
                let middle = grid.middle(cell);
                let place = |[x, y]: [i8; 2]| {
                    let [x, y] = [(x, middle[0]), (y, middle[1])]
                        .map(|(corner, middle)| (middle + i64::from(corner)) as f64 / 4.0);
                    corner.outer([x * side[0], y * side[1]])
                };
                let seen = edges(grid, cell, tile_at).into_iter().filter(|edge| edge.is_open);
                sides.extend(seen.map(|edge| {
                    let along = [0, 1].map(|axis| f64::from(edge.end[axis] - edge.start[axis]));
                    // In a mirror, they go around the other way.
                    let way = (side[0] * side[1]).signum();
                    let along = [along[0] * side[0] * way, along[1] * side[1] * way];
                    let ends = [place(edge.start), place(edge.end)];
                    Side { ends, is_open: is_wood && !points_up(along) }
                }));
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

    /// Where the particles of an object appear, and whether that is round. Nothing if they
    /// all come out of one point.
    pub fn emitting(&self, id: u32) -> Option<(Bounds, bool)> {
        let particles = self.world.particles.get(self.entity(id)?)?;
        let (size, scale) = (point(particles.area), point(self.place(id).scale));
        let half = [0, 1].map(|axis| (size[axis] * scale[axis]).abs() / 2.0);
        let is_round = particles.area_form != AreaForm::Box;
        let bounds = Bounds { half, center: self.position(id), ..self.bounds(id) };
        (half != [0.0; 2]).then_some((bounds, is_round))
    }

    /// The outline of every collider, and whether it only stops what comes from above.
    pub fn colliders(&self) -> impl Iterator<Item = (Figure, bool)> {
        let is_shown = |entity: EntityId| {
            placed(&self.world.objects, entity).is_none_or(|id| !self.is_hidden(id))
        };
        let shown = self.world.collider.iter().filter(move |(entity, _)| is_shown(*entity));
        shown.filter_map(|(entity, collider)| {
            Some((self.figure_of(entity, "collider")?, collider.one_way))
        })
    }

    /// The hinge and the rail of an object, if it has them.
    pub fn joints(&self, id: u32) -> impl Iterator<Item = Joint> {
        let entity = self.entity(id);
        let hinge = entity.and_then(|entity| self.world.hinge.get(entity));
        let rail = entity.and_then(|entity| self.world.rail.get(entity));
        hinge
            .map(|hinge| self.hinge(id, hinge))
            .into_iter()
            .chain(rail.map(|rail| self.rail(id, rail)))
    }

    fn hinge(&self, id: u32, hinge: &Hinge) -> Joint {
        let place = self.place(id);
        let at = point(place.point(hinge.at));
        // The limits are about how it lies now: toward its middle, or else its right side.
        let middle = point(place.position);
        let zero = if middle == at {
            radians(place.angle)
        } else {
            (middle[1] - at[1]).atan2(middle[0] - at[0])
        };
        let ends = [hinge.lowest, hinge.highest].map(|end| number(end).to_radians());
        let turns = [zero + ends[0].min(ends[1]), zero + ends[0].max(ends[1])];
        Joint {
            at,
            other: self.middle(hinge.to),
            shape: JointShape::Turn(hinge.limited.then_some(turns)),
        }
    }

    fn rail(&self, id: u32, rail: &Rail) -> Joint {
        let at = point(self.place(id).point(rail.at));
        let other = rail.to.map(|to| self.world.objects.place(&self.world.place, to));
        let turned = other.map_or(0.0, |other| radians(other.angle));
        let way = turned + number(rail.direction).to_radians();
        let ends = [rail.lowest, rail.highest].map(number);
        let limits = [ends[0].min(ends[1]), ends[0].max(ends[1])];
        Joint {
            at,
            other: self.middle(rail.to),
            shape: JointShape::Line {
                way: [way.cos(), way.sin()],
                limits: rail.limited.then_some(limits),
            },
        }
    }

    fn middle(&self, of: Option<EntityId>) -> Option<At> {
        of.map(|of| point(self.world.objects.place(&self.world.place, of).position))
    }

    /// Both ends of the rope of an object, as they are before anything moved.
    pub fn rope_ends(&self, id: u32) -> Option<[At; 2]> {
        let rope = self.world.rope.get(self.entity(id)?)?;
        let place = self.place(id);
        let to = rope.to.filter(|to| self.world.objects.get(*to).is_some());
        let far = match to {
            Some(to) => self.world.objects.place(&self.world.place, to).point(rope.there),
            None => place.position + rope.there,
        };
        Some([point(place.point(rope.at)), point(far)])
    }

    /// Ties one end of the rope of an object to another point in the world.
    pub fn rope_end_at(&self, id: u32, is_far: bool, at: At) -> Vec<Change> {
        let Some(rope) = self.entity(id).and_then(|id| self.world.rope.get(id)) else {
            return Vec::new();
        };
        let place = self.place(id);
        let to = rope.to.filter(|to| self.world.objects.get(*to).is_some());
        let (field, value) = match to {
            _ if !is_far => ("at", place.inner_point(to_vec(at))),
            Some(to) => {
                let other = self.world.objects.place(&self.world.place, to);
                ("there", other.inner_point(to_vec(at)))
            }
            None => ("there", to_vec(at) - place.position),
        };
        vec![set(id, "rope", field, vector(point(value)))]
    }

    /// Holds an object at another point in the world, with its hinge, its rail or both.
    pub fn joint_at(&self, id: u32, at: At) -> Vec<Change> {
        let place = self.place(id);
        let inner = vector(point(place.inner_point(to_vec(at))));
        let entity = self.entity(id);
        let has = [
            ("hinge", entity.is_some_and(|entity| self.world.hinge.has(entity))),
            ("rail", entity.is_some_and(|entity| self.world.rail.has(entity))),
        ];
        let has = has.into_iter().filter(|(_, has)| *has);
        has.map(|(component, _)| set(id, component, "at", inner.clone())).collect()
    }

    /// Puts an object that nothing else puts in its place somewhere in the world.
    fn move_to(&self, document: &Document, id: u32, position: At) -> Change {
        let outer = self.outer(document.parent(id));
        set(id, "place", "position", vector(point(outer.inner_point(to_vec(position)))))
    }

    /// Turns an object to an angle in the world, in radians.
    pub fn turn_to(&self, document: &Document, id: u32, angle: f64) -> Change {
        let outer = radians(self.outer(document.parent(id)).angle);
        let degrees = (angle - outer).to_degrees().rem_euclid(360.0);
        set(id, "place", "angle", decimal(degrees, 1))
    }

    /// Gives an object a new size, and puts its middle at a place. `start` is how it
    /// looked before, if it is a free form: its points move, and not its place.
    pub fn resize_to(
        &self,
        document: &Document,
        id: u32,
        bounds: Bounds,
        start: Option<&Figure>,
    ) -> Vec<Change> {
        if let Some(start) = start {
            let component = if self.sized(id) == Sized::Shape { "shape" } else { "collider" };
            let half = bounds.half;
            let corners = start.corners.iter().map(|[x, y]| [x * half[0], y * half[1]]);
            let corners: Vec<At> = corners.map(|at| bounds.outer(at)).collect();
            return self.go_around(id, component, &corners);
        }
        let scale = point(self.place(id).scale);
        let size = [0, 1].map(|axis| {
            let scale = if scale[axis] == 0.0 { 1.0 } else { scale[axis].abs() };
            bounds.half[axis] * 2.0 / scale
        });
        let place = self.place_in_text(id, bounds);
        let place = place.or_else(|| self.place_beside_collider(id, bounds));
        let place = place.unwrap_or(bounds.center);
        let mut changes = self.move_resized(document, id, place, bounds.half);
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
            Sized::Text => changes.extend(self.resize_text(id, bounds, size[0])),
            Sized::Camera => changes.push(set(id, "camera", "height", decimal(size[1], 2))),
            Sized::Acoustics => changes.push(set(id, "acoustics", "size", vector(size))),
            Sized::Line | Sized::Tiles | Sized::Contents | Sized::Nothing => {}
        }
        changes
    }

    /// Where the place of a text is if its lines are inside of these bounds.
    fn place_in_text(&self, id: u32, bounds: Bounds) -> Option<At> {
        let entity = self.entity(id).filter(|_| self.sized(id) == Sized::Text)?;
        let anchor = self.anchor(entity);
        Some(bounds.outer([0, 1].map(|axis| anchor[axis] * bounds.half[axis])))
    }

    /// Makes the letters of a text larger, and its width with them, so that the lines end
    /// where they did.
    fn resize_text(&self, id: u32, bounds: Bounds, width: f64) -> Vec<Change> {
        let text = self.entity(id).and_then(|entity| self.world.text.get(entity));
        let Some(text) = text else { return Vec::new() };
        let growth = bounds.half[1] / self.bounds(id).half[1].max(0.001);
        let mut changes = vec![set(id, "text", "size", decimal(number(text.size) * growth, 3))];
        if text.width > Fx::ZERO {
            changes.push(set(id, "text", "width", decimal(width, 3)));
        }
        changes
    }

    /// Gives the lines of a text another width. `bounds` are as high as the text was before
    /// that.
    pub fn widen_text(&self, document: &Document, id: u32, bounds: Bounds) -> Vec<Change> {
        let place = self.place_in_text(id, bounds).unwrap_or(bounds.center);
        let scale = point(self.place(id).scale)[0].abs();
        let width = bounds.half[0] * 2.0 / if scale == 0.0 { 1.0 } else { scale };
        let mut changes = self.move_all(document, &[(id, place)], None);
        changes.push(set(id, "text", "width", decimal(width, 2)));
        changes
    }

    /// How an object looks if its size is that of a free form, for [`Stage::resize_to`].
    pub fn free_figure(&self, id: u32) -> Option<Figure> {
        match self.sized(id) {
            Sized::Shape => self.free(id, "shape"),
            Sized::Collider => self.free(id, "collider"),
            _ => None,
        }
    }

    /// A collider that has the size of the shape or sprite keeps it.
    fn resize_collider(&self, id: u32, size: At) -> Option<Change> {
        let entity = self.entity(id)?;
        let collider = self.world.collider.get(entity).filter(|known| known.form != Form::Free)?;
        let is_same = point(collider.size) == self.size(entity)?;
        is_same.then(|| set(id, "collider", "size", vector(size)))
    }

    /// Puts objects inside of `parent` without moving them in the world. `before`
    /// is the object that they come before, or nothing for the end. What goes into a stack
    /// also gets its place in there.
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
        let around = parent.and_then(|id| self.entity(id));
        if let Some(stack) = around.filter(|id| self.world.stack.has(*id)) {
            changes.extend(self.put_into_stack(stack, ids, before));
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

/// Whether a side points up that goes along here, counterclockwise around what is solid.
fn points_up([x, y]: At) -> bool {
    -x > UPWARD * x.hypot(y)
}

/// An upright box around some points.
fn around_points(points: &[At]) -> Bounds {
    let ends = [0, 1].map(|axis| {
        let along = || points.iter().map(|at| at[axis]);
        (along().fold(f64::MAX, f64::min), along().fold(f64::MIN, f64::max))
    });
    let center = ends.map(|(low, high)| (low + high) / 2.0);
    Bounds { center, angle: 0.0, half: ends.map(|(low, high)| (high - low) / 2.0) }
}

impl Figure {
    /// The sides that hold something if this is a platform. Something round has none.
    pub fn tops(&self) -> Vec<[At; 2]> {
        const BOX: [At; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

        if self.is_round {
            return Vec::new();
        }
        let corners = if self.corners.is_empty() { &BOX[..] } else { &self.corners };
        let half = self.bounds.half;
        let sized = |[x, y]: &At| [x * half[0], y * half[1]];
        let ends = corners.iter().map(sized).zip(corners.iter().cycle().skip(1).map(sized));
        let sides: Vec<[At; 2]> = ends.map(|(start, end)| [start, end]).collect();
        // Free forms can go around the other way.
        let area: f64 =
            sides.iter().map(|[start, end]| start[0] * end[1] - end[0] * start[1]).sum();
        let way = area.signum();
        let is_top = |[start, end]: &[At; 2]| {
            points_up([(end[0] - start[0]) * way, (end[1] - start[1]) * way])
        };
        let tops = sides.into_iter().filter(is_top);
        tops.map(|side| side.map(|end| self.bounds.outer(end))).collect()
    }

    pub fn contains(&self, at: At) -> bool {
        if self.corners.is_empty() {
            return self.bounds.contains(at, 0.0);
        }
        let ([x, y], half) = (self.bounds.inner(at), self.bounds.half);
        let has_size = half.iter().all(|half| *half > 0.0);
        has_size && outline::contains(&self.corners, [x / half[0], y / half[1]])
    }
}

impl Bounds {
    /// A point from the world, seen from the middle of the box.
    pub fn inner(&self, at: At) -> At {
        turn([at[0] - self.center[0], at[1] - self.center[1]], -self.angle)
    }

    /// The reverse of [`Bounds::inner`].
    pub fn outer(&self, inner: At) -> At {
        let turned = turn(inner, self.angle);
        [turned[0] + self.center[0], turned[1] + self.center[1]]
    }

    pub fn contains(&self, at: At, margin: f64) -> bool {
        let inner = self.inner(at);
        (0..2).all(|axis| inner[axis].abs() <= self.half[axis] + margin)
    }

    pub fn corners(&self) -> [At; 4] {
        [[-1.0, 1.0], [1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]]
            .map(|side: At| self.outer([side[0] * self.half[0], side[1] * self.half[1]]))
    }

    /// Moves the side or corner in the direction `side` to a point in the world.
    /// The other side stays, or moves the other way with `both_sides`.
    pub fn drag(&self, side: At, to: At, ratio: bool, both_sides: bool) -> Bounds {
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
pub fn snap(value: f64, step: f64) -> f64 {
    (value / step).round() * step
}

/// A number the way it is stored, with at most this many digits after the point.
pub fn decimal(value: impl Into<f64>, digits: usize) -> String {
    /// As far as a number of the game goes.
    const MOST: f64 = 2_147_483_647.0;
    let text = format!("{:.digits$}", value.into().clamp(-MOST, MOST));
    let short = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text.as_str()
    };
    if short == "-0" { "0".to_owned() } else { short.to_owned() }
}

pub fn vector([x, y]: [impl Into<f64>; 2]) -> String {
    format!("{} {}", decimal(x, 3), decimal(y, 3))
}

/// The fields of a collider that looks like a shape.
pub fn collider_like(shape: &Part) -> Vec<(String, String)> {
    let mut fields = shape.fields.clone();
    fields.retain(|(name, _)| matches!(name.as_str(), "form" | "size" | "points"));
    // A round shape is a pill if its sides differ. A round collider is always a circle.
    let size = shape.field("size").and_then(|size| size.split_once(' '));
    let form = fields.iter_mut().find(|(name, value)| name == "form" && value == "Round");
    if let Some((_, form)) = form.filter(|_| size.is_some_and(|(x, y)| x != y)) {
        *form = "Capsule".to_owned();
    }
    fields
}

/// Points the way a scene stores them.
pub fn points_text(points: &[At]) -> String {
    points.iter().map(|at| vector(*at)).collect::<Vec<_>>().join(", ")
}

fn turn([x, y]: At, angle: f64) -> At {
    let (sin, cos) = angle.sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

fn divide(a: At, b: At) -> At {
    [0, 1].map(|axis| if b[axis] == 0.0 { a[axis] } else { a[axis] / b[axis] })
}

/// The closest value that rules can use. Only for editing: rules never see a
/// float.
fn from_f64(value: f64) -> Fx {
    Fx::saturating_from_raw((value * 65_536.0).round() as i64)
}

fn number(value: Fx) -> f64 {
    value.raw() as f64 / 65_536.0
}

/// A hinge or a rail, as the editor draws it.
pub struct Joint {
    /// Where it holds the object.
    pub at: At,
    /// The middle of the object that it hangs on or belongs to.
    pub other: Option<At>,
    pub shape: JointShape,
}

pub enum JointShape {
    /// A hinge, with the angles of its limits around the point, counterclockwise.
    Turn(Option<[f64; 2]>),
    /// A rail: which way it goes, and how far back and forth it reaches.
    Line { way: At, limits: Option<[f64; 2]> },
}

/// Counterclockwise.
fn radians(angle: Angle) -> f64 {
    f64::from(angle.raw()) / 65_536.0 * std::f64::consts::TAU
}

fn to_vec(point: At) -> Vec2 {
    Vec2::new(from_f64(point[0]), from_f64(point[1]))
}

/// Reads a value the way the game will, and returns it in its shortest form.
pub fn check<T: FieldValue>(text: &str) -> Option<String> {
    let objects = Objects::new();
    T::from_text(text.trim(), &objects).map(|value| value.to_text(&objects))
}

#[cfg(test)]
mod tests {
    use lindworm_player::Fonts;
    use lindworm_world::{Actions, Fx};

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

    fn close(a: At, b: At) -> bool {
        (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
    }

    /// Moves every object of every scene on its own, and compares the stage that followed
    /// with one that read everything again.
    fn check_follows(mut document: Document) -> usize {
        let scenes: Vec<String> = document.scenes().map(|(name, _)| name.to_owned()).collect();
        let mut followed = 0;
        for name in scenes {
            assert!(document.open(&name));
            let ids: Vec<u32> = document.scene().objects.iter().map(|object| object.id).collect();
            for id in ids {
                let mut stage = Stage::new(&document.alone());
                let [x, y] = stage.position(id);
                let changes = stage.move_all(&document, &[(id, [x + 0.75, y - 1.25])], None);
                let is_move = changes.iter().all(|change| {
                    matches!(change, Change::SetField { component, field, .. }
                        if component == "place" && field == "position")
                });
                if !is_move || !document.apply("Move", changes) {
                    continue;
                }
                if stage.follow(&document, &[Followed::position(id)]) {
                    followed += 1;
                    let read = Stage::new(&document.alone());
                    let [got, want] = [&stage, &read].map(|stage| format!("{:?}", stage.scenery));
                    assert!(got == want, "{name} {id:08x}:\n{got}\n{want}");
                }
                document.undo();
                assert!(document.open(&name));
            }
        }
        followed
    }

    /// Gives every field that can be followed of every object of every scene another value,
    /// and compares the stage that followed with one that read everything again.
    fn check_follows_sizes(mut document: Document) -> usize {
        let scenes: Vec<String> = document.scenes().map(|(name, _)| name.to_owned()).collect();
        let mut followed = 0;
        for name in scenes {
            assert!(document.open(&name));
            let objects = document.scene().objects.clone();
            for object in objects {
                let id = object.id;
                for (component, field, value) in [
                    ("place", "angle", "35"),
                    ("shape", "size", "1.5 0.75"),
                    ("sprite", "size", "0.5 1.25"),
                    ("collider", "size", "2 0.5"),
                    ("text", "size", "0.7"),
                    ("text", "width", "3"),
                ] {
                    if component != "place" && object.part(component).is_none() {
                        continue;
                    }
                    let mut stage = Stage::new(&document.alone());
                    let change = set(id, component, field, value.to_owned());
                    if !document.apply("Change", [change]) {
                        continue;
                    }
                    assert!(can_follow(component, field));
                    let (component, field) = (component.to_owned(), field.to_owned());
                    if stage.follow(&document, &[Followed { object: id, component, field }]) {
                        followed += 1;
                        let read = Stage::new(&document.alone());
                        let [got, want] =
                            [&stage, &read].map(|stage| format!("{:?}", stage.scenery));
                        assert!(got == want, "{name} {id:08x} {value}:\n{got}\n{want}");
                    }
                    document.undo();
                    assert!(document.open(&name));
                }
            }
        }
        followed
    }

    const TIED: &str = "lindworm-scene 1

object 00000001 Post
  place
    position 0 4
  shape

object 00000002 Ball
  place
    position 3 0
  shape
  body
  rope
    to 00000001
    there 0 0

object 00000003 Lift
  place
    position -4 0
  shape
  body
  rail
    to 00000001
    direction 90

object 00000004 Laser
  place
    position -2 -2
  line
    to 00000001
";

    const CROWDED: &str = "lindworm-scene 1

object 00000001 Post
  place
    position 0 4
  shape

object 00000002 Flag
  in 00000001
  place
    position 1 0
  shape
  text
    text Flag

object 00000003 Ball
  place
    position 3 0
  shape
  rope
    to 00000001

object 00000004 Laser
  place
    position -2 -2
  line
    to 00000001

object 00000005 Tree
  place
    position 5 0
  shape
  drawing
    by_height true

object 00000006 Eye
  place
  camera

object 00000007 Panel
  place
  overlay

object 00000008 Badge
  in 00000007
  place
    position 1 1
  shape
";

    #[test]
    fn only_what_moved_is_drawn_anew_where_that_gives_the_same_picture() {
        let mut document = Document::new(Scene::parse(CROWDED).unwrap());
        // The rope of a hidden ball still ends on the post that moves.
        for hidden in [HashSet::new(), HashSet::from([3])] {
            let sight = || Sight { hidden: hidden.clone(), ..Sight::default() };
            let mut stage = Stage::seen(&document.alone(), sight());
            // A tree that is sorted by its height, a camera, and a part of an interface.
            let others = [(5, false), (6, false), (8, false)];
            for (id, is_enough) in [(1, true), (2, true), (4, true)].into_iter().chain(others) {
                let [x, y] = stage.position(id);
                let changes = stage.move_all(&document, &[(id, [x + 0.75, y - 1.25])], None);
                assert!(document.apply("Move", changes));
                assert!(stage.follow(&document, &[Followed::position(id)]));
                assert_eq!(stage.redraw(&[Followed::position(id)]), is_enough, "{id}");
                let read = Stage::seen(&document.alone(), sight());
                let [got, want] = [&stage, &read].map(|stage| format!("{:?}", stage.scenery));
                assert_eq!(got, want, "{id}");
            }
        }
    }

    #[test]
    fn moving_without_reading_again_draws_the_same() {
        let tied = Document::new(Scene::parse(TIED).unwrap());
        assert_eq!(check_follows(tied), 4);
        // Every scene of the arena, which has interfaces, stacks and copies.
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/arena/scenes");
        let read = |name: &str| {
            let text = std::fs::read_to_string(format!("{folder}/{name}.scene")).unwrap();
            Scene::parse(&text).unwrap()
        };
        let mut main = read("main");
        for folder_in in ["", "parts/"] {
            for file in std::fs::read_dir(format!("{folder}/{folder_in}")).unwrap() {
                let path = file.unwrap().path();
                let Some(stem) = path.file_stem().filter(|_| path.is_file()) else { continue };
                let name = format!("{folder_in}{}", stem.to_string_lossy());
                if name != "main" {
                    main.others.push((name.clone(), read(&name)));
                }
            }
        }
        main.others.sort_by(|(one, _), (other, _)| one.cmp(other));
        assert!(check_follows(Document::new(main.clone())) > 50);
        assert!(check_follows_sizes(Document::new(main)) > 50);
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
    fn a_number_with_too_many_digits_does_not_end_the_editor() {
        for values in [
            "burst 2000000000",
            "rate 2147483647\n    life 2147483647\n    ahead true",
            "burst 2147483647\n    rate 2147483647\n    life 2147483647\n    ahead true",
        ] {
            let scene = format!(
                "lindworm-scene 1\n\nobject 00000001 Sparks\n  place\n  particles\n    {values}\n"
            );
            let mut stage = Stage::new(&Scene::parse(&scene).unwrap());
            let [id] = stage.world.particles.ids()[..] else { panic!("one object") };
            let (rate, burst) = (stage.world.particles[id].rate, stage.world.particles[id].burst);
            stage.flow(3, &[]);
            let particles = &stage.world.particles[id];
            let count = particles.count();
            assert!((50_000..150_000).contains(&count), "{values}: {count}");
            assert_eq!((particles.rate, particles.burst), (rate, burst), "only what is shown");
        }
    }

    /// A map is never mirrored, so a cell is where it is seen.
    #[test]
    fn the_cells_of_a_map_do_not_care_about_the_sign_of_its_scale() {
        let grid = |scale: &str| {
            let scene = format!(
                "lindworm-scene 1\n\nobject 00000001 Map\n  place\n    position 3 1\n    \
                 scale {scale}\n  tiles\n    size 1 0.5\n    cells\n      0 0 0*2\n"
            );
            let stage = Stage::new(&Scene::parse(&scene).unwrap());
            let map = stage.map(1).unwrap().0;
            let cell = Cell::new(1, 0);
            let bounds = stage.around_cell(map, cell);
            assert_eq!(stage.cell_at(map, bounds.center), cell);
            (bounds.center, bounds.half)
        };
        assert_eq!(grid("2 2"), ([6.0, 1.5], [1.0, 0.5]));
        for scale in ["-2 2", "2 -2", "-2 -2"] {
            assert_eq!(grid(scale), grid("2 2"), "{scale}");
        }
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

    /// A turned, mirrored and larger object with a free form, 4 wide and 2 high.
    const RAMP: &str = "lindworm-scene 1

object 00000001 Ramp
  place
    position 10 5
    angle 90
    scale -2 2
  shape
    form Free
    points 0 0, 4 0, 4 2
  collider
    form Free
    points 0 0, 4 0, 4 2
";

    const FOOT: &str = "lindworm-scene 1

object 00000001 Tree
  place
    position 10 5
    angle 90
    scale 2 2
  collider
    size 1 0.5
    offset 0 -1
";

    #[test]
    fn a_collider_with_an_offset_is_shown_and_resized_where_it_is() {
        let mut document = Document::new(Scene::parse(FOOT).unwrap());
        let stage = Stage::new(document.scene());
        // Down is to the right of what is turned by a quarter.
        let bounds = stage.bounds(1);
        assert!(close(bounds.center, [12.0, 5.0]) && close(bounds.half, [1.0, 0.5]), "{bounds:?}");
        let wider = Bounds { center: [12.0, 6.0], half: [2.0, 0.5], ..bounds };
        document.apply("Wider", stage.resize_to(&document, 1, wider, None));
        let stage = Stage::new(document.scene());
        let after = stage.bounds(1);
        assert!(close(after.center, wider.center) && close(after.half, wider.half), "{after:?}");
        // Its corners take the offset into its points, and nothing moves.
        let corners = stage.corners_like(1, "collider").unwrap();
        document.apply("Free", stage.go_around(1, "collider", &corners));
        let free = Stage::new(document.scene()).bounds(1);
        assert!(close(free.center, wider.center) && close(free.half, wider.half), "{free:?}");
        let collider = document.scene().get(1).unwrap().part("collider").unwrap();
        assert_eq!(collider.field("offset"), Some("0 0"));
    }

    #[test]
    fn particles_come_from_the_object_and_not_from_its_collider() {
        let text = format!("{FOOT}  particles\n    area 2 1\n");
        let stage = Stage::new(Document::new(Scene::parse(&text).unwrap()).scene());
        let (area, _) = stage.emitting(1).unwrap();
        assert!(close(area.center, [10.0, 5.0]), "{area:?}");
    }

    fn points(document: &Document, component: &str) -> String {
        let part = document.scene().get(1).unwrap().part(component).unwrap();
        part.field("points").unwrap().to_owned()
    }

    #[test]
    fn a_free_form_is_where_its_corners_are() {
        let document = Document::new(Scene::parse(RAMP).unwrap());
        let stage = Stage::new(document.scene());
        let corners = stage.corners(1, "shape").unwrap();
        // To the left of its place, and then turned by a quarter.
        let expected = [[10.0, 5.0], [10.0, -3.0], [6.0, -3.0]];
        assert!(corners.iter().zip(expected).all(|(a, b)| close(*a, b)), "{corners:?}");
        let bounds = stage.bounds(1);
        assert!(close(bounds.center, [8.0, 1.0]) && close(bounds.half, [4.0, 2.0]), "{bounds:?}");
        assert!(stage.is_on(1, [9.5, -2.0]) && !stage.is_on(1, [6.5, 4.0]), "only the ramp itself");
    }

    #[test]
    fn corners_come_back_to_the_same_points() {
        let mut document = Document::new(Scene::parse(RAMP).unwrap());
        let stage = Stage::new(document.scene());
        let mut corners = stage.corners(1, "shape").unwrap();
        document.apply("Same", stage.go_around(1, "shape", &corners));
        assert_eq!(points(&document, "shape"), "0 0, 4 0, 4 2");
        corners[2] = [6.0, 1.0];
        document.apply("Corner", stage.go_around(1, "shape", &corners));
        assert_eq!(points(&document, "shape"), "0 0, 4 0, 2 2");
        assert_eq!(points(&document, "collider"), "0 0, 4 0, 2 2", "it was the same before");
    }

    #[test]
    fn resizing_a_free_form_moves_its_points_and_not_its_place() {
        let mut document = Document::new(Scene::parse(RAMP).unwrap());
        // As while dragging: every step begins at the same start.
        let start = Stage::new(document.scene());
        let (bounds, figure) = (start.bounds(1), start.free_figure(1).unwrap());
        for width in [0.01, 3.0, 8.0] {
            let stage = Stage::new(document.scene());
            let wider = Bounds { half: [width, 2.0], ..bounds };
            document.apply("Resize", stage.resize_to(&document, 1, wider, Some(&figure)));
        }
        assert_eq!(points(&document, "shape"), "-2 0, 6 0, 6 2");
        assert_eq!(points(&document, "collider"), points(&document, "shape"));
        assert_eq!(Stage::new(document.scene()).position(1), [10.0, 5.0]);
    }

    #[test]
    fn every_form_can_become_a_free_one() {
        for form in ["Box", "Round", "Capsule", "Triangle", "Ramp", "Diamond", "Hexagon"] {
            let scene = format!(
                "lindworm-scene 1\n\nobject 00000001 It\n  place\n    position 3 1\n    angle 30\n  \
                 shape\n    form {form}\n    size 2 5\n"
            );
            let mut document = Document::new(Scene::parse(&scene).unwrap());
            let stage = Stage::new(document.scene());
            let before = stage.bounds(1);
            let corners = stage.corners_like(1, "shape").unwrap();
            assert!(stage.accepts(1, &corners), "{form}: {corners:?}");
            document.apply("Free", stage.go_around(1, "shape", &corners));
            let after = Stage::new(document.scene()).bounds(1);
            // The corners of a round form are a little inside of the box around it.
            let is_alike = (0..2).all(|axis| (before.half[axis] - after.half[axis]).abs() < 0.05);
            assert!(is_alike && close(before.center, after.center), "{form}: {after:?}");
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
        let turned = Bounds { angle: std::f64::consts::FRAC_PI_2, ..bounds };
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
        document.apply("Resize", stage.resize_to(&document, 2, bounds, None));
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
            let stage = measured(&document);
            let bounds = stage.bounds(1);
            let drawn = crate::view::paint::bounds(&stage.scenery, &stage.scenery.items[0]);
            assert!(close(bounds.center, drawn.center), "{align}: {bounds:?} {drawn:?}");
            // It is turned, so that its letters go up.
            assert!(close(bounds.center, [3.0, 2.0 - anchor * bounds.half[0]]), "{bounds:?}");

            let half = [bounds.half[0] * 2.0, bounds.half[1] * 2.0];
            document
                .apply("Resize", stage.resize_to(&document, 1, Bounds { half, ..bounds }, None));
            let resized = measured(&document).bounds(1);
            assert!(close(resized.center, bounds.center), "{align}: {resized:?}");
            assert!(close(resized.half, half), "{align}: {resized:?}");
        }
    }

    fn measured(document: &Document) -> Stage {
        let mut stage = Stage::new(document.scene());
        let media = Media { pictures: &Pictures::default(), fonts: &Fonts::default() };
        stage.measure(&KeyReader::new(&Actions::default()), media);
        stage
    }

    /// The other side of it stays where it is, whichever part is at the place of the object.
    #[test]
    fn a_text_gets_as_wide_as_its_frame() {
        for vertical in ["Top", "Middle", "Bottom"] {
            let text = format!(
                "lindworm-scene 1\n\nobject 00000001 Text\n  place\n    scale 2 2\n  text\n    \
                 font smooth\n    text Some words that need two lines\n    vertical {vertical}\n"
            );
            let mut document = Document::new(Scene::parse(&text).unwrap());
            let stage = measured(&document);
            let before = stage.bounds(1);
            let left = before.center[0] - before.half[0];
            let narrow = before.drag([1.0, 0.0], [left + 24.0, 0.0], false, false);
            document.apply("Narrow", stage.widen_text(&document, 1, narrow));
            let after = measured(&document).bounds(1);
            assert!(close([after.half[0], after.center[0]], [12.0, left + 12.0]), "{after:?}");
            assert!(after.half[1] > 2.0 * before.half[1], "it has two lines: {after:?}");
            let text = document.scene().get(1).unwrap().part("text").unwrap();
            assert_eq!(text.field("width"), Some("12"));
        }
    }

    /// A platform shows which of its sides holds things, whichever way it is turned.
    #[test]
    fn only_what_points_up_is_the_top_of_a_platform() {
        let tops = |more: &str| {
            let text = format!("lindworm-scene 1\n\nobject 1 Plank\n{more}");
            let stage = Stage::new(&Scene::parse(&text).unwrap());
            let (figure, is_platform) = stage.colliders().next().unwrap();
            assert!(is_platform);
            figure.tops()
        };
        let sized = "  collider\n    size 4 2\n    one_way true\n";
        let [[right, left]] = tops(sized)[..] else { panic!("a box has one") };
        assert!(close(right, [2.0, 1.0]) && close(left, [-2.0, 1.0]));
        // The physics takes what is up for the platform itself.
        let turned = format!("  place\n    angle 90\n{sized}");
        let [[right, left]] = tops(&turned)[..] else { panic!("a box has one") };
        assert!(close(right, [-1.0, 2.0]) && close(left, [-1.0, -2.0]));
        // Clockwise, with a roof that has two sides.
        let free = "  collider\n    form Free\n    points -2 0, 0 1, 2 0\n    one_way true\n";
        assert_eq!(tops(free).len(), 2);
        assert!(tops("  collider\n    form Round\n    one_way true\n").is_empty());
    }

    #[test]
    fn things_go_through_the_sides_and_the_bottom_of_platform_tiles() {
        let text = "lindworm-scene 1\n\nobject 1 Land\n  tiles\n    picture land.png\n    \
                    cells \n      0 0 0 1\n";
        let mut scene = Scene::parse(text).unwrap();
        let platform = TileForm::named("platform").unwrap();
        let forms = [(0, platform), (1, TileForm::FULL)].into_iter().collect();
        scene.sheets.push(Sheet { columns: 2, forms, ..Sheet::new("land.png") });
        let stage = Stage::new(&scene);
        let view = Bounds { center: [0.0; 2], angle: 0.0, half: [5.0; 2] };
        let sides = stage.solid_sides(view);
        let open = sides.iter().filter(|side| side.is_open);
        // The full tile covers the right side of the platform, but not the other way round.
        assert_eq!((sides.len(), open.count()), (7, 2), "{sides:?}");
    }

    const EXTREME: &str = "lindworm-scene 1

object 00000001 Giant
  place
    position 2147483647 -2147483648
    angle 45
    scale 100 -2147483648
  shape
    size 1000 -2147483648
    corner 2147483647
    border -2147483648

object 00000002 Child
  in 00000001
  place
    position -2147483648 2147483647
    scale 2147483647 2147483647
  sprite
    size 2147483647 -2147483648
  hinge
    at 2147483647 2147483647

object 00000003 Grandchild
  in 00000002
  place
    position 30000 30000
    scale 0 -2147483648
  text
    size -2147483648
  collider
    size 2147483647 2147483647

object 00000004 Flat
  place
    scale -2147483648 -2147483648
  shape
    size -2147483648 -2147483648
  camera
    height 2147483647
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
            stage.joints(2).count();
            document.apply("Hinge", stage.joint_at(2, [-40_000.0, 40_000.0]));
            document.apply("Move", [stage.move_to(&document, id, [40_000.0, -40_000.0])]);
            document.apply("Resize", stage.resize_to(&document, id, bounds, None));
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
