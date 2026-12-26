//! Platforms that only stop what comes from above.

use super::convex::Convex;
use super::fine::{Fine, Fine2};
use super::solver::Mover;

/// A side holds something up if it points up at least this much: 60 degrees is the steepest.
pub const UPWARD: Fine = Fine::ratio(1, 2);

/// What was not held by a platform before can be this deep in it, and still be on top.
const DEEP: Fine = Fine::ratio(1, 100);

/// The same for what it already holds, because heavy things sink in a little.
const DEEP_IF_HELD: Fine = Fine::ratio(1, 10);

/// Whether something was above a platform at the start of the tick. If not, it passes
/// through. `up` is where the platform points up.
pub fn lies_on(
    platform: (&Convex, &Mover),
    up: Fine2,
    other: (&Convex, &Mover),
    is_held: bool,
) -> bool {
    let ((platform, own), (other, its)) = (platform, other);
    // Everything is where it ends up, so the way there has to be taken out again.
    let way = own.way() - its.way();
    let round = platform.radius + other.radius;
    let lowest = |outward: Fine2| other.corners.iter().map(move |it| it.at.dot(outward)).min();
    let gap = |at: Fine2, outward: Fine2| {
        lowest(outward).map(|lowest| lowest - at.dot(outward) + way.dot(outward) - round)
    };
    let sides = platform.corners.iter().filter(|side| side.outward.dot(up) > UPWARD);
    let gaps = sides.filter_map(|side| gap(side.at, side.outward));
    // A round platform has no such side. Its highest point counts then.
    let highest = platform.corners.iter().max_by_key(|corner| corner.at.dot(up));
    let most = gaps.max().or_else(|| gap(highest?.at, up));
    most.is_some_and(|gap| gap >= -if is_held { DEEP_IF_HELD } else { DEEP })
}
