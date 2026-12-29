//! What the scene view has to know about interfaces: how large the screen is, and what to
//! change when something is dragged that a pin or a stack puts in its place.

use std::collections::HashSet;

use lindworm_document::{Change, Document};
use lindworm_world::{EntityId, Pad, SceneObject, Stack};

use super::{
    Bounds, Sized, Stage, World, number, placed, point, radians, set, snap, to_vec, vector,
};
use crate::outline::At;

/// How far after the last thing in a stack another one is put, so that it is the last.
const FAR: f64 = 5.0;

/// The shape of the window in which the scene view shows an interface.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Window {
    #[default]
    Normal,
    Wide,
    Narrow,
}

/// How the user looks at a scene.
#[derive(Default)]
pub struct Sight {
    pub hidden: HashSet<u32>,
    pub window: Window,
    /// Objects whose pages are shown. The last one counts most.
    pub wanted: Vec<u32>,
    /// The middle of the view.
    pub middle: At,
}

impl Window {
    pub const ALL: [Window; 3] = [Window::Normal, Window::Wide, Window::Narrow];

    /// Width and height.
    fn sides(self) -> [u16; 2] {
        match self {
            Window::Normal => [16, 9],
            Window::Wide => [21, 9],
            Window::Narrow => [3, 4],
        }
    }

    pub fn name(self) -> String {
        let [width, height] = self.sides();
        format!("{width} : {height}")
    }

    pub fn next(self) -> Window {
        let place = Window::ALL.iter().position(|window| *window == self).unwrap_or(0);
        Window::ALL[(place + 1) % Window::ALL.len()]
    }

    /// As in [`Pad::with_window`].
    pub(super) fn shape(self) -> u16 {
        let [width, height] = self.sides();
        if self == Window::Normal { 0 } else { Pad::WINDOW_UNIT * width / height }
    }
}

impl Stage {
    pub fn has_overlay(&self) -> bool {
        self.world.overlay.iter().next().is_some()
    }

    pub fn is_overlay(&self, id: u32) -> bool {
        self.entity(id).is_some_and(|entity| self.world.overlay.has(entity))
    }

    pub fn is_stack(&self, id: u32) -> bool {
        self.entity(id).is_some_and(|entity| self.world.stack.has(entity))
    }

    /// The space that an object takes up. That of an overlay is the whole screen.
    pub fn space_of(&self, id: u32) -> Bounds {
        let screen = self.screen().filter(|_| self.is_overlay(id));
        screen.unwrap_or_else(|| self.bounds(id))
    }

    /// The space that the whole scene takes up. What is in an overlay is left out, because
    /// nobody sees more of it than the screen shows.
    pub fn whole_space(&self) -> Vec<Bounds> {
        let is_in_overlay = |id: EntityId| {
            self.world.objects.parents(id).any(|around| self.world.overlay.has(around))
        };
        let shown = self.ids.iter().filter(|(_, entity)| !is_in_overlay(**entity));
        shown.map(|(id, _)| self.space_of(*id)).collect()
    }

    /// Whether new parts of an interface go into it: a stack, a page or an overlay.
    pub fn holds_parts(&self, id: u32) -> bool {
        let is_page = || {
            let entity = self.entity(id)?;
            let parent = self.world.objects.get(entity)?.parent?;
            Some(self.world.pages.has(parent))
        };
        self.is_stack(id) || self.is_overlay(id) || is_page() == Some(true)
    }

    /// The page that is shown now, if an object holds pages. Whoever selects tabs means what
    /// is on them.
    pub fn page_in(&self, id: u32) -> Option<u32> {
        let entity = self.entity(id)?;
        let items = self.world.stack.get(entity).map(|stack| stack.items.as_slice());
        let mut near = std::iter::once(&entity).chain(items.unwrap_or_default());
        let shown = near.find_map(|id| self.world.pages.get(*id))?.shown?;
        self.world.objects.get(shown)?.scene_id
    }

    /// A point in the world, as measured inside of an object.
    pub fn inside(&self, id: u32, at: At) -> At {
        point(self.place(id).inner_point(to_vec(at)))
    }

