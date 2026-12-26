//! What the player sees of the world.

use lindworm_sim::{Angle, EntityId, Fx, Table, Vec2, fx};

use crate::view::View;
use crate::{Blocks, Color, Component, Objects, Place, STEP, Side};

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

    /// Keeps the middle of the view so far inside that nothing beyond the edges can be
    /// seen, at least on screens of the usual shape.
    fn keep_inside(&self, center: Vec2) -> Vec2 {
        let half_height = self.height.saturating_mul(fx!(0.5));
        let half_width = half_height.saturating_mul(Fx::ratio(16, 9));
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
}

/// Runs at the end of every tick, when everything else is where it belongs.
pub fn move_cameras(world: Filming) {
    /// How much is left of a shake after a tick.
    const CALM: Fx = fx!(0.88);
    const TOO_LITTLE: Fx = fx!(0.005);

    for (id, camera) in world.camera.iter_mut() {
        camera.shaking = camera.shaking.saturating_mul(CALM);
        if camera.shaking < TOO_LITTLE {
            camera.shaking = Fx::ZERO;
        }
        let is_there = |id: &EntityId| world.objects.get(*id).is_some();
        let last = camera.followed.filter(is_there);
        camera.followed = camera.follow.filter(is_there);
        let Some(target) = camera.followed else { continue };
        let goal = camera.keep_inside(world.objects.place(world.place, target).position);
        let around = world.objects.place_around(world.place, id);
        let Some(own) = world.place.get_mut(id) else { continue };
        // It does not travel through the level to something that has just appeared.
        let part =
            if last.is_none() { Fx::ONE } else { STEP / (camera.delay.max(Fx::ZERO) + STEP) };
        let now = around.point(own.position);
        let closer =
            |now: Fx, goal: Fx| now.saturating_add(goal.saturating_sub(now).saturating_mul(part));
        let next = Vec2::new(closer(now.x, goal.x), closer(now.y, goal.y));
        own.position = around.inner_point(next);
    }
}
