//! Which cameras are used, and which part of the window each of them has.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Table, Vec2};

use crate::blocks::{distance, moved};
use crate::interface::{Area, pinned};
use crate::keys::{half_of, shape_of};
use crate::{Blocks, Camera, Keys, Objects, Pad, Place};

const HALF: Fx = Fx::ratio(1, 2);
const TWO: Fx = Fx::int(2);

/// A camera that is used.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    /// Nothing in a world without any camera.
    pub camera: Option<EntityId>,
    /// Whose it is, or 0 if everybody sees it.
    pub player: i32,
    pub center: Vec2,
    pub height: Fx,
    /// Whether it lies over the others.
    pub is_small: bool,
    /// Its part of the window, which goes from -1 to 1 to both sides, and also up and down.
    middle: Vec2,
    half: Vec2,
}

/// What it takes to find out which cameras are used.
#[derive(Clone, Copy)]
pub struct Cameras<'a> {
    pub objects: &'a Objects,
    pub place: &'a Table<Place>,
    pub camera: &'a Table<Camera>,
    pub keys: &'a Keys,
}

impl<'a> Cameras<'a> {
    pub fn of(blocks: &Blocks<'a>) -> Cameras<'a> {
        let Blocks { objects, place, camera, keys, .. } = *blocks;
        Cameras { objects, place, camera, keys }
    }

    /// Everything that is seen of the world, from the bottom to the top. There is always one
    /// at least. Those that share the window come before the small ones.
    pub fn views(&self) -> Vec<View> {
        let is_large = |id: &EntityId| !self.camera[*id].is_small();
        let large: Vec<EntityId> = self.camera.iter().map(|(id, _)| id).filter(is_large).collect();
        let of = |player: i32| large.iter().find(|id| self.camera[**id].player == player).copied();
        let players = self.keys.players().into_iter().filter(|player| *player > 0);
        let mut used: Vec<EntityId> = players.filter_map(of).collect();
        if used.is_empty() {
            used.extend(of(0).or_else(|| large.first().copied()));
        }
        let count = i32::try_from(used.len()).unwrap_or(i32::MAX);
        let boxes = share(count, self.keys.window_shape());
        let mut views: Vec<View> =
            used.iter().zip(boxes).map(|(id, part)| self.view(*id, part)).collect();
        if views.is_empty() {
            views.push(View::whole(None, Vec2::ZERO, Camera::default().height));
        }
        if let [alone] = &mut views[..] {
            // Everybody looks at it.
            alone.player = 0;
        }
        for (id, camera) in self.camera.iter().filter(|(_, camera)| camera.is_small()) {
            if self.is_for_nobody(camera.player) {
                continue;
            }
            let around = own_view(&views, camera.player).unwrap_or(views[0].all_over());
            views.push(self.view(id, camera.inside_of((around.middle, around.half))));
        }
        views
    }

    /// The one in which an overlay lies: that of its player, or else the whole window, around
    /// what the first camera sees.
    pub fn view_for_overlay(&self, player: i32) -> View {
        let views = self.views();
        own_view(&views, player).unwrap_or(views[0].all_over())
    }

    /// Whether something belongs to a player who is not there.
    pub fn is_for_nobody(&self, player: i32) -> bool {
        player != 0 && !self.keys.is_here(player)
    }

    fn view(&self, id: EntityId, (middle, half): (Vec2, Vec2)) -> View {
        let camera = &self.camera[id];
        let center = self.objects.place(self.place, id).position;
        let (player, height) = (camera.player, camera.height);
        let is_small = camera.is_small();
        View { camera: Some(id), player, center, height, is_small, middle, half }
    }
}

/// The part of the window that only this player looks at.
pub fn own_view(views: &[View], player: i32) -> Option<View> {
    let is_own = |view: &&View| player != 0 && view.player == player && !view.is_small;
    views.iter().find(is_own).copied()
}

/// The middle and half the size of the part for each of so many. They lie side by side, and in
/// several rows if there are more than two. A window that is higher than wide begins with rows.
fn share(count: i32, window: Fx) -> Vec<(Vec2, Vec2)> {
    let is_wide = window >= Fx::ONE;
    let across = (1..).find(|across| across * across >= count).unwrap_or(1);
    let down = ((count + across - 1) / across).max(1);
    let half = |parts: i32| Fx::ratio(1, parts);
    let middle = |place: i32, half: Fx| half * Fx::int(2 * place + 1) - Fx::ONE;
    let part = |place: i32| {
        let (column, row) = (place % across, place / across);
        let ((column, columns), (row, rows)) =
            if is_wide { ((column, across), (row, down)) } else { ((row, down), (column, across)) };
        let half = Vec2::new(half(columns), half(rows));
        (Vec2::new(middle(column, half.x), -middle(row, half.y)), half)
    };
    (0..count).map(part).collect()
}

impl Camera {
    /// Whether it only has a part of the window, over the others.
    pub fn is_small(&self) -> bool {
        self.part.x < Fx::ONE || self.part.y < Fx::ONE
    }

