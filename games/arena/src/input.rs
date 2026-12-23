use lindworm_sim::{Angle, Fx, Input, Vec2};

/// What the player does during one tick.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct ArenaInput {
    /// -127 is full left, 127 is full right.
    pub move_x: i8,
    /// -127 is full down, 127 is full up.
    pub move_y: i8,
    pub aim: Angle,
    pub shoot: bool,
}

impl ArenaInput {
    /// The wanted movement, at most 1 long so that diagonals are not faster.
    pub fn movement(self) -> Vec2 {
        let part = |value: i8| Fx::ratio(i32::from(value), 127);
        Vec2::new(part(self.move_x), part(self.move_y)).clamp_length(Fx::ONE)
    }
}

impl Input for ArenaInput {
    fn to_bits(self) -> u64 {
        let [x, y] = [self.move_x, self.move_y].map(|value| u64::from(value as u8));
        x | y << 8 | u64::from(self.aim.raw()) << 16 | u64::from(self.shoot) << 32
    }

    fn from_bits(bits: u64) -> ArenaInput {
        ArenaInput {
            // -128 would be slightly more than full speed.
            move_x: (bits as i8).max(-127),
            move_y: ((bits >> 8) as i8).max(-127),
            aim: Angle::from_raw((bits >> 16) as u16),
            shoot: (bits >> 32) & 1 == 1,
        }
    }
}
