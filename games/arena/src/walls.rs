use lindworm_sim::{Fx, Vec2};

/// Half the width and height of the arena.
pub const ARENA_HALF: Vec2 = Vec2::new(Fx::int(16), Fx::int(9));

/// A box that stops players, enemies and bullets.
pub struct Wall {
    pub center: Vec2,
    pub half: Vec2,
}

pub const WALLS: &[Wall] = &[
    wall((-7, 4), (5, 1)),
    wall((7, 4), (5, 1)),
    wall((-7, -4), (5, 1)),
    wall((7, -4), (5, 1)),
    wall((-11, 0), (1, 3)),
    wall((11, 0), (1, 3)),
];

/// `half_size` is given in halves: `(5, 1)` means 2.5 by 0.5.
const fn wall(center: (i32, i32), half_size: (i32, i32)) -> Wall {
    Wall {
        center: Vec2::new(Fx::int(center.0), Fx::int(center.1)),
        half: Vec2::new(Fx::ratio(half_size.0, 2), Fx::ratio(half_size.1, 2)),
    }
}

impl Wall {
    /// The part of the wall closest to `position`, relative to its center.
    fn closest(&self, position: Vec2) -> Vec2 {
        let offset = position - self.center;
        Vec2::new(
            offset.x.clamp(-self.half.x, self.half.x),
            offset.y.clamp(-self.half.y, self.half.y),
        )
    }

    pub fn touches(&self, position: Vec2, radius: Fx) -> bool {
        position.is_within(radius, self.center + self.closest(position))
    }

    /// Moves a circle out of the wall by the shortest way.
    fn push_out(&self, position: Vec2, radius: Fx) -> Vec2 {
        if !self.touches(position, radius) {
            return position;
        }
        let offset = position - self.center;
        let closest = self.closest(position);
        if offset != closest {
            let away = (offset - closest).normalized_or(Vec2::ZERO);
            return self.center + closest + away * radius;
        }
        // The middle of the circle is inside the wall: leave by the nearest side.
        let depth_x = self.half.x - offset.x.abs();
        let depth_y = self.half.y - offset.y.abs();
        let side = |value: Fx, distance: Fx| if value < Fx::ZERO { -distance } else { distance };
        if depth_x < depth_y {
            Vec2::new(self.center.x + side(offset.x, self.half.x + radius), position.y)
        } else {
            Vec2::new(position.x, self.center.y + side(offset.y, self.half.y + radius))
        }
    }
}

/// Moves a circle out of all walls and back inside the arena.
pub(crate) fn keep_clear(position: Vec2, radius: Fx) -> Vec2 {
    let position = WALLS.iter().fold(position, |position, wall| wall.push_out(position, radius));
    let limit = ARENA_HALF - Vec2::new(radius, radius);
    Vec2::new(position.x.clamp(-limit.x, limit.x), position.y.clamp(-limit.y, limit.y))
}

pub(crate) fn hits_wall(position: Vec2, radius: Fx) -> bool {
    let outside = position.x.abs() > ARENA_HALF.x || position.y.abs() > ARENA_HALF.y;
    outside || WALLS.iter().any(|wall| wall.touches(position, radius))
}
