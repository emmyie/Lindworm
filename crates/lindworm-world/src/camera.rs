//! What the player sees of the world.

use lindworm_sim::{Angle, EntityId, Fx, Table, Vec2, fx};

use crate::keys::{half_of, shape_of};
use crate::view::{Cameras, View};
use crate::{Blocks, Color, Component, Keys, Objects, Place, STEP, Side};

/// What the player sees. The view is centered on the object.
///
/// Only the first camera is used, unless there are some for several players, who then share the
/// window, or small ones that lie over the others. What is inside of one of those is only seen
/// by it.
#[derive(Component, Debug)]
pub struct Camera {
    /// How much of the world fits on the screen from top to bottom.
    #[default(10)]
    #[range(1..=50)]
    pub height: Fx,
    #[default(0x14161B)]
    pub background: Color,
    /// How strongly everything that glows shines on what is around it.
    #[default(0.5)]
    #[range(0..=1)]
    #[later]
    pub bloom: Fx,
    /// The object that the camera goes after. Without one, it stays where it is, or
    /// goes where a rule or the object around it takes it.
    pub follow: Option<EntityId>,
    /// How many seconds it is behind what it follows. At 0 it is always right there.
    #[default(0.2)]
    #[range(0..=2)]
    pub delay: Fx,
    /// Width and height of the part of the world that can be seen while the camera
    /// follows something. The view stops at its edges. With 0, there is no edge.
    pub area: Vec2,
    /// The middle of that part.
    pub area_center: Vec2,
    /// Whose view it is, from 1 on. The window is shared by the cameras of all players who are
    /// there. With 0, it is for everybody.
    #[range(0..=4)]
    #[later]
    pub player: i32,
    /// How much of the window it has, to the sides and up. A small camera lies over the others,
    /// such as a map in a corner.
    #[default(1, 1)]
    #[later]
    pub part: Vec2,
    /// Where in the window a small camera is.
    #[later]
    pub side: Side,
    /// How far a small camera is away from there, to the inside, in parts of the window.
    #[later]
    pub away: Vec2,
    /// How far the picture shakes right now.
    #[hidden]
    pub shaking: Fx,
    /// What it followed in the last tick.
    #[hidden]
    pub followed: Option<EntityId>,
}

impl Camera {
    /// Shakes the picture for a moment, for example when the player gets hurt.
    /// `strength` is how far it moves at first. For a view that is 20 high, 0.3 is a
    /// lot.
    pub fn shake(&mut self, strength: Fx) {
        self.shaking = self.shaking.max(strength);
    }

    /// Where in the world it is after one more tick of going after what it follows. Nothing
    /// if it follows nothing.
    fn goes_to(
        &self,
        id: EntityId,
        objects: &Objects,
        places: &Table<Place>,
        shows: Vec2,
    ) -> Option<Vec2> {
        let is_there = |id: &EntityId| objects.get(*id).is_some();
        let target = self.follow.filter(is_there)?;
        let goal = self.keep_inside(objects.place(places, target).position, shows);
        // It does not travel through the level to something that has just appeared.
        let is_new = self.followed.filter(is_there).is_none();
        // A delay too large looks strange (the camera stays) and does not crash the run.
        let part =
            if is_new { Fx::ONE } else { STEP / (self.delay.max(Fx::ZERO).saturating_add(STEP)) };
        let now = objects.place(places, id).position;
        let closer =
            |now: Fx, goal: Fx| now.saturating_add(goal.saturating_sub(now).saturating_mul(part));
        Some(Vec2::new(closer(now.x, goal.x), closer(now.y, goal.y)))
    }

