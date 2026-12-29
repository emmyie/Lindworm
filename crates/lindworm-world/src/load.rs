//! Turns scenes into objects of a world.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{EntityId, Vec2};

use crate::interface::settle;
use crate::list::split;
use crate::objects::Known;
use crate::project::remove_gone;
use crate::regions::Regions;
use crate::scene::top_of;
use crate::sprite::{Animated, begin_animations, sheet_of};
use crate::{
    AnyTable, DataTable, Frames, Kind, Objects, Place, Project, Scene, SceneFile, SceneObject,
    Sheet, Touches,
};

/// Something in a scene that the game cannot use. It is left out.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Default, Debug)]
pub struct Issue {
    /// The table and the row, if it is about a table of data and not about an object.
    pub row: Option<[String; 2]>,
    /// Empty for the main scene.
    pub scene: String,
    pub object: u32,
    pub component: String,
    /// Empty if it is about the whole component, or the whole object if that is
    /// empty too.
    pub field: String,
    pub problem: String,
}

/// Fills an empty world with the main scene, and with the first level if there is
/// one. Everything that fits is used.
pub fn load(world: &mut impl Project, all: &Scene) -> Vec<Issue> {
    lindworm_crew::limit_cores(u32::try_from(all.game.cores).unwrap_or(0));
    let mut issues = fill_rows(world, all);
    let (_, new) = adding(world, all, |loader| loader.add_all("", &all.objects, Within::World));
    issues.extend(new);
    match &all.level {
        Some(level) => issues.extend(open_level(world, all, level)),
        None => settle(world),
    }
    issues
}

/// What the game cannot use in any of its scenes, including those that only rules
/// add.
pub fn check<W: Project>(all: &Scene) -> Vec<Issue> {
    let mut issues = fill_rows(&mut W::new(0, &Scene::default()), all);
    let others = all.others.iter().map(|(name, scene)| (name.as_str(), scene));
    for (name, scene) in core::iter::once(("", all)).chain(others) {
        let mut world = W::new(0, &Scene::default());
        let (_, new) =
            adding(&mut world, all, |loader| loader.add_all(name, &scene.objects, Within::World));
        issues.extend(new);
    }
    issues
}

/// Fills the tables of data. A row that names something that is not there is reported, but
/// keeps what it says.
fn fill_rows(world: &mut impl Project, all: &Scene) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut tables = world.rows_mut();
    for DataTable { name, rows } in &all.tables {
        let mut report = |row: &str, field: &str, problem: String| {
            let row = Some([name.clone(), row.to_owned()]);
            issues.push(Issue { row, field: field.to_owned(), problem, ..Issue::default() });
        };
        let Some((_, table)) = tables.iter_mut().find(|(known, _)| known == name) else {
            report("", "", "the game has no such table".to_owned());
            continue;
        };
        for (row, field, problem) in table.fill(rows) {
            report(&row, &field, problem);
        }
        for row in rows {
            for (field, text) in &row.fields {
                let kind = table.fields().iter().find(|known| known.name == field);
                if let Some(Err(problem)) = kind.map(|field| find_named(all, field.kind, text)) {
                    report(&row.name, field, problem);
                }
            }
        }
    }
    issues
}

/// Whether the scenes and rows that a text names are there, for a field of this kind.
fn find_named(all: &Scene, kind: Kind, text: &str) -> Result<(), String> {
    match kind {
        Kind::Scene if !text.is_empty() => find(all, text).map(|_| ()),
        Kind::Row(table) if !text.is_empty() => {
            let is_there = all.table(table).is_some_and(|table| table.row(text).is_some());
            let problem = || format!("the table `{table}` has no row called `{text}`");
            is_there.then_some(()).ok_or_else(problem)
        }
        // If it is no list, that is reported anyway.
        Kind::List(inner) => {
            let items = split(text).unwrap_or_default();
            items.iter().try_for_each(|item| find_named(all, *inner, item))
        }
        _ => Ok(()),
    }
}

/// Adds a copy of a scene, and returns the object at its top.
///
/// # Panics
///
/// If there is no such scene, or if it cannot be placed.
#[track_caller]
pub fn add_scene(world: &mut impl Project, all: &Scene, name: &str, position: Vec2) -> EntityId {
    match try_add_scene(world, all, name, position) {
        Ok(id) => id,
        Err(problem) => panic!("{problem}"),
    }
}

