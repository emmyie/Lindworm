//! A box around something, to find out quickly what is far away from it.

use super::fine::{Fine, Fine2};

/// An upright box, from its lower left corner to its upper right one.
#[derive(Clone, Copy, PartialEq)]
pub struct Area {
    pub low: Fine2,
    pub high: Fine2,
}

/// Two numbers up to here can always be added.
const FAR: Fine = Fine::ratio(1 << 30, 1);

impl Area {
    /// A square that goes this far to each side. What is so large or so far away that its edges
    /// could not be told exactly may be anywhere, so nothing is ever missed.
    pub fn around(center: Fine2, reach: Fine) -> Area {
        if [center.x, center.y, reach].iter().any(|part| part.abs() > FAR) {
            let end = Fine2::new(Fine::MAX, Fine::MAX);
            return Area { low: -end, high: end };
        }
        let reach = Fine2::new(reach, reach);
        Area { low: center - reach, high: center + reach }
    }

    /// The smallest one with two points inside.
    pub fn between(one: Fine2, other: Fine2) -> Area {
        Area { low: one, high: one }.with(Area { low: other, high: other })
    }

    /// Its lower left and its upper right corner, in the smallest steps there are.
    pub fn corners(&self) -> [[i64; 2]; 2] {
        [self.low, self.high].map(|corner| [corner.x.raw(), corner.y.raw()])
    }

    /// Whether they have at least a point in common, be it on their edges.
    pub fn meets(&self, other: &Area) -> bool {
        self.low.x <= other.high.x
            && other.low.x <= self.high.x
            && self.low.y <= other.high.y
            && other.low.y <= self.high.y
    }

    /// An area with both inside.
    pub fn with(self, other: Area) -> Area {
        let (low, high) = (self.low, self.high);
        Area {
            low: Fine2::new(low.x.min(other.low.x), low.y.min(other.low.y)),
            high: Fine2::new(high.x.max(other.high.x), high.y.max(other.high.y)),
        }
    }
}
