//! Finds what is on a line.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Vec2, hash_fields};

use super::area::Area;
use super::convex::Convex;
use super::fine::{Fine, Fine2};
use super::is_solid;
use super::map::Map;
use super::near::reach_at_most;
use super::one_way::UPWARD;
use super::parts::still_parts;
use super::shapes::Shapes;
use super::solver::Mover;
use crate::sprite::sheet_of;
use crate::{Blocks, Cell, Collider, Grid, Tile};

/// Something on a line. See [`Project::on_line`](crate::Project::on_line).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hit {
    pub object: EntityId,
    /// Where the line gets into it.
    pub at: Vec2,
    /// The direction that its surface points there, with length 1. It has no length if the
    /// line begins inside.
    pub away: Vec2,
    /// How far this is from the start of the line.
    pub distance: Fx,
    /// Whether it stops bodies.
    pub is_solid: bool,
    /// The tile, if it is a map.
    pub cell: Option<Cell>,
}
hash_fields!(Hit { object, at, away, distance, is_solid, cell });

/// From a point into a direction with length 1.
#[derive(Clone, Copy)]
struct Line {
    start: Fine2,
    way: Fine2,
    length: Fine,
}

/// Colliders are looked for around pieces of a line, which are about this long.
const PIECE: Fine = Fine::ratio(8, 1);

/// A very long line has this many of them, which are longer then.
const PIECES: i64 = 64;

/// How many tiles of a line are looked at in one go.
const TILES_AT_ONCE: i64 = 8;

/// Everything with a collider or solid tiles on the line between two points, the closest
/// first. If some are equally far away, they are in the order of their IDs.
pub fn on_line(blocks: &Blocks, from: Vec2, to: Vec2) -> Vec<Hit> {
    let Some(line) = Line::between(from.into(), to.into()) else { return Vec::new() };
    let colliders = blocks.collider;
    let mut found = match blocks.index.maybe_in(line.areas(), blocks) {
        Some(ids) => {
            let some = ids.into_iter().filter_map(|id| Some((id, colliders.get(id)?)));
            colliders_on(&line, some, blocks)
        }
        None => colliders_on(&line, colliders.iter(), blocks),
    };
    for (id, tiles) in blocks.tiles.iter() {
        let place = blocks.objects.place(blocks.place, id);
        let map = Map::new(id, tiles, sheet_of(blocks.sheets, &tiles.picture), &place);
        let is_solid = is_solid(colliders, id);
        found.extend(line.first_tile(&map).map(|hit| Hit { is_solid, ..hit }));
    }
    found.sort_by_key(|hit| (hit.distance, hit.object, hit.cell));
    found
}

fn colliders_on<'a>(
    line: &Line,
    colliders: impl Iterator<Item = (EntityId, &'a Collider)>,
    blocks: &Blocks,
) -> Vec<Hit> {
    // No collider is a tile.
    let (shapes, still) = (Shapes::default(), Mover::still());
    let mut found = Vec::new();
    for (id, collider) in colliders {
        let place = blocks.objects.place(blocks.place, id);
        // Most are far away, which is quick to find out.
        let middle = collider.placed(&place).position;
        if line.distance_to(middle.into()) > reach_at_most(collider, &place) {
            continue;
        }
        let up = Fine2::from(place.angle.direction()).left();
        let parts = still_parts(id, collider, &place);
        let hits = parts.iter().filter_map(|part| {
            let form = part.outline(&shapes).placed(&part.solid_of(&still));
            form.first_on(line.start, line.way, line.length)
        });
        // Parts of the same form cover each other, so only the first one is its surface.
        let Some((distance, away)) = hits.min_by_key(|(distance, _)| *distance) else { continue };
        if collider.solid && collider.one_way && away.dot(up) <= UPWARD {
            continue;
        }
        found.push(line.hit(id, distance, away, collider.solid));
    }
    found
}

impl Line {
    /// Nothing between two points that are the same.
    fn between(start: Fine2, end: Fine2) -> Option<Line> {
        let length = (end - start).length();
        let part = |part: Fine| part.over(length);
        let way = Fine2::new(part((end - start).x), part((end - start).y));
        (length > Fine::ZERO).then_some(Line { start, way, length })
    }

    /// Boxes with all of the line inside. One around a whole slanted line would have half of a
    /// level in it.
    fn areas(&self) -> impl Iterator<Item = Area> {
        let step = PIECE.max(self.length * Fine::ratio(1, PIECES));
        // More than what is rounded away on such a line.
        let room = self.length * Fine::ratio(1, 1 << 28) + Fine::ratio(1, 1000);
        let room = Fine2::new(room, room);
        let starts = core::iter::successors(Some(Fine::ZERO), move |start| Some(*start + step));
        starts.take_while(|start| *start < self.length).map(move |start| {
            let ends = Area::between(self.at(start), self.at((start + step).min(self.length)));
            Area { low: ends.low - room, high: ends.high + room }
        })
    }

