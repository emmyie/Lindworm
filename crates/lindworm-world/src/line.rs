//! Lines through points, or from one object to another.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, fx, vec2};

use crate::picture::line_scale;
use crate::{Bend, Blocks, Color, Component, Path};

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
