//! The outlines that shapes and colliders can have.

mod points;
mod split;

use alloc::vec::Vec;

use lindworm_sim::{Fx, Vec2};

use crate::Choice;
pub use points::Points;

/// The outline of a shape or a collider.
#[derive(Choice, Default, Debug)]
pub enum Form {
    #[default]
    Box,
    /// A circle. A shape is a pill if its width and height differ.
    Round,
    /// Straight sides and round ends, along the longer side.
    Capsule,
    /// With the tip at the top.
    Triangle,
    /// Goes up to the right. With a scale of -1 it goes up to the left.
    Ramp,
    Diamond,
    /// With six corners, two of them at the left and right.
    Hexagon,
    /// Goes around its own points.
    Free,
}

/// How a form looks: a box around it, and where its corners are in there.
#[derive(Clone, PartialEq, Debug)]
pub struct Outline {
    /// The middle of the box, seen from the place of the object.
    pub middle: Vec2,
    /// Width and height of the box.
    pub size: Vec2,
    /// In halves of the width and height, seen from the middle. A box has none here, and
    /// neither has something round.
    pub corners: Vec<Vec2>,
}

impl Form {
    /// `size` and `points` are those of the shape or the collider, and `scale` is that of
    /// its place. It only decides what is mirrored.
    pub fn outline(self, size: Vec2, points: &Points, scale: Vec2) -> Outline {
        let sign = |scale: Fx| if scale < Fx::ZERO { -Fx::ONE } else { Fx::ONE };
        let flipped = |at: Vec2| Vec2::new(at.x * sign(scale.x), at.y * sign(scale.y));
        match self {
            Form::Box | Form::Round | Form::Capsule => {
                Outline { middle: Vec2::ZERO, size, corners: Vec::new() }
            }
            Form::Triangle | Form::Ramp | Form::Diamond | Form::Hexagon => {
                let corners = self.corners().into_iter().map(flipped).collect();
                Outline { middle: Vec2::ZERO, size, corners }
            }
            Form::Free => {
                let Some([low, high]) = points.bounds() else {
                    return Outline { middle: Vec2::ZERO, size: Vec2::ZERO, corners: Vec::new() };
                };
                let half = (high - low) * Fx::ratio(1, 2);
                let middle = low + half;
                let part = |way: Fx, half: Fx| if half > Fx::ZERO { way / half } else { Fx::ZERO };
                let corners = points.iter().map(|at| {
                    let way = at - middle;
                    flipped(Vec2::new(part(way.x, half.x), part(way.y, half.y)))
                });
                Outline { middle, size: high - low, corners: corners.collect() }
            }
        }
    }

    /// The corners of a form with straight sides, counterclockwise, as if it were 2 wide
    /// and 2 high. A free form has none here, because each has its own.
    pub fn corners(self) -> Vec<Vec2> {
        // In halves of that.
        let corners: &[[i32; 2]] = match self {
            Form::Box => &[[-2, -2], [2, -2], [2, 2], [-2, 2]],
            Form::Triangle => &[[-2, -2], [2, -2], [0, 2]],
            Form::Ramp => &[[-2, -2], [2, -2], [2, 2]],
            Form::Diamond => &[[0, -2], [2, 0], [0, 2], [-2, 0]],
            Form::Hexagon => &[[-1, -2], [1, -2], [2, 0], [1, 2], [-1, 2], [-2, 0]],
            Form::Round | Form::Capsule | Form::Free => &[],
        };
        corners.iter().map(|[x, y]| Vec2::new(Fx::ratio(*x, 2), Fx::ratio(*y, 2))).collect()
    }
}