    /// Where a small one is, in the part of the window around it.
    fn inside_of(&self, (middle, half): (Vec2, Vec2)) -> (Vec2, Vec2) {
        // Something that has no size at all cannot be drawn.
        let part = |part: Fx| part.clamp(Fx::ratio(1, 100), Fx::ONE);
        let own = Vec2::new(half.x * part(self.part.x), half.y * part(self.part.y));
        let away = |away: Fx, half: Fx| away.clamp(-Fx::ONE, Fx::ONE) * half * TWO;
        let away = Vec2::new(away(self.away.x, half.x), away(self.away.y, half.y));
        (moved(middle, pinned(self.side, away, half * TWO, own * TWO)), own)
    }
}

impl View {
    fn whole(camera: Option<EntityId>, center: Vec2, height: Fx) -> View {
        let half = Vec2::new(Fx::ONE, Fx::ONE);
        let middle = Vec2::ZERO;
        View { camera, player: 0, center, height, is_small: false, middle, half }
    }

    /// The same view, but over the whole window.
    pub fn all_over(&self) -> View {
        View::whole(self.camera, self.center, self.height)
    }

    /// How much of the height of the window it takes, from 0 to 1.
    pub(crate) fn share_of_height(&self) -> Fx {
        self.half.y
    }

    pub fn is_whole(&self) -> bool {
        self.half == Vec2::new(Fx::ONE, Fx::ONE)
    }

    /// Its part of the window. The left and the lower edge are at 0, and the others at 1.
    pub fn part(&self) -> Area {
        let at = |at: Vec2| Vec2::new((at.x + Fx::ONE) * HALF, (at.y + Fx::ONE) * HALF);
        Area { from: at(self.middle - self.half), to: at(self.middle + self.half) }
    }

    /// Half the width and height of what it shows in a window of this shape, where 1 is half the
    /// height of the camera.
    pub fn window_half(&self, window: u16) -> Vec2 {
        half_of(self.shape_in(window))
    }

    /// Width by height of its part of a window.
    fn shape_in(&self, window: u16) -> Fx {
        let shape = shape_of(window);
        if self.half.x == self.half.y {
            return shape;
        }
        shape.saturating_mul(self.half.x).saturating_div(self.half.y)
    }

    /// The part of the world that it shows, and as much again around it, because the window can
    /// change before the next picture.
    pub fn sight(&self, window: u16, shaking: Fx) -> Area {
        let half = self.window_half(window);
        let far = |half: Fx| half.saturating_mul(self.height).saturating_add(shaking);
        let half = Vec2::new(far(half.x), far(half.y));
        Area { from: distance(half, self.center), to: moved(self.center, half) }
    }

    /// The place in the world under the mouse, which is as in [`Keys::mouse_in_view`].
    pub fn under_mouse(&self, mouse: Vec2, window: u16) -> Vec2 {
        let mouse = if self.is_whole() { mouse } else { self.inner(mouse, window) };
        // Saturating, so that a camera too tall or too far out does not stop the game.
        let scale = self.height.saturating_mul(HALF);
        Vec2::new(
            self.center.x.saturating_add(mouse.x.saturating_mul(scale)),
            self.center.y.saturating_add(mouse.y.saturating_mul(scale)),
        )
    }

    /// Whether the mouse is in its part of the window.
    fn has_mouse(&self, mouse: Vec2, window: u16) -> bool {
        let (inner, half) = (self.inner(mouse, window), self.window_half(window));
        inner.x.abs() <= half.x && inner.y.abs() <= half.y
    }

    /// Where the mouse is from the middle of this part, in units of its own.
    fn inner(&self, mouse: Vec2, window: u16) -> Vec2 {
        let (all, own) = (half_of(shape_of(window)), self.window_half(window));
        let inner = |mouse: Fx, all: Fx, middle: Fx, half: Fx, own: Fx| {
            let part = mouse.saturating_div(all).saturating_sub(middle).saturating_div(half);
            // Far away from a small one, it does not matter where exactly.
            part.clamp(Fx::int(-50), Fx::int(50)).saturating_mul(own)
        };
        Vec2::new(
            inner(mouse.x, all.x, self.middle.x, self.half.x, own.x),
            inner(mouse.y, all.y, self.middle.y, self.half.y, own.y),
        )
    }

    /// The reverse of [`View::under_mouse`], for a [`Pad`].
    pub fn mouse_at(&self, place: Vec2, window: u16) -> [i16; 2] {
        // A camera without any height must not stop the game, and neither must one too tall.
        let half = self.height.saturating_mul(HALF).max(Fx::ratio(1, 4));
        let unit = Fx::int(Pad::MOUSE_UNIT.into()).saturating_div(half);
        // As far as a pad can point.
        let most = half.saturating_mul(Fx::ratio(799, 100));
        let clamped = |way: Vec2| Vec2::new(way.x.clamp(-most, most), way.y.clamp(-most, most));
        let mut way = clamped(Vec2::new(
            place.x.saturating_sub(self.center.x),
            place.y.saturating_sub(self.center.y),
        ));
        if !self.is_whole() {
            let divided = Vec2::new(way.x.saturating_div(half), way.y.saturating_div(half));
            let outer = self.outer(divided, window);
            way = clamped(Vec2::new(
                outer.x.saturating_mul(half),
                outer.y.saturating_mul(half),
            ));
        }
        [way.x, way.y].map(|part| part.saturating_mul(unit).floor() as i16)
    }

