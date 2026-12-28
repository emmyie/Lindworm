//! Which object of the scene is at a place.

use std::collections::{HashMap, HashSet};

use lindworm_link::{Drawn, DrawnLook, Scenery};
use lindworm_world::SceneObject;

use super::paint;
use crate::outline::At;
use crate::stage::{Bounds, Sized};
use crate::workspace::Workspace;

/// How far away a click still counts, in points.
pub const REACH: f64 = 7.0;
/// Whatever is larger on the screen is a background, and leaves the mouse to marks.
const BACKGROUND: f64 = 160.0;
/// How far from the line of a camera's frame a click still takes it, in points.
const FRAME_REACH: f64 = 5.0;
/// Smaller objects are clicked as if they were this large, in points.
const SMALLEST_HIT: f64 = 12.0;

/// One of the things that a point of the scene is on.
struct Hit {
    object: u32,
    is_background: bool,
}

/// Whether the mouse can do anything with it in the scene.
pub fn is_in_reach(workspace: &Workspace, id: u32) -> bool {
    !workspace.stage.is_hidden(id) && !workspace.is_locked(id)
}

/// A box of an object, made large enough to see and to click however small it is.
pub fn large_enough(workspace: &Workspace, bounds: Bounds) -> Bounds {
    let least = SMALLEST_HIT / 2.0 / workspace.view.scene.zoom();
    Bounds { half: bounds.half.map(|half| half.max(least)), ..bounds }
}

/// What a click at a point selects: whatever is on top there.
pub fn object_at(workspace: &Workspace, at: At) -> Option<u32> {
    objects_at(workspace, at).first().copied()
}

/// All objects at a point, the topmost first.
pub fn objects_at(workspace: &Workspace, at: At) -> Vec<u32> {
    let hits = all_hits(workspace, at);
    hits.iter().map(|hit| hit.object).collect()
}

/// What a selection box takes: all objects that are inside of it as a whole. Those
/// without a place are nowhere in the scene, and a camera is only a frame around others.
pub fn objects_inside(workspace: &Workspace, area: Bounds) -> Vec<u32> {
    let stage = &workspace.stage;
    let is_inside = |id: &u32| {
        !is_frame(stage.sized(*id))
            && is_in_reach(workspace, *id)
            && stage.bounds(*id).corners().iter().all(|at| area.contains(*at, 0.0))
    };
    objects_with(workspace, "place").filter(is_inside).collect()
}

/// What the menu of the scene names: all objects at a point, and before them what a
/// drag there would move, if it is not one of them, such as a selected camera.
pub fn named_at(workspace: &Workspace, at: At) -> Vec<u32> {
    let mut found = objects_at(workspace, at);
    if let Some(grabbed) = grabbed_at(workspace, at).filter(|id| !found.contains(id)) {
        found.insert(0, grabbed);
    }
    found
}

/// What dragging at a point moves. A selected object goes first, so that it can be
/// moved even below others. A selected background does not go before what lies on
/// it, and a selected camera, which is taken from anywhere inside of its frame, not
/// before anything small.
pub fn grabbed_at(workspace: &Workspace, at: At) -> Option<u32> {
    let hits = all_hits(workspace, at);
    let selected: HashSet<u32> = workspace.selection.iter().copied().collect();
    let is_selected = |id: &u32| selected.contains(id);
    // A selected mark or frame, or a small selected object, is what was pointed at.
    let pointed = hits.iter().find(|hit| !hit.is_background && is_selected(&hit.object));
    if let Some(hit) = pointed {
        return Some(hit.object);
    }
    let covers = |id: &u32| match workspace.stage.sized(*id) {
        // It is taken by its mark only, because it has nothing to show.
        Sized::Nothing => false,
        // Not by its empty cells.
        Sized::Tiles => hits.iter().any(|hit| hit.object == *id),
        _ => {
            let bounds = workspace.stage.bounds(*id);
            let is_floor = is_background(workspace, bounds.half);
            is_in_reach(workspace, *id)
                && large_enough(workspace, bounds).contains(at, 0.0)
                // Not by the empty places around a large form.
                && (!is_floor || workspace.stage.is_on(*id, at))
        }
    };
    let Some(selected) = workspace.selection.iter().copied().find(covers) else {
        return hits.first().map(|hit| hit.object);
    };
    let sized = workspace.stage.sized(selected);
    let is_camera = is_frame(sized);
    let is_floor =
        sized == Sized::Tiles || is_background(workspace, workspace.stage.bounds(selected).half);
    let top = hits.first().filter(|hit| {
        let lies_on_it = || is_floor && !workspace.document.is_inside(hit.object, selected);
        !hit.is_background && (is_camera || lies_on_it())
    });
    Some(top.map_or(selected, |hit| hit.object))
}

