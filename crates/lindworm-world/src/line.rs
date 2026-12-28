//! Lines through points, or from one object to another.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Vec2, fx, vec2};

use crate::blocks::{distance, moved};
use crate::picture::line_scale;
use crate::{Bend, Blocks, Color, Component, Path, Place, Rope};

/// Draws a line through points, or to another object, such as a rope, a laser or a path on a
/// map. Nothing touches it. Rules find what is in its way with `world.on_line`.
#[derive(Component, Debug)]
pub struct Line {
    /// Where it goes, seen from the place of the object.
    #[default(two_points())]
    pub points: Path,
    /// Goes back from the last point to the first.
    pub closed: bool,
    /// The last point is at this object instead, wherever that goes. Without the object, there
    /// is no line.
    pub to: Option<EntityId>,
    #[default(0.1)]
    #[range(0..=2)]
    pub width: Fx,
    #[default(0xFFFFFF)]
    pub color: Color,
    /// Adds its color to what is behind it, and lets it shine on what is around it.
    #[range(0..=1)]
    pub glow: Fx,
    /// Whatever has a higher number is drawn on top.
    pub order: i32,
}

/// Something to see and to pull at, for a line that was just added.
fn two_points() -> Path {
    Path::new([vec2!(0, 0), vec2!(2, 0)])
}

impl Line {
    /// Where it goes in the world, if there is anything to draw. `id` is its object.
    pub fn bends(&self, id: EntityId, blocks: &Blocks) -> Option<Vec<Bend>> {
        let place = blocks.objects.place(blocks.place, id);
        let mut points: Vec<_> = self.points.iter().map(|at| place.point(at)).collect();
        if let Some(to) = self.to {
            blocks.objects.get(to)?;
            *points.last_mut()? = blocks.objects.place(blocks.place, to).position;
        }
        let first = points.first().copied().filter(|_| self.closed);
        points.extend(first);
        let half = self.width.max(Fx::ZERO).saturating_mul(line_scale(&place)) * fx!(0.5);
        let bend = |(at, number)| Bend { number, at, half, part: Fx::ZERO, starts: false };
        let bends: Vec<Bend> = points.into_iter().zip(0..).map(bend).collect();
        (bends.len() > 1).then_some(bends)
    }
}

impl Rope {
    /// Where it is drawn: through the points that physics keeps, or else from end to end.
    pub fn bends(&self, id: EntityId, blocks: &Blocks) -> Option<Vec<Bend>> {
        let place = blocks.objects.place(blocks.place, id);
        let points = blocks.touches.rope_points(id);
        let points = points.unwrap_or_else(|| self.ends(&place, blocks).into());
        let torn = blocks.touches.torn_pieces(id);
        let half = self.width.max(Fx::ZERO).saturating_mul(line_scale(&place)) * fx!(0.5);
        let bend = |(at, number): (Vec2, u32)| {
            // Nothing is drawn over a piece that is torn.
            let piece = number.checked_sub(1);
            let starts = piece.is_some_and(|piece| torn.binary_search(&piece).is_ok());
            Bend { number, at, half, part: Fx::ZERO, starts }
        };
        let bends: Vec<Bend> = points.into_iter().zip(0..).map(bend).collect();
        (half > Fx::ZERO && bends.len() > 1).then_some(bends)
    }

    /// Its ends before physics moved it.
    fn ends(&self, place: &Place, blocks: &Blocks) -> [Vec2; 2] {
        let near = place.point(self.at);
        let to = self.to.filter(|to| blocks.objects.get(*to).is_some());
        let far = match to {
            Some(to) => blocks.objects.place(blocks.place, to).point(self.there),
            None => moved(place.position, self.there),
        };
        // A loose end lies as far as the rope reaches.
        let is_loose = self.loose && self.length > Fx::ZERO;
        // Halve both parts together while they are too large for the length to fit in
        // numbers. The distance between two places is at most Fx::MAX in each part,
        // so one halving always suffices; the loop is kept so that a larger apart
        // still cannot panic. Halving both together keeps the direction, up to
        // rounding toward zero, and a rope between the furthest places only looks
        // strange.
        let mut apart = distance(near, far);
        let limit = Fx::int(1 << 30).raw() as u64;
        while apart.x.raw().unsigned_abs() > limit || apart.y.raw().unsigned_abs() > limit {
            apart = Vec2::new(
                Fx::from_raw(apart.x.raw() / 2),
                Fx::from_raw(apart.y.raw() / 2),
            );
        }
        let way = apart.normalized_or(vec2!(0, 1));
        let reach = Vec2::new(
            way.x.saturating_mul(self.length),
            way.y.saturating_mul(self.length),
        );
        let far = if is_loose { moved(near, reach) } else { far };
        [near, far]
    }
}