    /// The reverse of [`View::inner`].
    fn outer(&self, inner: Vec2, window: u16) -> Vec2 {
        let (all, own) = (half_of(shape_of(window)), self.window_half(window));
        let outer = |inner: Fx, all: Fx, middle: Fx, half: Fx, own: Fx| {
            let part = inner.saturating_div(own).saturating_mul(half).saturating_add(middle);
            part.saturating_mul(all)
        };
        Vec2::new(
            outer(inner.x, all.x, self.middle.x, self.half.x, own.x),
            outer(inner.y, all.y, self.middle.y, self.half.y, own.y),
        )
    }
}

/// The view that the mouse is in, or that of one player.
pub fn view_with_mouse(cameras: &Cameras, player: i32, mouse: Vec2, window: u16) -> View {
    let views = cameras.views();
    // Who aims at something does not mean the place on a small map that is in between.
    let is_there = |view: &&View| !view.is_small && view.has_mouse(mouse, window);
    let found = match player {
        0 => views.iter().find(is_there).copied(),
        _ => own_view(&views, player),
    };
    found.unwrap_or(views[0])
}

#[cfg(test)]
mod tests {
    use lindworm_sim::{fx, vec2};

    use super::*;

    /// Left, bottom, right and top of the part of each view, in hundredths.
    fn parts(count: i32, window: Fx) -> Vec<[i32; 4]> {
        let hundredths = |part: Fx| (part * Fx::int(100) + HALF).floor();
        let part = |(middle, half)| {
            let view = View { middle, half, ..View::whole(None, Vec2::ZERO, Fx::ONE) };
            let Area { from, to } = view.part();
            [from.x, from.y, to.x, to.y].map(hundredths)
        };
        share(count, window).into_iter().map(part).collect()
    }

    #[test]
    fn everybody_has_the_same_part_of_the_window() {
        let wide = Fx::ratio(16, 9);
        assert_eq!(parts(1, wide), [[0, 0, 100, 100]]);
        assert_eq!(parts(2, wide), [[0, 0, 50, 100], [50, 0, 100, 100]], "side by side");
        assert_eq!(parts(2, fx!(0.5)), [[0, 50, 100, 100], [0, 0, 100, 50]], "one over the other");
        let four = [[0, 50, 50, 100], [50, 50, 100, 100], [0, 0, 50, 50], [50, 0, 100, 50]];
        assert_eq!(parts(4, wide), four, "from the top left");
        assert_eq!(parts(3, wide), four[..3]);
        assert_eq!(parts(5, wide)[4], [33, 0, 67, 50], "three columns");
        assert_eq!(parts(100, wide).len(), 100);
        assert!(parts(0, wide).is_empty());
    }

    #[test]
    fn the_mouse_finds_the_same_place_again() {
        let whole = View::whole(None, vec2!(3, 4), fx!(10));
        let right = View { middle: vec2!(0.5, 0), half: vec2!(0.5, 1), ..whole };
        let corner = View { middle: vec2!(0.75, -0.75), half: vec2!(0.25, 0.25), ..whole };
        for view in [whole, right, corner] {
            for window in [0, 600, 3000] {
                for place in [vec2!(3, 4), vec2!(5, 1), vec2!(-1, 6)] {
                    let mouse =
                        view.mouse_at(place, window).map(|part| Fx::ratio(part.into(), 4096));
                    let found = view.under_mouse(Vec2::new(mouse[0], mouse[1]), window);
                    let off = found - place;
                    assert!(off.length() < fx!(0.06), "{view:?} {window} {place:?}: {off:?}");
                }
            }
        }
        // The middle of the right half is in the middle of the camera there.
        assert_eq!(right.under_mouse(Vec2::new(Fx::ratio(8, 9), Fx::ZERO), 0), vec2!(3, 4));
        assert!(right.has_mouse(vec2!(1, 0), 0) && !right.has_mouse(vec2!(-1, 0), 0));
    }

    /// A camera too tall or too far out looks strange and does not stop the game.
    #[test]
    fn a_camera_too_large_does_not_stop_the_game() {
        let view = View::whole(None, Vec2::new(Fx::MAX, Fx::MAX), Fx::MAX);
        for window in [0, 600, 3000] {
            let _ = view.under_mouse(Vec2::new(Fx::int(8), Fx::int(-8)), window);
            let _ = view.mouse_at(Vec2::new(Fx::MAX, Fx::MAX), window);
        }
    }
}