/// Whether a drag on an object draws a selection box instead of moving it: it is a map
/// or large on the screen, and not selected. A level is mostly floor, and there has to
/// be somewhere to start a box. A click still selects the object.
pub fn starts_box(workspace: &Workspace, id: u32) -> bool {
    // A mark or a frame is all that is seen of some objects, and moves them.
    let is_floor = workspace.stage.sized(id) == Sized::Tiles
        || !has_mark(workspace, id) && is_background(workspace, workspace.stage.bounds(id).half);
    is_floor && !workspace.selection.contains(&id)
}

fn is_background(workspace: &Workspace, half: At) -> bool {
    half[0].min(half[1]) * 2.0 * workspace.view.scene.zoom() >= BACKGROUND
}

fn all_hits(workspace: &Workspace, at: At) -> Vec<Hit> {
    let scenery = &workspace.stage.scenery;
    let items = scenery.items.iter().rev();
    let items = items.map(|item| (item, paint::bounds(scenery, item)));
    hits(workspace, items, &marks(workspace), &frames_at(workspace, at), at).collect()
}

/// How far a mark reaches in the scene.
fn reach_of_marks(workspace: &Workspace) -> f64 {
    REACH * 1.5 / workspace.view.scene.zoom()
}

/// Small things that are drawn, then marks, then frames of cameras, then
/// backgrounds, which maps always are, and last what repeats without end. Locked objects are
/// left out. `items` come from the front to the back. The marks are only looked through as far
/// as the hits are taken, because many of them can be at one place.
fn hits<'a, 'w, I: Iterator<Item = (&'a Drawn, Bounds)>>(
    workspace: &'w Workspace,
    items: I,
    marks: &'w [Mark],
    frames: &'w [u32],
    at: At,
) -> impl Iterator<Item = Hit> + use<'a, 'w, I> {
    let (stage, scenery) = (&workspace.stage, &workspace.stage.scenery);
    let zoom = workspace.view.scene.zoom();
    let reach = reach_of_marks(workspace);
    let is_near = move |(_, [x, y]): &&Mark| (x - at[0]).hypot(y - at[1]) < reach;
    // Next to a mark, small things are not made larger, so that it stays in reach.
    let by_mark = marks.iter().any(|mark| is_near(&mark));
    let mut drawn = Vec::new();
    let mut backgrounds = Vec::new();
    let mut everywhere = Vec::new();
    for (item, bounds) in items {
        let is_map = matches!(item.look, DrawnLook::Tiles(..));
        let is_form = matches!(&item.look, DrawnLook::Shape { corners, .. } if !corners.is_empty());
        let is_large = bounds.half.iter().all(|half| *half * zoom >= SMALLEST_HIT);
        let is_hit = if matches!(item.look, DrawnLook::Ribbon { .. }) {
            // Even a long one is thin.
            paint::is_at(scenery, item, at, SMALLEST_HIT / 2.0 / zoom)
        } else if by_mark || is_map || is_form && is_large {
            paint::is_at(scenery, item, at, 0.0)
        } else {
            large_enough(workspace, bounds).contains(at, 0.0)
        };
        let is_hit = is_hit && !is_cut_off(scenery, item, at);
        let Some(id) = stage.object(item.object).filter(|_| is_hit) else { continue };
        // What is behind a background cannot be seen there.
        let is_ribbon = matches!(item.look, DrawnLook::Ribbon { .. });
        let is_large = !is_ribbon && is_background(workspace, bounds.half);
        if paint::is_everywhere(item) {
            everywhere.push(id);
        } else if backgrounds.is_empty() && !is_map && !is_large {
            drawn.push(id);
        } else {
            backgrounds.push(id);
        }
    }
    let marked = marks.iter().filter(is_near).map(|(id, _)| *id);
    let pointed = drawn.into_iter().chain(marked).chain(frames.iter().copied());
    let front = pointed.map(|object| Hit { object, is_background: false });
    let back = backgrounds.into_iter().chain(everywhere);
    let back = back.map(|object| Hit { object, is_background: true });
    let mut known = HashSet::new();
    let all = front.chain(back);
    all.filter(move |hit| known.insert(hit.object) && !workspace.is_locked(hit.object))
}