    /// The position after everything that is in a stack. It has to be after what the scene
    /// says about the others, and not after where they are shown.
    pub fn end_of(&self, document: &Document, id: u32) -> Option<At> {
        let columns = self.world.stack.get(self.entity(id)?)?.columns;
        let objects = document.scene().objects.iter().filter(|object| object.parent == Some(id));
        let position = |object: &SceneObject| -> Option<At> {
            let (x, y) = object.part("place")?.field("position")?.split_once(' ')?;
            Some([x.parse().ok()?, y.parse().ok()?])
        };
        let places = objects.map(|object| position(object).unwrap_or_default());
        let end = if columns <= 0 {
            [places.map(|[x, _]| x + FAR).reduce(f64::max).unwrap_or_default(), 0.0]
        } else {
            [0.0, places.map(|[_, y]| y - FAR).reduce(f64::min).unwrap_or_default()]
        };
        Some(end)
    }

    /// What the player sees of the scene, if something in it is made for the screen.
    pub fn screen(&self) -> Option<Bounds> {
        let half = point(self.world.keys.window_half());
        let height = f64::from(self.scenery.height) / 2.0;
        let half = half.map(|side| side * height);
        self.has_overlay().then_some(Bounds {
            center: self.scenery.in_world(self.scenery.center),
            angle: 0.0,
            half,
        })
    }

    /// What the player should be able to choose, but does not see all of. What is scrolled
    /// away or on another page does not count.
    pub fn beyond_the_screen(&self) -> Vec<u32> {
        // Something that is chosen gets larger, and may touch the edge.
        const LITTLE: f64 = 0.01;
        let Some(screen) = self.screen() else { return Vec::new() };
        let World { button, slider, picker, entry, .. } = &self.world;
        let can_be_chosen =
            |id| button.has(id) || slider.has(id) || picker.has(id) || entry.has(id);
        let is_beyond = |id: &u32| {
            let corners = self.bounds(*id).corners();
            let is_out = |at: At, axis: usize| {
                (at[axis] - screen.center[axis]).abs() > screen.half[axis] * (1.0 + LITTLE)
            };
            corners.into_iter().any(|at| is_out(at, 0) || is_out(at, 1))
        };
        let chosen = self.ids.iter().filter(|(_, entity)| can_be_chosen(**entity));
        let chosen = chosen.map(|(id, _)| *id).filter(|id| !self.unseen.contains(id));
        let mut beyond: Vec<u32> = chosen.filter(is_beyond).collect();
        beyond.sort_unstable();
        beyond
    }

    /// Whether one of these is on another page, or scrolled out of sight.
    pub fn is_out_of_sight(&self, ids: &[u32]) -> bool {
        ids.iter().any(|id| self.unseen.contains(id))
    }

    /// What to show when the stage is built again: the same pages as now, but those of the
    /// selection first.
    pub fn wanted_with(&self, selection: &[u32]) -> Vec<u32> {
        // A few are enough to remember the page of every menu in a scene.
        const MOST: usize = 20;
        let kept = self.wanted.iter().filter(|id| !selection.contains(id));
        let mut wanted: Vec<u32> = kept.chain(selection).copied().collect();
        wanted.drain(..wanted.len().saturating_sub(MOST));
        wanted
    }

    pub(super) fn around_stack(&self, entity: EntityId, stack: &Stack) -> Bounds {
        let place = self.world.objects.place(&self.world.place, entity);
        let (seen, scale) = (point(stack.seen), point(place.scale));
        Bounds {
            center: point(place.point(stack.middle)),
            angle: radians(place.angle),
            half: [0, 1].map(|axis| (seen[axis] * scale[axis]).abs() / 2.0),
        }
    }

    /// The stack that puts an object in its place.
    fn stack_around(&self, id: u32) -> Option<EntityId> {
        let entity = self.entity(id)?;
        let parent = self.world.objects.get(entity)?.parent?;
        let is_item = self.world.stack.get(parent)?.items.contains(&entity);
        is_item.then_some(parent)
    }

    /// What else decides where an object is, in words. Nothing if its position does.
    pub fn placed_by(&self, id: u32) -> Option<String> {
        let entity = self.entity(id)?;
        let world = &self.world;
        if let Some(stack) = self.stack_around(id) {
            let name = world.objects.name(stack);
            return Some(format!(
                "{name} is a stack and puts this in its place. The position only says which \
                 one comes first."
            ));
        }
        if world.overlay.has(entity) {
            return Some("An overlay is always in front of the camera.".to_owned());
        }
        let is_pinned = world.pin.has(entity) && world.objects.get(entity)?.parent.is_some();
        is_pinned.then(|| "The pin below says where this is.".to_owned())
    }

