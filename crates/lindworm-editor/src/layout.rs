//! Which tiles of a picture belong to a kind, and how such tiles are often laid out.

use lindworm_world::{Joints, Sheet};

/// A block of tiles in a picture whose places say where the kind goes on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Three,
    Four,
    Inside,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Three, Layout::Four, Layout::Inside];

    pub fn name(self) -> &'static str {
        match self {
            Layout::Three => "3x3",
            Layout::Four => "4x4",
            Layout::Inside => "inside",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Layout::Three => "Corners, sides and the middle of a block",
            Layout::Four => "Like 3x3, with thin walls in the last column and row",
            Layout::Inside => "2x2 tiles with the corners that go inward",
        }
    }

    fn side(self) -> i32 {
        match self {
            Layout::Three => 3,
            Layout::Four => 4,
            Layout::Inside => 2,
        }
    }

    pub fn fits(self, sheet: &Sheet) -> bool {
        sheet.columns >= self.side() && sheet.rows >= self.side()
    }

    /// Where the tile goes on that is this far to the right and down in the block.
    fn joints(self, [column, row]: [i32; 2]) -> Joints {
        if self == Layout::Inside {
            // The upper left one is where a hole begins, to the right and below.
            let hole = [if column == 0 { 1 } else { -1 }, if row == 0 { -1 } else { 1 }];
            return Joints::new(|place| place != hole);
        }
        // The last column and row of four stand alone in that direction.
        let goes_on = |place: i32, way: i32| match (place, way) {
            (3, way) => way == 0,
            (place, way) => (0..3).contains(&(place + way)),
        };
        Joints::new(|[x, y]| goes_on(column, x) && goes_on(row, -y))
    }

    /// The tiles of the block that begins at `first`, its upper left one. It moves back
    /// into the picture if it would not fit there.
    pub fn tiles(self, sheet: &Sheet, first: i32) -> Vec<(i32, Joints)> {
        let side = self.side();
        let column = (first % sheet.columns).min(sheet.columns - side);
        let row = (first / sheet.columns).min(sheet.rows - side);
        let places = (0..side).flat_map(|y| (0..side).map(move |x| [x, y]));
        let tile = |[x, y]: [i32; 2]| (row + y) * sheet.columns + column + x;
        places.map(|place| (tile(place), self.joints(place))).collect()
    }
}

/// Puts a tile into a kind, and takes it out of the others.
pub fn set_joints(sheet: &mut Sheet, kind: usize, tile: i32, joints: Joints) {
    remove(sheet, tile);
    let Some(kind) = sheet.kinds.get_mut(kind) else { return };
    kind.tiles.push((tile, joints));
    kind.tiles.sort_by_key(|(number, _)| *number);
}

/// Takes a tile out of its kind.
pub fn remove(sheet: &mut Sheet, tile: i32) {
    for kind in &mut sheet.kinds {
        kind.tiles.retain(|(number, _)| *number != tile);
    }
}

/// Says whether a tile goes on at one place around it. 0, 0 stands for the tile itself.
pub fn mark(sheet: &mut Sheet, kind: usize, tile: i32, place: [i32; 2], adds: bool) {
    if !adds && place == [0, 0] {
        return remove(sheet, tile);
    }
    let old = sheet.kinds.get(kind).and_then(|kind| kind.joints(tile)).unwrap_or_default();
    let new = Joints::new(|other| if other == place { adds } else { old.has(other) });
    set_joints(sheet, kind, tile, new);
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Cell, Cells, Paint, TileKind, paint};

    use super::*;

    fn sheet() -> Sheet {
        let kind = |name: &str| TileKind { name: name.to_owned(), tiles: Vec::new() };
        let kinds = vec![kind("wall"), kind("lake")];
        Sheet { columns: 4, rows: 4, kinds, ..Sheet::new("land.png") }
    }

    fn painted(sheet: &Sheet, cells: impl Iterator<Item = [i32; 2]>) -> String {
        let mut map = Cells::default();
        let paints: Vec<_> = cells.map(|[x, y]| (Cell::new(x, y), Paint::from("wall"))).collect();
        paint(&mut map, Some(sheet), &paints).unwrap();
        map.write()
    }

    /// A block that is painted with the kind looks like the block in the picture.
    #[test]
    fn layouts_give_every_tile_its_place() {
        for layout in [Layout::Three, Layout::Four] {
            let mut sheet = sheet();
            for (tile, joints) in layout.tiles(&sheet, 0) {
                set_joints(&mut sheet, 0, tile, joints);
            }
            let block = painted(&sheet, (0..9).map(|place| [place % 3, place / 3]));
            assert_eq!(block, "\n0 2 0 1 2\n0 1 4 5 6\n0 0 8 9 10", "{layout:?}");
            if layout == Layout::Four {
                assert_eq!(painted(&sheet, [[0, 0]].into_iter()), "\n0 0 15");
                assert_eq!(painted(&sheet, [[0, 0], [0, 1]].into_iter()), "\n0 1 3\n0 0 11");
            }
        }
    }

    #[test]
    fn inner_corners_miss_one_corner_each() {
        let tiles = Layout::Inside.tiles(&sheet(), 15);
        let tiles: Vec<_> = tiles.iter().map(|(tile, joints)| (*tile, joints.write())).collect();
        let wanted =
            [(10, "### ### ##."), (11, "### ### .##"), (14, "##. ### ###"), (15, ".## ### ###")];
        assert_eq!(tiles, wanted.map(|(tile, joints)| (tile, joints.to_owned())));
    }

    #[test]
    fn a_tile_has_only_one_kind() {
        let mut sheet = sheet();
        mark(&mut sheet, 0, 4, [1, 0], true);
        assert_eq!(sheet.kinds[0].joints(4), Joints::parse("... .## ..."));
        mark(&mut sheet, 1, 4, [0, 0], true);
        assert_eq!((sheet.kinds[0].joints(4), sheet.kinds[1].joints(4)), (None, Some(Joints(0))));
        mark(&mut sheet, 1, 4, [0, 0], false);
        assert_eq!(sheet.kinds[1].joints(4), None);
    }
}