/// Whether a list that scrolls does not show the item at this point.
fn is_cut_off(scenery: &Scenery, item: &Drawn, at: At) -> bool {
    let [x, y] = scenery.seen_from_origin(at);
    item.area.is_some_and(|[left, bottom, right, top]| {
        !(left..=right).contains(&x) || !(bottom..=top).contains(&y)
    })
}

/// The cameras and areas of sound whose frame goes through a point, the closest first.
/// Inside of its frame, a camera leaves the mouse to what it shows.
fn frames_at(workspace: &Workspace, at: At) -> Vec<u32> {
    let reach = FRAME_REACH / workspace.view.scene.zoom();
    let areas =
        areas(workspace).iter().filter(|id| workspace.stage.sized(**id) == Sized::Acoustics);
    let frames = cameras(workspace).iter().chain(areas).copied();
    let shown = frames.filter(|id| !workspace.stage.is_hidden(*id));
    let mut found: Vec<(u32, f64)> = shown
        .map(|id| (id, to_edge(workspace.stage.bounds(id), at)))
        .filter(|(_, distance)| *distance <= reach)
        .collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    found.into_iter().map(|(id, _)| id).collect()
}

/// How far a point is from the edge of a box, from inside or outside.
fn to_edge(bounds: Bounds, at: At) -> f64 {
    let inner = bounds.inner(at);
    let [x, y] = [0, 1].map(|axis| inner[axis].abs() - bounds.half[axis]);
    if x > 0.0 || y > 0.0 { x.max(0.0).hypot(y.max(0.0)) } else { -x.max(y) }
}

/// An object that would be invisible without a mark, and where that mark is.
pub type Mark = (u32, At);

/// Finding the marks takes a while in a large scene, so that they are found once
/// for all the places that are asked about.
pub fn marks(workspace: &Workspace) -> Vec<Mark> {
    let marked = marked_objects(workspace).iter().copied();
    marked.map(|id| (id, mark_place(workspace, id))).collect()
}

/// The scene cut into squares. What is on top of each of many marks is found by looking
/// only at what is in the same square.
pub struct Squares<'a> {
    workspace: &'a Workspace,
    items: Vec<(&'a Drawn, Bounds)>,
    side: f64,
    squares: HashMap<[i64; 2], Square>,
    /// What is in many squares, such as a floor. These are places in `items`.
    large: Vec<usize>,
}

#[derive(Default)]
struct Square {
    marks: Vec<Mark>,
    /// Places in `items`.
    items: Vec<usize>,
}