    /// Puts objects at places in the world. What is in a stack changes its place in the
    /// order, and what is pinned stays pinned, `step` by step.
    pub fn move_all(
        &self,
        document: &Document,
        goals: &[(u32, At)],
        step: Option<f64>,
    ) -> Vec<Change> {
        let mut changes = Vec::new();
        let mut stacks: Vec<EntityId> = Vec::new();
        for (id, goal) in goals {
            if self.is_overlay(*id) {
                continue;
            }
            match self.stack_around(*id) {
                Some(stack) if stacks.contains(&stack) => {}
                Some(stack) => stacks.push(stack),
                None => {
                    let pinned = self.move_pinned(document, *id, *goal, None, step);
                    changes.push(pinned.unwrap_or_else(|| self.move_to(document, *id, *goal)));
                }
            }
        }
        changes.extend(stacks.into_iter().flat_map(|stack| self.put_in_order(stack, goals)));
        changes
    }

    /// The same for something that gets half of a new size.
    pub(super) fn move_resized(
        &self,
        document: &Document,
        id: u32,
        goal: At,
        half: At,
    ) -> Vec<Change> {
        if self.stack_around(id).is_some() || self.is_overlay(id) {
            return Vec::new();
        }
        let has_size = matches!(self.sized(id), Sized::Shape | Sized::Sprite);
        let pinned = self.move_pinned(document, id, goal, has_size.then_some(half), None);
        vec![pinned.unwrap_or_else(|| self.move_to(document, id, goal))]
    }

    /// How far something is away from the edge that it is pinned to.
    fn move_pinned(
        &self,
        document: &Document,
        id: u32,
        goal: At,
        half: Option<At>,
        step: Option<f64>,
    ) -> Option<Change> {
        let entity = self.entity(id)?;
        let pin = self.world.pin.get(entity)?;
        let outer = self.outer(Some(document.parent(id)?));
        let scale = point(outer.scale).map(|scale| scale.abs().max(0.001));
        let before = point(self.world.place.get(entity)?.position);
        let after = point(outer.inner_point(to_vec(goal)));
        let old_half = self.bounds(id).half;
        let half = half.unwrap_or(old_half);
        let (way, away) = (pin.to.way().map(number), point(pin.away));
        let away = [0, 1].map(|axis| {
            let moved = after[axis] - before[axis];
            let grown = (half[axis] - old_half[axis]) / scale[axis];
            let new = match way[axis] {
                0.0 => away[axis] + moved,
                way => away[axis] - way * moved - grown,
            };
            step.map_or(new, |step| snap(new, step / scale[axis]))
        });
        Some(set(id, "pin", "away", vector(away)))
    }

    /// Changes the order of a stack, so that the objects come where they were dragged to.
    fn put_in_order(&self, stack: EntityId, goals: &[(u32, At)]) -> Vec<Change> {
        let columns = self.world.stack[stack].columns;
        let items = &self.world.stack[stack].items;
        let place =
            |item: EntityId| point(self.world.objects.place(&self.world.place, item).position);
        let goal_of = |item: &EntityId| {
            let id = placed(&self.world.objects, *item);
            goals.iter().find(|(moved, _)| Some(*moved) == id).map(|(_, goal)| *goal)
        };
        let mut order: Vec<EntityId> =
            items.iter().copied().filter(|item| goal_of(item).is_none()).collect();
        for (item, goal) in items.iter().filter_map(|item| Some((*item, goal_of(item)?))) {
            let slot = if columns > 1 {
                let far = |at: At| (at[0] - goal[0]).hypot(at[1] - goal[1]);
                let slots = (0..items.len()).map(|slot| (slot, far(place(items[slot]))));
                slots.min_by(|one, other| one.1.total_cmp(&other.1)).map_or(0, |(slot, _)| slot)
            } else {
                // It passes others once it is beyond their middle. Then it stays there when
                // they make room, also if they are larger.
                let is_before = |other: &&EntityId| match columns {
                    1 => place(**other)[1] > goal[1],
                    _ => place(**other)[0] < goal[0],
                };
                order.iter().filter(is_before).count()
            };
            order.insert(slot.min(order.len()), item);
        }
        if order == *items { Vec::new() } else { self.write_order(stack, &order) }
    }