    /// Keeps the middle of the view so far inside that nothing beyond the edges can be
    /// seen. `shows` is how much it shows to the sides and up, as in [`View::window_half`].
    fn keep_inside(&self, center: Vec2, shows: Vec2) -> Vec2 {
        let half = self.height.saturating_mul(fx!(0.5));
        let (half_width, half_height) =
            (half.saturating_mul(shows.x), half.saturating_mul(shows.y));
        let keep = |value: Fx, side: Fx, middle: Fx, half_view: Fx| {
            if side <= Fx::ZERO {
                return value;
            }
            // Something smaller than the view is shown in its middle.
            let room = side.saturating_mul(fx!(0.5)).saturating_sub(half_view).max(Fx::ZERO);
            value.clamp(middle.saturating_sub(room), middle.saturating_add(room))
        };
        let (area, middle) = (self.area, self.area_center);
        Vec2::new(
            keep(center.x, area.x, middle.x, half_width),
            keep(center.y, area.y, middle.y, half_height),
        )
    }
}

/// The camera of a view. A world without a camera is seen by a new one in the middle.
pub(crate) fn camera_of(blocks: &Blocks, view: &View) -> Camera {
    let camera = view.camera.and_then(|id| blocks.camera.get(id)).cloned();
    let background = blocks.game.background;
    camera.unwrap_or_else(|| Camera { background, ..Camera::default() })
}

/// How far the picture is away from the middle of the view. The mouse and the sounds
/// do not shake with it.
pub(crate) fn shaken(blocks: &Blocks, camera: &Camera) -> Vec2 {
    if blocks.is_paused {
        return Vec2::ZERO;
    }
    // Uneven steps, so that it does not look like a circle.
    let turn = (blocks.tick % 360 * 137) as i32;
    let way = Angle::degrees(turn).direction();
    let far = camera.shaking.saturating_mul(blocks.settings.shake.max(Fx::ZERO));
    Vec2::new(way.x.saturating_mul(far), way.y.saturating_mul(far))
}

/// What it takes to move cameras.
pub struct Filming<'a> {
    pub objects: &'a Objects,
    pub place: &'a mut Table<Place>,
    pub camera: &'a mut Table<Camera>,
    /// The shape of the window, and who is there, which says how large each view is.
    pub keys: &'a Keys,
}

/// Runs at the end of every tick, when everything else is where it belongs.
pub fn move_cameras(world: Filming) {
    /// How much is left of a shake after a tick.
    const CALM: Fx = fx!(0.88);
    const TOO_LITTLE: Fx = fx!(0.005);

    let Filming { objects, place, camera: cameras, keys } = world;
    let views = Cameras { objects, place, camera: cameras, keys }.views();
    let window = keys.window();
    // A camera that no view uses moves as if it had the whole window.
    let shows = |id: EntityId| {
        let view = views.iter().find(|view| view.camera == Some(id));
        view.map_or_else(|| half_of(shape_of(window)), |view| view.window_half(window))
    };

    for (id, camera) in cameras.iter_mut() {
        camera.shaking = camera.shaking.saturating_mul(CALM);
        if camera.shaking < TOO_LITTLE {
            camera.shaking = Fx::ZERO;
        }
        let next = camera.goes_to(id, objects, place, shows(id));
        camera.followed = camera.follow.filter(|id| objects.get(*id).is_some());
        let Some(next) = next else { continue };
        let around = objects.place_around(place, id);
        if let Some(own) = place.get_mut(id) {
            own.position = around.inner_point(next);
        }
    }
}

/// [`Project::next_camera_position`](crate::Project::next_camera_position)
pub(crate) fn next_position(blocks: &Blocks, id: EntityId) -> Vec2 {
    let window = blocks.keys.window();
    let views = Cameras::of(blocks).views();
    let view = views.iter().find(|view| view.camera == Some(id));
    let shows = view.map_or_else(|| half_of(shape_of(window)), |view| view.window_half(window));
    let camera = blocks.camera.get(id);
    let next = camera.and_then(|camera| camera.goes_to(id, blocks.objects, blocks.place, shows));
    next.unwrap_or_else(|| blocks.objects.place(blocks.place, id).position)
}