impl<'a> Squares<'a> {
    pub fn new(workspace: &'a Workspace, marks: &[Mark]) -> Squares<'a> {
        const MANY: i64 = 16;
        let reach = reach_of_marks(workspace);
        let scenery = &workspace.stage.scenery;
        let items = scenery.items.iter().rev();
        let items = items.map(|item| (item, paint::bounds(scenery, item))).collect();
        let side = reach * 4.0;
        let mut cut =
            Squares { workspace, items, side, squares: HashMap::new(), large: Vec::new() };
        for mark in marks {
            let around = [-reach, reach].map(|way| mark.1.map(|at| at + way));
            for square in cut.squares_of(around) {
                cut.squares.entry(square).or_default().marks.push(*mark);
            }
        }
        for place in 0..cut.items.len() {
            let corners = cut.items[place].1.corners();
            let end = |pick: fn(f64, f64) -> f64| {
                [0, 1].map(|axis| corners.iter().map(|at| at[axis]).reduce(pick).unwrap_or(0.0))
            };
            let around = [end(f64::min), end(f64::max)];
            let [low, high] = around.map(|at| cut.square_at(at));
            let count = |axis: usize| high[axis] - low[axis] + 1;
            if count(0) * count(1) > MANY {
                cut.large.push(place);
                continue;
            }
            for square in cut.squares_of(around) {
                // Nobody asks about a square without marks.
                if let Some(square) = cut.squares.get_mut(&square) {
                    square.items.push(place);
                }
            }
        }
        cut
    }

    fn square_at(&self, at: At) -> [i64; 2] {
        at.map(|at| (at / self.side).floor() as i64)
    }

    fn squares_of(&self, around: [At; 2]) -> impl Iterator<Item = [i64; 2]> + use<> {
        let [low, high] = around.map(|at| self.square_at(at));
        (low[1]..=high[1]).flat_map(move |y| (low[0]..=high[0]).map(move |x| [x, y]))
    }

    /// What is on top at the place of a mark. Frames of cameras never cover one, and
    /// looking for them for every mark would take long.
    pub fn top_at(&self, at: At) -> Option<u32> {
        let square = self.squares.get(&self.square_at(at))?;
        let mut places: Vec<usize> = square.items.iter().chain(&self.large).copied().collect();
        places.sort_unstable();
        let items = places.into_iter().map(|place| self.items[place]);
        hits(self.workspace, items, &square.marks, &[], at).next().map(|hit| hit.object)
    }
}

/// Where the mark of an object is. A camera has it at the corner of its frame,
/// because its center is often where the player is. An overlay has it below the corner of
/// the screen, and a stack next to its corner, because its middle is full.
fn mark_place(workspace: &Workspace, id: u32) -> At {
    let stage = &workspace.stage;
    let bounds = stage.bounds(id);
    let point = 1.0 / workspace.view.scene.zoom();
    if let Some(screen) = stage.screen().filter(|_| stage.is_overlay(id)) {
        let [x, y] = screen.corners()[3];
        return [x + 10.0 * point, y - 16.0 * point];
    }
    let [x, y] = bounds.corners()[0];
    match stage.sized(id) {
        Sized::Camera | Sized::Acoustics => [x + 10.0 * point, y + 16.0 * point],
        Sized::Contents if stage.is_stack(id) => [x - 12.0 * point, y - 8.0 * point],
        _ => bounds.center,
    }
}

fn marked_objects(workspace: &Workspace) -> &[u32] {
    let find = || objects_with(workspace, "place").filter(|id| has_mark(workspace, *id)).collect();
    workspace.stage.lists.marked.get_or_init(find)
}

/// The objects with a camera, which are few, however large the scene is.
pub fn cameras(workspace: &Workspace) -> &[u32] {
    let find = || objects_with(workspace, "camera").collect();
    workspace.stage.lists.cameras.get_or_init(find)
}

/// The objects with sound effects.
pub fn areas(workspace: &Workspace) -> &[u32] {
    let find = || objects_with(workspace, "acoustics").collect();
    workspace.stage.lists.areas.get_or_init(find)
}

/// Whether something is only a frame around other things.
fn is_frame(sized: Sized) -> bool {
    matches!(sized, Sized::Camera | Sized::Acoustics)
}

/// The objects that can show more than an outline while they are selected.
pub fn decorated(workspace: &Workspace) -> &HashSet<u32> {
    let find = || {
        let components = ["sound", "camera", "drawing", "particles"];
        components.into_iter().flat_map(|name| objects_with(workspace, name)).collect()
    };
    workspace.stage.lists.decorated.get_or_init(find)
}

/// The objects with a hinge or a rail.
pub fn joints(workspace: &Workspace) -> &[u32] {
    let find = || {
        let rails = objects_with(workspace, "rail");
        let mut found: Vec<u32> = objects_with(workspace, "hinge").chain(rails).collect();
        found.sort_unstable();
        found.dedup();
        found
    };
    workspace.stage.lists.joints.get_or_init(find)
}

/// Whether an object would be invisible without a mark.
fn has_mark(workspace: &Workspace, id: u32) -> bool {
    let stage = &workspace.stage;
    let is_unseen = match stage.sized(id) {
        Sized::Nothing | Sized::Camera | Sized::Acoustics | Sized::Collider => true,
        Sized::Contents => !stage.is_drawn(id),
        _ => false,
    };
    is_unseen && !stage.is_hidden(id)
}

/// The objects that have a component, also if a copy takes it from its scene.
pub fn objects_with<'a>(
    workspace: &'a Workspace,
    component: &'a str,
) -> impl Iterator<Item = u32> + 'a {
    let has = |object: &&SceneObject| workspace.document.whole(object).part(component).is_some();
    workspace.document.scene().objects.iter().filter(has).map(|object| object.id)
}