    /// Puts objects into a stack, before one that is in it or at its end.
    pub(super) fn put_into_stack(
        &self,
        stack: EntityId,
        ids: &[u32],
        before: Option<u32>,
    ) -> Vec<Change> {
        let moved: Vec<EntityId> = ids.iter().filter_map(|id| self.entity(*id)).collect();
        let mut order = self.world.stack[stack].items.clone();
        order.retain(|item| !moved.contains(item));
        let before = before.and_then(|id| self.entity(id));
        let slot = order.iter().position(|item| Some(*item) == before).unwrap_or(order.len());
        order.splice(slot..slot, moved);
        self.write_order(stack, &order)
    }

    /// Gives everything in a stack a position that puts it into this order.
    fn write_order(&self, stack: EntityId, order: &[EntityId]) -> Vec<Change> {
        let Stack { items, columns, .. } = &self.world.stack[stack];
        let position = |item: &EntityId| Some(point(self.world.place.get(*item)?.position));
        let mut slots: Vec<At> = items.iter().filter_map(position).collect();
        while slots.len() < order.len() {
            let [x, y] = slots.last().copied().unwrap_or_default();
            slots.push(if *columns <= 0 { [x + FAR, y] } else { [x, y - FAR] });
        }
        let own = |item: EntityId| self.world.objects.get(item)?.scene_id;
        let moved = order.iter().zip(slots).filter_map(|(item, slot)| Some((own(*item)?, slot)));
        moved.map(|(id, slot)| set(id, "place", "position", vector(slot))).collect()
    }