/// Adds a scene like [`add_scene`], but gives the problem back instead of panicking.
/// For a name that came from a scene file: that is reported when the scene is
/// loaded, and must not stop the game when a button is pressed.
pub(crate) fn try_add_scene(
    world: &mut impl Project,
    all: &Scene,
    name: &str,
    position: Vec2,
) -> Result<EntityId, String> {
    let (added, _) = adding(world, all, |loader| {
        let (name, _, top) = find_part(all, name)?;
        let id = loader.objects.add(&top.name);
        loader.added.push(id);
        loader.copy(name, id).map(|()| id)
    });
    let id = added?;
    let places = world.moving().place;
    let place = places.get(id).cloned().unwrap_or_default();
    places.set(id, Place { position, ..place });
    Ok(id)
}

/// Adds the objects of a region to the level that is open. They can refer to the objects of
/// its scene, which `own` names.
pub(crate) fn add_region(
    world: &mut impl Project,
    all: &Scene,
    level: EntityId,
    own: &[(u32, EntityId)],
    objects: &[SceneObject],
) -> Vec<Issue> {
    if objects.is_empty() {
        return Vec::new();
    }
    let ((), issues) = adding(world, all, |loader| {
        let mut beside = own.to_vec();
        beside.sort_by_key(|(id, _)| *id);
        loader.beside = beside.into();
        loader.add_all("", objects, Within::Level(level));
    });
    issues
}

/// Replaces everything that is not a part of the main scene with another scene.
pub fn open_level(world: &mut impl Project, all: &Scene, name: &str) -> Vec<Issue> {
    // A transition that was on the way to another level only shows this one.
    world.transitions().iter_mut().for_each(|(_, it)| it.level = SceneFile::default());
    let covering: BTreeSet<EntityId> = world.transitions().ids().into_iter().collect();
    world.tables_mut().0.remove_all_but_main(|id| covering.contains(&id));
    remove_gone(world);
    world.emitting().loose.clear();
    *world.moving().touches = Touches::default();
    *world.regions_mut() = Regions::default();
    let (opened, issues) = adding(world, all, |loader| {
        let level = loader.objects.add(name);
        loader.objects.set_level(level);
        match find(all, name) {
            Ok((name, scene)) => {
                loader.around.push(name);
                let own = loader.add_all(name, &scene.objects, Within::Level(level));
                Some((name, scene.regions, level, own))
            }
            Err(problem) => {
                loader.report("", 0, "", "", problem);
                None
            }
        }
    });
    settle(world);
    let mut issues = issues;
    if let Some((name, side, top, own)) = opened {
        let has_land = side > 0 && all.land.is_some();
        if has_land || world.generator(name).is_some() {
            issues.extend(crate::regions::open(world, name, side, top, own));
        }
    }
    issues
}

/// # Errors
///
/// If there is no such scene.
pub fn find<'a>(all: &'a Scene, name: &str) -> Result<(&'a str, &'a Scene), String> {
    let found = all.others.iter().find(|(other, _)| other == name);
    let (name, scene) = found.ok_or_else(|| format!("there is no scene called `{name}`"))?;
    Ok((name, scene))
}

/// A scene that can be a part of another one, with the object at its top.
pub(crate) fn find_part<'a>(
    all: &'a Scene,
    name: &str,
) -> Result<(&'a str, &'a Scene, &'a SceneObject), String> {
    let (name, scene) = find(all, name)?;
    let top = scene.top().ok_or_else(|| {
        let count = scene.outermost().count();
        format!("`{name}` cannot be placed, because it has {count} objects at the top and not one")
    })?;
    Ok((name, scene, top))
}

/// Where the objects of a scene go.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Within {
    /// They stand for themselves.
    World,
    /// They go into this object.
    Level(EntityId),
    /// This object is the one at the top, and the others are inside of it.
    Copy(EntityId),
}