#[cfg(test)]
mod tests {
    use lindworm_document::Change;
    use lindworm_world::Scene;

    use super::*;
    use crate::actions::part;
    use crate::trial::Bench;

    fn update(workspace: &mut Workspace) {
        workspace.select(None);
        workspace.update(std::time::Duration::ZERO, |_| lindworm_link::Inputs::default());
    }

    #[test]
    fn many_objects_at_one_place_are_picked_quickly() {
        let mut bench = Bench::empty("stacked", "Stacked");
        let workspace = &mut bench.workspace;
        let mut text = String::from("lindworm-scene 1\n");
        for number in 0..20_000 {
            text += &format!("\nobject {:08x} Spawn\n  place\n", number + 1000);
        }
        let objects = Scene::parse(&text).unwrap().objects.into_iter().enumerate().collect();
        workspace.document.apply("Add", [Change::Insert(objects)]);
        update(workspace);
        // Comparing each mark with all others, and each of those with all before it, took hours.
        let marks = marks(workspace);
        let squares = Squares::new(workspace, &marks);
        assert!(marks.iter().all(|(_, place)| squares.top_at(*place).is_some()));
        assert_eq!(objects_at(workspace, [0.0; 2]).len(), 20_000);
    }

    /// A box with its middle at a place. It is a background from 4 units on.
    fn add_box(workspace: &mut Workspace, parent: Option<u32>, at: At, size: &str) -> u32 {
        workspace.add_object("Box", parent, at, vec![part("shape", &[("size", size)])])
    }

    #[test]
    fn marks_leave_the_player_to_the_mouse() {
        let mut bench = Bench::empty("marks", "Marks");
        let workspace = &mut bench.workspace;
        let mut add = |name: &str, component: &str| {
            let id = workspace.add_object(name, None, [0.0; 2], Vec::new());
            workspace.add_component(component);
            id
        };
        let camera = add("Camera", "camera");
        let floor = add("Floor", "shape");
        let player = add("Player", "shape");
        let walls = add("Walls", "place");
        workspace.set_fields("shape", "size", vec![(floor, "32 18".to_owned())], None);
        update(workspace);

        assert_eq!(object_at(workspace, mark_place(workspace, camera)), Some(camera));
        assert_eq!(objects_at(workspace, [0.0; 2]), [player, walls, floor]);
    }

