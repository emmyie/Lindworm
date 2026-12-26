//! Maps go from a game to the editor in full only once. After that, only what changed goes, so
//! that a large map costs as little as a small one while it stays the same. The game packs each
//! picture that it sends, and the editor puts it together again. Both keep the same maps.

use std::collections::BTreeMap;

use lindworm_world::{Cell, Cells};

use crate::{DrawnLook, Scenery};

/// What was in the last picture of each map, by the view and the object.
#[derive(Default)]
pub struct Maps(BTreeMap<(u32, u64), Cells>);

impl Maps {
    /// Leaves out of a picture what was in the last one.
    pub fn pack(&mut self, views: &mut [Scenery]) {
        self.take(views, |last, map, gone| {
            let full = map.clone();
            if let Some(last) = last {
                let (changed, left) = full.changed_since(last);
                (*map, *gone) = (changed, Some(left.iter().map(|cell| [cell.x, cell.y]).collect()));
            }
            full
        });
    }

    /// Puts a picture that [`Maps::pack`] made together again.
    pub fn unpack(&mut self, views: &mut [Scenery]) {
        self.take(views, |last, map, gone| {
            if let Some(gone) = gone.take() {
                let mut full = last.cloned().unwrap_or_default();
                let gone: Vec<Cell> = gone.iter().map(|[x, y]| Cell::new(*x, *y)).collect();
                full.apply(map, &gone);
                *map = full;
            }
            map.clone()
        });
    }

    /// Goes through the maps of a picture, and keeps what `turn` returns for each.
    fn take(
        &mut self,
        views: &mut [Scenery],
        turn: impl Fn(Option<&Cells>, &mut Cells, &mut Option<Vec<[i32; 2]>>) -> Cells,
    ) {
        let mut kept = BTreeMap::new();
        for (view, scenery) in (0..).zip(views) {
            for item in &mut scenery.items {
                let DrawnLook::Tiles(map) = &mut item.look else { continue };
                let key = (view, item.object);
                let full = turn(self.0.get(&key), &mut map.cells, &mut map.gone);
                kept.insert(key, full);
            }
        }
        self.0 = kept;
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::Tile;

    use super::*;
    use crate::{Drawn, FrameInfo, MapInfo};

    fn picture(cells: &Cells) -> Vec<Scenery> {
        let map = MapInfo {
            frame: FrameInfo::default(),
            cells: cells.clone(),
            gone: None,
            swaps: Vec::new(),
            grid: Default::default(),
            ground: None,
            by_row: false,
            start: [0; 2],
        };
        let item = Drawn {
            object: 7,
            center: [0.0; 2],
            angle: 0.0,
            half: [0.5; 2],
            color: [255; 4],
            glow: 0.0,
            look: DrawnLook::Tiles(map),
            area: None,
            repeat: [0.0; 2],
        };
        vec![Scenery { items: vec![item], ..Scenery::default() }]
    }

    fn map_of(views: &[Scenery]) -> &MapInfo {
        let DrawnLook::Tiles(map) = &views[0].items[0].look else { panic!("a map") };
        map
    }

    #[test]
    fn only_what_changed_goes_through_and_comes_out_whole() {
        let (mut game, mut editor) = (Maps::default(), Maps::default());
        let mut cells = Cells::default();
        for x in [0, 100, 200] {
            cells.set(Cell::new(x, 0), Some(Tile::new(1)));
        }
        let send = |game: &mut Maps, editor: &mut Maps, cells: &Cells| {
            let mut views = picture(cells);
            game.pack(&mut views);
            let sent = map_of(&views).cells.count_chunks();
            editor.unpack(&mut views);
            assert_eq!(map_of(&views).cells, *cells);
            assert!(map_of(&views).gone.is_none());
            sent
        };
        assert_eq!(send(&mut game, &mut editor, &cells), 3);
        assert_eq!(send(&mut game, &mut editor, &cells), 0);
        cells.set(Cell::new(100, 3), Some(Tile::new(2)));
        cells.set(Cell::new(200, 0), None);
        cells.set(Cell::new(300, 0), Some(Tile::new(1)));
        assert_eq!(send(&mut game, &mut editor, &cells), 2);
    }
}