    fn at(&self, distance: Fine) -> Fine2 {
        self.start + self.way * distance
    }

    fn distance_to(&self, point: Fine2) -> Fine {
        let along = (point - self.start).dot(self.way).clamp(Fine::ZERO, self.length);
        (point - self.at(along)).length()
    }

    fn hit(&self, object: EntityId, distance: Fine, away: Fine2, is_solid: bool) -> Hit {
        let at = self.at(distance).to_vec();
        Hit { object, at, away: away.to_vec(), distance: distance.to_fx(), is_solid, cell: None }
    }

    /// The first solid tile of a map.
    fn first_tile(&self, map: &Map) -> Option<Hit> {
        let sheet = map.sheet.filter(|sheet| !sheet.forms.is_empty())?;
        let (size, along) = (map.tile_size(), map.along());
        // As the map sees it, where all tiles are upright.
        let start = (self.start - map.place.position.into()).turned_back(along);
        let line = Line { start, way: self.way.turned_back(along), ..*self };
        if size.x == Fine::ZERO || size.y == Fine::ZERO {
            return None;
        }
        let step = size.x.min(size.y) * Fine::ratio(TILES_AT_ONCE, 1);
        let mut best: Option<(Fine, Cell, Fine2)> = None;
        let mut done = Fine::ZERO;
        // A line over a whole world would be cut into very many pieces without any tile.
        let [low, high] = sheet.grid.room(map.tiles.cells.room()?);
        let room =
            |[x, y]: [i64; 2]| Fine2::new(size.x * Fine::ratio(x, 4), size.y * Fine::ratio(y, 4));
        let last = line.leaves(room(low), room(high))?.min(self.length);
        while done <= last && best.is_none_or(|(distance, ..)| distance > done) {
            let ends = [line.at(done), line.at((done + step).min(last))];
            for (cell, tile) in tiles_between(map, ends) {
                let Some(form) = tile_outline(map, tile) else { continue };
                let form = form.moved(map.middle(cell));
                let Some((distance, away)) = form.first_on(line.start, line.way, line.length)
                else {
                    continue;
                };
                let is_platform = sheet.form(tile.number).is_some_and(|form| form.is_platform());
                let is_open = is_platform && away.y <= UPWARD;
                let is_closer =
                    |(least, at, _): (Fine, Cell, Fine2)| (distance, cell) < (least, at);
                if !is_open && best.is_none_or(is_closer) {
                    best = Some((distance, cell, away));
                }
            }
            done += step;
        }
        let (distance, cell, away) = best?;
        Some(Hit { cell: Some(cell), ..self.hit(map.object, distance, away.turned(along), true) })
    }

    /// How far it is to where the line leaves an upright box for good. Nothing if it never is
    /// in there.
    fn leaves(&self, low: Fine2, high: Fine2) -> Option<Fine> {
        let half = (high - low) * Fine::ratio(1, 2);
        let form = Convex::rect(half).moved(low + half);
        form.first_on(self.start, self.way, self.length)?;
        let back = Fine2::ZERO - self.way;
        let (distance, _) = form.first_on(self.at(self.length), back, self.length)?;
        Some(self.length - distance)
    }
}

/// The tiles in a box around two points of a map, and those around them.
fn tiles_between(map: &Map, ends: [Fine2; 2]) -> impl Iterator<Item = (Cell, Tile)> {
    let (size, grid) = (map.tile_size(), map.grid());
    let [one, other] = ends.map(|at| [at.x.over(size.x), at.y.over(size.y)]);
    let low = [one[0].min(other[0]), one[1].min(other[1])];
    let high = [one[0].max(other[0]), one[1].max(other[1])];
    let (low, high) = if grid == Grid::Square {
        let [low, high] = [low, high].map(|[x, y]| Cell::new(x.floor(), y.floor()));
        (low.beside(-1, -1), high.beside(1, 1))
    } else {
        let quarters = |at: Fine| i64::from((at * Fine::ratio(4, 1)).floor());
        let [low, high] = grid.around(low.map(quarters), high.map(quarters));
        (low.beside(-1, -1), high.beside(1, 1))
    };
    map.tiles.cells.within(low, high)
}

/// The solid part of a tile, seen from its middle, whatever is around it.
pub fn tile_outline(map: &Map, tile: Tile) -> Option<Convex> {
    let form = map.sheet?.form(tile.number)?;
    let half = map.tile_size() * Fine::ratio(1, 2);
    let corners = form.outline(tile, map.grid()).into_iter().map(|[x, y]| {
        Fine2::new(half.x * Fine::ratio(x.into(), 2), half.y * Fine::ratio(y.into(), 2))
    });
    Some(Convex::new(corners.zip(0..), Fine::ZERO))
}