    #[test]
    fn what_a_list_has_scrolled_away_is_not_under_the_mouse() {
        let mut bench = Bench::empty("scrolled-away", "List");
        let workspace = &mut bench.workspace;
        let list = [part("stack", &[("holds", "Top"), ("shows", "2"), ("gap", "0")])];
        let list = workspace.add_object("List", None, [0.0; 2], list.into());
        let rows = [0.0, -1.0, -2.0, -3.0];
        let rows = rows.map(|y| add_box(workspace, Some(list), [0.0, y], "3 1"));
        update(workspace);
        let at = rows.map(|row| workspace.stage.bounds(row).center);
        let found = at.map(|at| object_at(workspace, at));
        assert_eq!(found, [Some(rows[0]), Some(rows[1]), None, None]);
    }

    /// Boxes, marks and floors that lie over each other, some of them locked.
    #[test]
    fn squares_do_not_change_what_covers_a_mark() {
        let mut bench = Bench::empty("squares", "Squares");
        let workspace = &mut bench.workspace;
        let mut random = lindworm_world::Rng::new(5, 0);
        let mut number = |low: i32, high: i32| {
            low as f64 + random.below((high - low) as u32 * 100) as f64 / 100.0
        };
        let mut locked = Vec::new();
        for count in 0..300 {
            let at = [number(-8, 8), number(-8, 8)];
            let id = if count % 2 == 0 {
                workspace.add_object("Spawn", None, at, Vec::new())
            } else {
                let most = if count % 25 == 0 { 9 } else { 2 };
                let size = format!("{} {}", number(0, most), number(0, most));
                let id = add_box(workspace, None, at, &size);
                workspace.set_fields("place", "angle", vec![(id, number(0, 90).to_string())], None);
                id
            };
            if count % 7 == 0 {
                locked.push(id);
            }
        }
        update(workspace);
        workspace.toggle_mark(crate::marks::Mark::Locked, &locked);
        update(workspace);
        let marks = marks(workspace);
        let squares = Squares::new(workspace, &marks);
        let mut covered = 0;
        for (id, place) in &marks {
            let scenery = &workspace.stage.scenery;
            let items = scenery.items.iter().rev();
            let items = items.map(|item| (item, paint::bounds(scenery, item)));
            let top = hits(workspace, items, &marks, &[], *place).next().map(|hit| hit.object);
            assert_eq!(squares.top_at(*place), top);
            covered += u32::from(top != Some(*id));
        }
        assert!(marks.len() > 100 && covered > 20, "{covered} of {}", marks.len());
    }

    #[test]
    fn a_selected_floor_does_not_cover_what_is_on_it() {
        let mut bench = Bench::empty("floor", "Floor");
        let workspace = &mut bench.workspace;
        let floor = add_box(workspace, None, [0.0; 2], "32 18");
        let wall = add_box(workspace, None, [5.0, 0.0], "2 2");
        let camera = workspace.add_object("Camera", None, [0.0; 2], vec![part("camera", &[])]);
        update(workspace);
        workspace.select(Some(floor));

        let mark = mark_place(workspace, camera);
        for (at, expected) in [([5.0, 0.0], wall), (mark, camera), ([-5.0, 0.0], floor)] {
            assert_eq!(object_at(workspace, at), Some(expected), "a click at {at:?}");
            assert_eq!(grabbed_at(workspace, at), Some(expected), "a drag at {at:?}");
        }
    }

    #[test]
    fn a_camera_is_taken_by_its_frame_and_not_by_what_it_shows() {
        let mut bench = Bench::empty("frame", "Frame");
        let workspace = &mut bench.workspace;
        let floor = add_box(workspace, None, [0.0; 2], "60 40");
        // 20 high, so that its upper and lower sides are at 10.
        let height = vec![part("camera", &[("height", "20")])];
        let camera = workspace.add_object("Camera", None, [0.0; 2], height);
        let player = add_box(workspace, None, [0.0, -10.0], "1 1");
        update(workspace);

        let cases = [
            ([3.0, 10.0], camera, "on the upper side"),
            ([3.0, 10.1], camera, "next to it"),
            ([3.0, 9.0], floor, "inside of it"),
            ([3.0, 11.0], floor, "outside of it"),
            ([0.0, -10.0], player, "a small object on the frame goes first"),
        ];
        for (at, expected, what) in cases {
            assert_eq!(object_at(workspace, at), Some(expected), "{what}");
        }
        // Also while the floor below is selected, so that a drag moves the camera.
        workspace.select(Some(floor));
        assert_eq!(grabbed_at(workspace, [3.0, 10.0]), Some(camera));
    }

