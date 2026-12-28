//! Objects that go along a track, such as a patrol, a train or a bullet on a curve.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Vec2, hash_fields};

use super::Routing;
use crate::{AnyTable, Choice, Component, Path, STEP};

/// Points for followers to go along. A `line` can be followed as well, and is also seen.
#[derive(Component, Debug)]
pub struct Track {
    /// Where it goes, seen from the place of the object.
    pub points: Path,
    /// Goes back from the last point to the first.
    pub closed: bool,
}

/// What a follower does at the end of a track that is not closed.
#[derive(Choice, Default, Debug)]
pub enum AtEnd {
    #[default]
    Stops,
    /// Appears at the start again.
    StartsOver,
    TurnsBack,
}

/// Moves an object along a track. With a body, physics moves it there, so that it pushes what
/// is in the way.
#[derive(Component, Debug)]
pub struct Follower {
    /// The object whose `track` or `line` it goes along.
    pub track: Option<EntityId>,
    /// In units per second. Below 0 it goes from the end to the start.
    #[default(2)]
    #[range(-10..=10)]
    pub speed: Fx,
    /// How far along the track it begins.
    pub start: Fx,
    pub end: AtEnd,
    /// How far to the right of the track it goes.
    #[range(-3..=3)]
    pub aside: Fx,
    /// Turns toward where it goes.
    pub turns: bool,
    #[hidden]
    pub along: Along,
}

/// How far a follower is.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Along {
    far: Fx,
    has_begun: bool,
    is_back: bool,
    is_over: bool,
}

hash_fields!(Along { far, has_begun, is_back, is_over });

impl Follower {
    /// Whether it has stopped at an end of its track.
    pub fn is_over(&self) -> bool {
        self.along.is_over
    }

    /// Begins at its start again.
    pub fn begin_again(&mut self) {
        self.along = Along::default();
    }

    /// Goes on by one tick on a track of this length, and says how far along it is then.
    fn go(&mut self, length: Fx, is_closed: bool) -> Fx {
        let along = &mut self.along;
        if !along.has_begun {
            along.has_begun = true;
            along.far = self.start.clamp(Fx::ZERO, length);
            if self.speed < Fx::ZERO && self.start == Fx::ZERO {
                along.far = length;
            }
            return along.far;
        }
        if along.is_over {
            return along.far;
        }
        let step = self.speed.saturating_mul(STEP);
        let step = if along.is_back { -step } else { step };
        let far = along.far.saturating_add(step);
        along.far = if is_closed {
            Fx::from_raw(far.raw().rem_euclid(length.raw().max(1)))
        } else if far >= Fx::ZERO && far <= length {
            far
        } else {
            match self.end {
                AtEnd::Stops => {
                    along.is_over = true;
                    far.clamp(Fx::ZERO, length)
                }
                AtEnd::StartsOver => Fx::from_raw(far.raw().rem_euclid(length.raw().max(1))),
                AtEnd::TurnsBack => {
                    along.is_back = !along.is_back;
                    let over = if far > length { length + length - far } else { -far };
                    over.clamp(Fx::ZERO, length)
                }
            }
        };
        along.far
    }
}

/// Where a track is in the world, with the last point at the end again if it is closed.
fn points_of(routing: &Routing, track: EntityId) -> Option<(Vec<Vec2>, bool)> {
    routing.objects.get(track)?;
    let place = routing.objects.place(routing.place, track);
    let (points, is_closed) = match (routing.track.get(track), routing.line.get(track)) {
        (Some(own), _) => (&own.points, own.closed),
        (None, Some(line)) => (&line.points, line.closed),
        (None, None) => return None,
    };
    let mut points: Vec<Vec2> = points.iter().map(|at| place.point(at)).collect();
    if is_closed {
        points.extend(points.first().copied());
    }
    (points.len() > 1).then_some((points, is_closed))
}

/// The place this far along some points, and the direction there.
fn place_at(points: &[Vec2], far: Fx) -> (Vec2, Vec2) {
    let mut left = far;
    let mut last = (points.first().copied().unwrap_or(Vec2::ZERO), Vec2::ZERO);
    for pair in points.windows(2) {
        let way = pair[1] - pair[0];
        let length = way.length();
        let direction = way.normalized_or(Vec2::ZERO);
        if left <= length && length > Fx::ZERO {
            let part = left.saturating_div(length);
            return (pair[0] + Vec2::new(way.x * part, way.y * part), direction);
        }
        left = left.saturating_sub(length);
        last = (pair[1], direction);
    }
    last
}

/// Moves every follower by one tick.
pub fn follow(routing: &mut Routing) {
    if routing.follower.is_empty() {
        return;
    }
    for id in routing.follower.ids() {
        let Some(track) = routing.follower[id].track else { continue };
        let Some((points, is_closed)) = points_of(routing, track) else { continue };
        let length = points
            .windows(2)
            .fold(Fx::ZERO, |all, pair| all.saturating_add((pair[1] - pair[0]).length()));
        let follower = &mut routing.follower[id];
        let far = follower.go(length, is_closed);
        let (mut at, mut direction) = place_at(&points, far);
        if follower.along.is_back != (follower.speed < Fx::ZERO) {
            direction = -direction;
        }
        let aside = follower.aside;
        at += Vec2::new(direction.y * aside, -direction.x * aside);
        let turns = follower.turns;
        move_to(routing, id, at);
        if turns
            && direction != Vec2::ZERO
            && let Some(place) = routing.place.get_mut(id)
        {
            place.angle = direction.angle();
        }
    }
}

/// With a body, sets the speed that takes it there in this tick.
fn move_to(routing: &mut Routing, id: EntityId, target: Vec2) {
    let parent = routing.objects.get(id).and_then(|object| object.parent);
    let now = routing.objects.place(routing.place, id).position;
    if let Some(body) = routing.body.get_mut(id) {
        let way = target - now;
        body.velocity = Vec2::new(way.x.saturating_div(STEP), way.y.saturating_div(STEP));
        return;
    }
    let local = parent
        .map_or(target, |parent| routing.objects.place(routing.place, parent).inner_point(target));
    if let Some(place) = routing.place.get_mut(id) {
        place.position = local;
    }
}