    /// Where something in a stack goes with an arrow key: just past the next one.
    pub fn past_next(&self, id: u32, way: At) -> Option<At> {
        let stack = &self.world.stack[self.stack_around(id)?];
        let place =
            |item: &EntityId| point(self.world.objects.place(&self.world.place, *item).position);
        let from = self.position(id);
        let along = |at: At| (at[0] - from[0]) * way[0] + (at[1] - from[1]) * way[1];
        let aside = |at: At| (at[0] - from[0]) * way[1] - (at[1] - from[1]) * way[0];
        let ahead = stack.items.iter().map(place).filter(|at| along(*at) > 0.01);
        let far = |at: &At| along(*at) + 2.0 * aside(*at).abs();
        let next = ahead.min_by(|one, other| far(one).total_cmp(&far(other)));
        let goal = next.map_or(from, |at| [at[0] + way[0] * 0.01, at[1] + way[1] * 0.01]);
        Some(goal)
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::Scene;

    use super::*;
    use crate::ready::Ready;
    use crate::trial::Bench;
    use crate::workspace::Workspace;

    /// What a drag of these objects changes in the scene.
    fn drag(workspace: &mut Workspace, goals: &[(u32, At)], step: Option<f64>) {
        let changes = workspace.stage.move_all(&workspace.document, goals, step);
        workspace.document.apply("Move", changes);
        workspace.update_stage();
    }

    fn open(name: &str, objects: &str) -> Bench {
        let mut bench = Bench::empty(name, "Interface");
        let scene = Scene::parse(&format!("lindworm-scene 1\n{objects}")).unwrap();
        let objects = scene.objects.into_iter().enumerate().collect();
        bench.workspace.document.apply("Add", [Change::Insert(objects)]);
        bench.workspace.update_stage();
        bench
    }

    #[test]
    fn what_is_pinned_stays_pinned_when_it_is_dragged() {
        let mut bench = open(
            "stage-pin",
            "
object 00000001 Hud
  place
  overlay
    height 10

object 00000002 Heart
  in 00000001
  place
  shape
    size 2 2
  pin
    away 0.5 0.5
    to TopRight
",
        );
        let workspace = &mut bench.workspace;
        let screen = workspace.stage.screen().unwrap();
        let height = screen.half[1];
        let [x, y] = workspace.stage.position(2);
        // The overlay is as high as 10 of its units.
        let unit = height / 5.0;
        drag(workspace, &[(2, [x - 2.0 * unit, y - unit])], None);
        let away = |workspace: &Workspace| {
            let heart = workspace.document.scene().get(2).unwrap();
            heart.part("pin").unwrap().field("away").unwrap().to_owned()
        };
        assert_eq!(away(workspace), "2.5 1.5");
        let moved = workspace.stage.position(2);
        assert!((moved[0] - x + 2.0 * unit).abs() < 0.01, "it is where it was dragged to");
        drag(workspace, &[(2, [x + 0.45 * unit, y])], Some(unit));
        assert_eq!(away(workspace), "0 1", "it stops at the edge");

        // In another window, it is at another place, but as far away from the edge.
        let gap = |workspace: &Workspace| {
            let half = workspace.stage.screen().unwrap().half[0];
            half - workspace.stage.position(2)[0]
        };
        let before = gap(workspace);
        workspace.change_window();
        assert!(workspace.stage.screen().unwrap().half[0] > screen.half[0] + 1.0);
        assert!((gap(workspace) - before).abs() < 0.01);
        assert_eq!(workspace.stage.placed_by(1).map(|note| note.len() > 5), Some(true));
    }

    #[test]
    fn the_whole_scene_is_no_larger_than_the_screen_and_what_is_beside_it() {
        let menu = "
object 00000001 Menu
  place
  overlay

object 00000002 Backdrop
  in 00000001
  place
  shape
    size 80 80
";
        let bench = open("stage-whole", menu);
        let stage = &bench.workspace.stage;
        assert_eq!(stage.whole_space(), [stage.screen().unwrap()]);

        let tower = "
object 00000003 Tower
  place
  shape
    size 1 90
";
        let bench = open("stage-tower", &format!("{menu}{tower}"));
        let spaces = bench.workspace.stage.whole_space();
        assert!(spaces.len() == 2 && spaces.iter().any(|space| space.half[1] == 45.0));
    }

    #[test]
    fn dragging_in_a_stack_changes_the_order() {
        let mut bench = Bench::empty("stage-stack", "Interface");
        let workspace = &mut bench.workspace;
        workspace.add_ready(Ready::List);
        let list = workspace.selection[0];
        let all = [Ready::Button, Ready::Panel, Ready::Slider].map(|ready| {
            workspace.select(Some(list));
            workspace.update_stage();
            workspace.add_ready(ready);
            workspace.selection[0]
        });
        let [button, panel, slider] = all;
        workspace.update_stage();
        let order = |workspace: &Workspace| {
            let mut order = all.to_vec();
            let height = |id: &u32| -workspace.stage.position(*id)[1];
            order.sort_by(|one, other| height(one).total_cmp(&height(other)));
            order
        };
        assert_eq!(order(workspace), [button, panel, slider]);
        let start = workspace.stage.position(button);
        drag(workspace, &[(button, [start[0], start[1] - 0.1])], None);
        assert_eq!(order(workspace), [button, panel, slider], "not far enough");

        // The panel is larger than the button and makes room. Nothing jumps back.
        let below = workspace.stage.position(panel)[1] - 0.05;
        for _ in 0..3 {
            drag(workspace, &[(button, [3.0, below])], None);
            assert_eq!(order(workspace), [panel, button, slider]);
        }
        let goal = workspace.stage.past_next(button, [0.0, 1.0]).unwrap();
        drag(workspace, &[(button, goal)], None);
        assert_eq!(order(workspace), [button, panel, slider], "an arrow key goes one further");
        let goal = workspace.stage.past_next(button, [0.0, 1.0]).unwrap();
        drag(workspace, &[(button, goal)], None);
        assert_eq!(order(workspace), [button, panel, slider], "it is the first already");
    }

    #[test]
    fn moving_in_the_list_of_objects_changes_the_order_of_a_stack() {
        let button = |id: u32, parent: u32, y: i32| {
            format!(
                "\nobject {id:08x} Button {id}\n  in {parent:08x}\n  place\n    position 0 {y}\n  \
                 shape\n    size 6 1\n  button\n"
            )
        };
        let menu = "
object 00000001 Menu
  place
  overlay

object 00000002 List
  in 00000001
  place
  stack
";
        let buttons = [(3, 2, 0), (4, 2, -5), (5, 2, -10), (6, 1, 0)];
        let buttons = buttons.map(|(id, parent, y)| button(id, parent, y)).concat();
        let mut bench = open("stage-tree", &format!("{menu}{buttons}"));
        let workspace = &mut bench.workspace;
        let mut put = |ids: &[u32], before: Option<u32>| {
            let changes = workspace.stage.put_into(&workspace.document, ids, Some(2), before);
            workspace.document.apply("Move", changes);
            workspace.update_stage();
            let document = &workspace.document;
            let listed: Vec<u32> = document.children(Some(2)).map(|object| object.id).collect();
            let mut seen = listed.clone();
            let height = |id: &u32| -workspace.stage.position(*id)[1];
            seen.sort_by(|one, other| height(one).total_cmp(&height(other)));
            assert_eq!(seen, listed);
            seen
        };
        assert_eq!(put(&[5], Some(3)), [5, 3, 4]);
        assert_eq!(put(&[5, 3], None), [4, 5, 3]);
        assert_eq!(put(&[6], Some(5)), [4, 6, 5, 3], "from somewhere else");
        assert_eq!(put(&[4], None), [6, 5, 3, 4]);
    }

    #[test]
    fn tabs_take_space_in_a_list() {
        let mut bench = Bench::empty("stage-tabs", "Interface");
        let workspace = &mut bench.workspace;
        workspace.add_ready(Ready::Panel);
        let panel = workspace.selection[0];
        let mut add_to = |around: Option<u32>, ready: Ready| {
            workspace.select(around);
            workspace.update_stage();
            workspace.add_ready(ready);
            workspace.update_stage();
            let id = workspace.selection[0];
            (id, workspace.stage.space_of(id), workspace.stage.space_of(panel))
        };
        let (above, ..) = add_to(Some(panel), Ready::Button);
        let (tabs, ..) = add_to(Some(panel), Ready::Tabs);
        let (below, _, before) = add_to(Some(panel), Ready::Button);
        let (inside, _, after) = add_to(Some(tabs), Ready::Button);
        assert!(after.half[1] > before.half[1] + 0.2, "the panel grows with the page");
        let find = |name: &str| {
            let objects = &workspace.document.scene().objects;
            objects.iter().find(|object| object.name == name).unwrap().id
        };
        assert_eq!(workspace.document.parent(inside), Some(find("First page")));
        let first_tab = find("First button");
        let bounds = [above, first_tab, inside, below].map(|id| workspace.stage.bounds(id));
        for (upper, lower) in bounds.iter().zip(&bounds[1..]) {
            let gap = upper.center[1] - upper.half[1] - lower.center[1] - lower.half[1];
            assert!(gap > 0.0, "nothing lies over something else: {bounds:?}");
        }
        let bottom = |bounds: &Bounds| bounds.center[1] - bounds.half[1];
        assert!(bottom(&bounds[3]) > bottom(&after), "all of it is in the panel");
    }

    #[test]
    fn a_page_is_shown_when_something_on_it_is_selected() {
        let mut bench = Bench::empty("stage-pages", "Interface");
        let workspace = &mut bench.workspace;
        workspace.add_ready(Ready::Tabs);
        workspace.update_stage();
        let page = |workspace: &Workspace, name: &str| {
            let objects = &workspace.document.scene().objects;
            objects.iter().find(|object| object.name == name).unwrap().id
        };
        let [first, second] = ["First page", "Second page"].map(|name| page(workspace, name));
        let mut add_to = |id| {
            workspace.select(Some(id));
            workspace.update_stage();
            workspace.add_ready(Ready::Button);
            workspace.update_stage();
            workspace.selection[0]
        };
        let [one, two] = [add_to(first), add_to(second)];
        let hidden = |workspace: &Workspace| [one, two].map(|id| workspace.stage.is_hidden(id));
        assert_eq!(hidden(workspace), [true, false]);
        workspace.select(None);
        workspace.document.apply("Rename", [Change::Rename { object: one, name: "One".into() }]);
        workspace.update_stage();
        assert_eq!(hidden(workspace), [true, false], "it stays open");
        workspace.select(Some(one));
        workspace.update_stage();
        assert_eq!(hidden(workspace), [false, true]);
    }
}