    #[test]
    fn a_selected_camera_is_dragged_from_inside_of_its_frame() {
        let mut bench = Bench::empty("inside", "Inside");
        let workspace = &mut bench.workspace;
        let floor = add_box(workspace, None, [0.0; 2], "60 40");
        let height = vec![part("camera", &[("height", "20")])];
        let camera = workspace.add_object("Camera", None, [0.0; 2], height);
        let player = add_box(workspace, None, [0.0; 2], "1 1");
        update(workspace);
        workspace.select(Some(camera));

        let at = [3.0, 5.0];
        assert_eq!(grabbed_at(workspace, at), Some(camera), "a drag moves the camera");
        assert_eq!(object_at(workspace, at), Some(floor), "a click takes what is behind");
        assert_eq!(grabbed_at(workspace, [0.0; 2]), Some(player), "but not on a small thing");
        assert_eq!(grabbed_at(workspace, [3.0, 11.0]), Some(floor), "nor outside of the frame");
    }

    #[test]
    fn the_menu_names_what_is_under_the_mouse_and_what_a_drag_there_moves() {
        let mut bench = Bench::empty("names", "Names");
        let workspace = &mut bench.workspace;
        let floor = add_box(workspace, None, [0.0; 2], "60 40");
        let camera = workspace.add_object("Camera", None, [0.0; 2], vec![part("camera", &[])]);
        let wall = add_box(workspace, None, [5.0, 0.0], "2 2");
        update(workspace);

        assert_eq!(named_at(workspace, [5.0, 0.0]), [wall, floor]);
        workspace.select(Some(camera));
        assert_eq!(named_at(workspace, [2.0, 2.0]), [camera, floor]);
    }

    #[test]
    fn a_tiny_object_is_hit_from_a_few_points_around_it() {
        let mut bench = Bench::empty("tiny", "Tiny");
        let workspace = &mut bench.workspace;
        let floor = add_box(workspace, None, [0.0; 2], "32 18");
        // 4 points wide at the zoom of 40 points for a unit.
        let coin = add_box(workspace, None, [0.0; 2], "0.1 0.1");
        let spawn = workspace.add_object("Spawn", None, [0.3, 0.0], Vec::new());
        update(workspace);

        // 5 points to the left of its middle, and then 7.
        assert_eq!(object_at(workspace, [-0.125, 0.0]), Some(coin));
        assert_eq!(object_at(workspace, [-0.175, 0.0]), Some(floor));
        // Right next to a mark, the mark is not taken over.
        assert_eq!(object_at(workspace, [0.14, 0.0]), Some(spawn));
    }

    #[test]
    fn only_a_large_object_that_is_not_selected_starts_a_box() {
        let mut bench = Bench::empty("box-start", "Box start");
        let workspace = &mut bench.workspace;
        let floor = add_box(workspace, None, [0.0; 2], "32 18");
        let wall = add_box(workspace, None, [5.0, 0.0], "2 2");
        // Its frame is large, but it is all that there is to drag.
        let camera = workspace.add_object("Camera", None, [0.0; 2], vec![part("camera", &[])]);
        update(workspace);

        for (object, expected) in [(floor, true), (wall, false), (camera, false)] {
            assert_eq!(starts_box(workspace, object), expected, "object {object}");
        }
        workspace.select(Some(floor));
        assert!(!starts_box(workspace, floor));
    }