struct Loader<'world, 'scene> {
    objects: &'world mut Objects,
    tables: Vec<(&'static str, &'world mut dyn AnyTable)>,
    all: &'scene Scene,
    /// The scenes that are being added right now, each inside of the one before.
    around: Vec<&'scene str>,
    added: Vec<EntityId>,
    /// Objects of another scene that those which are added now can refer to as well.
    /// The IDs of the scene around the one that is added, in their order.
    beside: Arc<[(u32, EntityId)]>,
    /// Which of the added objects have an animation or a sprite of their own, and
    /// where that is written.
    animated: Vec<(EntityId, &'scene str, u32)>,
    issues: Vec<Issue>,
}

/// Lets `add` put new objects into the world, and shows the first frames of their
/// animations.
fn adding<'scene, T>(
    world: &mut impl Project,
    all: &'scene Scene,
    add: impl FnOnce(&mut Loader<'_, 'scene>) -> T,
) -> (T, Vec<Issue>) {
    let (objects, tables) = world.tables_mut();
    let mut loader = Loader {
        objects,
        tables,
        all,
        around: Vec::new(),
        added: Vec::new(),
        beside: Arc::default(),
        animated: Vec::new(),
        issues: Vec::new(),
    };
    let result = add(&mut loader);
    let Loader { added, animated, mut issues, .. } = loader;
    // A scene that is placed many times has the same mistake in every copy.
    let mut seen = BTreeSet::new();
    issues.retain(|issue| seen.insert(issue.clone()));
    issues.extend(unknown_animations(world.animated(), &all.sheets, &animated));
    // The world may not know its own scenes yet.
    begin_animations(world.animated(), &all.sheets, &added);
    (result, issues)
}

impl<'scene> Loader<'_, 'scene> {
    /// Returns the objects of this scene with their IDs in it.
    fn add_all(
        &mut self,
        scene: &'scene str,
        objects: &'scene [SceneObject],
        within: Within,
    ) -> Vec<(u32, EntityId)> {
        let top = match within {
            Within::Copy(id) => top_of(objects).map(|top| (top.id, id)),
            _ => None,
        };
        let part_of = match within {
            Within::World => None,
            Within::Level(id) | Within::Copy(id) => Some(id),
        };
        // Every object must exist before one can refer to another.
        let mut own = Vec::new();
        for object in objects {
            let id = match top {
                Some((top, id)) if top == object.id => id,
                _ => self.add(object, part_of),
            };
            own.push((object.id, id));
        }
        let ids: Vec<EntityId> = own.iter().map(|(_, id)| *id).collect();
        let known = Known { own: own.iter().copied().collect(), beside: self.beside.clone() };
        // The scene around this one goes on with its own afterwards.
        let around = self.objects.know(known);
        for (object, id) in objects.iter().zip(&ids) {
            if within == Within::Copy(*id) {
                continue;
            }
            let parent = object.parent.and_then(|parent| self.objects.known(parent));
            if let (Some(missing), None) = (object.parent, parent) {
                let problem = format!("there is no object `{missing:08x}` for it to be inside of");
                self.report(scene, object.id, "", "", problem);
            }
            if let Some(added) = self.objects.get_mut(*id) {
                added.parent = parent.or(part_of);
            }
        }
        self.break_circles(scene, objects, &ids, part_of);
        for (object, id) in objects.iter().zip(ids) {
            self.fill(scene, object, id, within == Within::Copy(id));
        }
        self.objects.know(around);
        own
    }

    /// Puts an object that is inside of itself, directly or through others, on the
    /// outside. In each circle, that is the first one in the scene.
    fn break_circles(
        &mut self,
        scene: &str,
        objects: &[SceneObject],
        ids: &[EntityId],
        outside: Option<EntityId>,
    ) {
        for (object, id) in objects.iter().zip(ids) {
            if !self.objects.parents(*id).any(|parent| parent == *id) {
                continue;
            }
            if let Some(added) = self.objects.get_mut(*id) {
                added.parent = outside;
            }
            let problem = "it is inside of itself, through the objects around it".to_owned();
            self.report(scene, object.id, "", "", problem);
        }
    }

    fn add(&mut self, object: &SceneObject, part_of: Option<EntityId>) -> EntityId {
        let id = self.objects.add(&object.name);
        if let Some(added) = self.objects.get_mut(id) {
            added.scene_id = Some(object.id);
            added.part_of = part_of;
        }
        self.added.push(id);
        id
    }

    /// Gives an object its components. `is_top` is for the one at the top of a copy,
    /// which has a position of its own.
    fn fill(
        &mut self,
        scene: &'scene str,
        object: &'scene SceneObject,
        id: EntityId,
        is_top: bool,
    ) {
        if let Some(from) = &object.from
            && let Err(problem) = self.copy(from, id)
        {
            self.report(scene, object.id, "", "", problem);
        }
        for part in &object.parts {
            let component = part.component.as_str();
            if !self.add_component(scene, object.id, component, id) {
                let problem = "the game has no such component".to_owned();
                self.report(scene, object.id, component, "", problem);
                continue;
            }
            for (field, text) in &part.fields {
                if is_top && component == "place" && field == "position" {
                    continue;
                }
                if let Err(problem) = self.write(component, id, field, text) {
                    self.report(scene, object.id, component, field, problem);
                }
            }
        }
        let is_animated = object.part("animation").or(object.part("sprite")).is_some();
        if is_animated && !is_top {
            self.animated.push((id, scene, object.id));
        }
    }

    /// Returns false if the game has no such component.
    fn add_component(&mut self, scene: &str, object: u32, component: &str, id: EntityId) -> bool {
        let Some(table) = find_table(&mut self.tables, component) else { return false };
        let mut problem = None;
        if !table.has(id) {
            table.add(id);
            if let Some((field, text)) = self.all.game.default_of(component) {
                problem = table.write(id, field, &text, self.objects).err().map(|it| (field, it));
            }
        }
        if let Some((field, problem)) = problem {
            self.report(scene, object, component, field, problem);
        }
        true
    }

    fn write(
        &mut self,
        component: &str,
        id: EntityId,
        field: &str,
        text: &str,
    ) -> Result<(), String> {
        let Some(table) = find_table(&mut self.tables, component) else { return Ok(()) };
        if let Some(known) = table.fields().iter().find(|known| known.name == field) {
            find_named(self.all, known.kind, text)?;
        }
        table.write(id, field, text, self.objects)
    }

    /// Makes an object the top of a copy of a scene.
    fn copy(&mut self, name: &str, id: EntityId) -> Result<(), String> {
        let (name, scene, _) = find_part(self.all, name)?;
        if self.around.contains(&name) {
            return Err(format!("`{name}` cannot be inside of itself"));
        }
        self.around.push(name);
        self.add_all(name, &scene.objects, Within::Copy(id));
        self.around.pop();
        Ok(())
    }

    fn report(&mut self, scene: &str, object: u32, component: &str, field: &str, problem: String) {
        let [scene, component, field] = [scene, component, field].map(str::to_owned);
        let issue = Issue { row: None, scene, object, component, field, problem };
        self.issues.push(issue);
    }
}

