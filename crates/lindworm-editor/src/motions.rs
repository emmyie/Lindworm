//! Which tiles of a picture move. The file has them as ranges, and here they are changed tile by
//! tile.

use std::collections::BTreeMap;

use lindworm_world::{Fx, Sheet, TileMotion};

/// How a tile moves. See [`TileMotion`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Motion {
    pub frames: i32,
    pub step: i32,
    pub speed: Fx,
}

impl Motion {
    fn of(motion: &TileMotion) -> Motion {
        let TileMotion { frames, step, speed, .. } = *motion;
        Motion { frames, step, speed }
    }

    /// The frames that a tile shows after itself.
    pub fn later(self, tile: i32) -> impl Iterator<Item = i32> {
        (1..self.frames).map(move |frame| tile.saturating_add(frame.saturating_mul(self.step)))
    }
}

/// How a tile moves, if it does.
pub fn motion_of(sheet: &Sheet, tile: i32) -> Option<Motion> {
    let found = sheet.motions.iter().find(|motion| (motion.first..=motion.last).contains(&tile));
    found.map(Motion::of)
}

/// Lets tiles move in this way, or with nothing not any more.
pub fn set_motion(sheet: &mut Sheet, tiles: impl IntoIterator<Item = i32>, motion: Option<Motion>) {
    let mut all: BTreeMap<i32, Motion> = BTreeMap::new();
    for known in &sheet.motions {
        for tile in known.first..=known.last {
            // The first one that names a tile counts.
            all.entry(tile).or_insert(Motion::of(known));
        }
    }
    for tile in tiles {
        match motion {
            Some(motion) => all.insert(tile, motion),
            None => all.remove(&tile),
        };
    }
    sheet.motions.clear();
    for (tile, motion) in all {
        let last = sheet.motions.last_mut();
        if let Some(last) =
            last.filter(|it| it.last.checked_add(1) == Some(tile) && Motion::of(it) == motion)
        {
            last.last = tile;
            continue;
        }
        let Motion { frames, step, speed } = motion;
        sheet.motions.push(TileMotion { first: tile, last: tile, frames, step, speed });
    }
}

/// The highest frame that moving tiles show, if the picture is not cut into that many.
pub fn missing_frame(sheet: &Sheet) -> Option<i32> {
    let highest = |motion: &TileMotion| {
        Motion::of(motion)
            .later(motion.last)
            .last()
            .map_or(motion.last, |last| last.max(motion.last))
    };
    sheet.motions.iter().map(highest).max().filter(|frame| *frame >= sheet.count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_with_the_same_motion_are_written_as_one_range() {
        let mut sheet = Sheet { columns: 8, rows: 4, ..Sheet::new("water.png") };
        let slow = Motion { frames: 4, step: 2, speed: Fx::int(4) };
        let fast = Motion { speed: Fx::int(8), ..slow };
        let ranges = |sheet: &Sheet| -> Vec<(i32, i32, i32)> {
            let motions = sheet.motions.iter();
            motions.map(|it| (it.first, it.last, it.speed.floor())).collect()
        };
        set_motion(&mut sheet, [9, 8, 0, 1, 2], Some(slow));
        assert_eq!(ranges(&sheet), [(0, 2, 4), (8, 9, 4)]);
        set_motion(&mut sheet, [1], Some(fast));
        assert_eq!(ranges(&sheet), [(0, 0, 4), (1, 1, 8), (2, 2, 4), (8, 9, 4)]);
        assert_eq!((motion_of(&sheet, 1), motion_of(&sheet, 3)), (Some(fast), None));
        set_motion(&mut sheet, [1, 8, 9], None);
        assert_eq!(ranges(&sheet), [(0, 0, 4), (2, 2, 4)]);
        assert_eq!(missing_frame(&sheet), None);
        set_motion(&mut sheet, [26], Some(slow));
        assert_eq!(missing_frame(&sheet), Some(32), "there are 32, counted from 0");
    }
}