    #[test]
    fn a_map_lies_under_everything_and_has_holes() {
        let mut bench = Bench::empty("map", "Map");
        let workspace = &mut bench.workspace;
        // One unit is one cell. This is small on the screen, and still a background.
        let cells = "\n0 1 0 0\n0 0 0 .";
        let map = vec![part("tiles", &[("picture", "land.png"), ("cells", cells)])];
        let map = workspace.add_object("Map", None, [0.0; 2], map);
        let spawn = workspace.add_object("Spawn", None, [0.5, 0.5], Vec::new());
        update(workspace);

        assert_eq!(object_at(workspace, [0.5, 1.5]), Some(map));
        assert_eq!(object_at(workspace, [1.5, 0.5]), None, "an empty cell");
        assert_eq!(object_at(workspace, [0.5, 0.5]), Some(spawn));
        assert!(starts_box(workspace, map));
        workspace.select(Some(map));
        assert!(!starts_box(workspace, map));
        assert_eq!(grabbed_at(workspace, [0.5, 1.5]), Some(map));
        assert_eq!(grabbed_at(workspace, [0.5, 0.5]), Some(spawn), "it lies on the map");
        assert_eq!(grabbed_at(workspace, [1.5, 0.5]), None);
    }

    #[test]
    fn fog_in_front_leaves_the_mouse_to_what_is_behind() {
        let mut bench = Bench::empty("fog", "Fog");
        let workspace = &mut bench.workspace;
        let floor = add_box(workspace, None, [0.0; 2], "10 10");
        let player = add_box(workspace, None, [0.0; 2], "1 1");
        let fog = vec![
            part("shape", &[("size", "20 20"), ("order", "5")]),
            part("backdrop", &[("repeat", "20 20")]),
        ];
        let fog = workspace.add_object("Fog", None, [0.0; 2], fog);
        update(workspace);

        for (at, expected) in [([0.0; 2], player), ([4.0, 4.0], floor), ([8.0, 8.0], fog)] {
            assert_eq!(object_at(workspace, at), Some(expected), "in the scene at {at:?}");
            let item = paint::item_at(&workspace.stage.scenery, at, 0.0);
            let object = item.and_then(|item| workspace.stage.object(item.object));
            assert_eq!(object, Some(expected), "in the game at {at:?}");
        }
    }

    #[test]
    fn a_selection_box_leaves_out_what_is_nowhere() {
        let mut bench = Bench::empty("nowhere", "Nowhere");
        let workspace = &mut bench.workspace;
        let player = add_box(workspace, None, [0.0; 2], "1 1");
        let spawn = workspace.add_object("Spawn", None, [1.0, 0.0], Vec::new());
        // Such as one that only has rules.
        let waves = workspace.add_object("Waves", None, [0.0; 2], Vec::new());
        workspace.select(Some(waves));
        workspace.remove_component("place");
        update(workspace);

        let area = |half| Bounds { center: [0.0; 2], half: [half; 2], angle: 0.0 };
        assert_eq!(objects_inside(workspace, area(2.0)), [player, spawn]);
        assert_eq!(objects_inside(workspace, area(0.9)), [player]);
    }

    #[test]
    fn a_selected_object_can_be_dragged_below_others() {
        let mut bench = Bench::empty("below", "Below");
        let workspace = &mut bench.workspace;
        let lower = add_box(workspace, None, [0.0; 2], "2 2");
        let upper = add_box(workspace, None, [1.0, 0.0], "2 2");
        let spawn = workspace.add_object("Spawn", None, [10.0, 0.0], Vec::new());
        let player = add_box(workspace, None, [10.0, 0.0], "1 1");
        let house = add_box(workspace, None, [20.0, 0.0], "6 6");
        let door = add_box(workspace, Some(house), [0.0; 2], "1 2");
        update(workspace);

        // What is clicked is on top, what is dragged is the selected one.
        for (selected, at, top) in
            [(lower, [0.5, 0.0], upper), (spawn, [10.0, 0.0], player), (house, [20.0, 0.0], door)]
        {
            workspace.select(Some(selected));
            assert_eq!(object_at(workspace, at), Some(top), "a click at {at:?}");
            assert_eq!(grabbed_at(workspace, at), Some(selected));
        }
    }
}