/// Gives a field of an object in a loaded world another value, as loading would. False if
/// that does not work, and everything has to be loaded again.
pub fn rewrite(
    world: &mut impl Project,
    id: EntityId,
    component: &str,
    field: &str,
    text: &str,
) -> bool {
    let (objects, mut tables) = world.tables_mut();
    find_table(&mut tables, component)
        .is_some_and(|table| table.has(id) && table.write(id, field, text, objects).is_ok())
}

fn find_table<'a>(
    tables: &'a mut [(&'static str, &mut dyn AnyTable)],
    component: &str,
) -> Option<&'a mut dyn AnyTable> {
    let (_, table) = tables.iter_mut().find(|(name, _)| *name == component)?;
    Some(&mut **table)
}

/// Animations with a name that their picture does not have.
fn unknown_animations(
    world: Animated,
    sheets: &[Sheet],
    animated: &[(EntityId, &str, u32)],
) -> Vec<Issue> {
    let mut issues = Vec::new();
    for (id, scene, object) in animated {
        let (Some(animation), Some(sprite)) = (world.animations.get(*id), world.sprites.get(*id))
        else {
            continue;
        };
        let Frames::Named(name) = &animation.frames else { continue };
        let sheet = sheet_of(sheets, &sprite.picture);
        if sheet.and_then(|sheet| sheet.clip(name)).is_none() {
            issues.push(Issue {
                row: None,
                scene: (*scene).to_owned(),
                object: *object,
                component: "animation".to_owned(),
                field: "frames".to_owned(),
                problem: format!("`{name}` is not an animation of {}", sprite.picture.0),
            });
        }
    }
    issues
}
