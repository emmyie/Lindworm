//! Where the cells of a map of Tiled are, and which cell of ours each of them is.

use lindworm_world::{Cell, Grid};
use serde_json::Value;

use super::{DIAGONAL, SIDEWAYS, THIRD, UPWARDS};
use crate::import::model::{number, text, whole};

/// How a map lies. All lengths are in pixels, from the top left and down.
#[derive(Debug)]
pub struct Layout {
    grid: Grid,
    /// The size of the grid of the map.
    tile: [f64; 2],
    /// The sides of a hexagon along the axis of the rows or columns, 0 for diamonds.
    side: f64,
    /// Whether the even rows or columns are the shifted ones, and not the odd ones.
    even: bool,
    /// The size of the map in tiles, or 0 by 0 for one without an end.
    size: [i64; 2],
    /// Which number of ours the row or column 0 has, so that the right ones are shifted.
    first: i64,
}

impl Layout {
    pub fn of(map: &Value) -> Result<Layout, String> {
        let infinite = crate::import::model::flag(map, "infinite", false);
        let tile = ["tilewidth", "tileheight"].map(|key| number(map, key).unwrap_or(0.0));
        if tile.iter().any(|side| *side < 1.0) {
            return Err("the map does not say how large its tiles are".to_owned());
        }
        let size = ["width", "height"].map(|key| whole(map, key).unwrap_or(0));
        let size = if infinite { [0, 0] } else { size };
        let columns = text(map, "staggeraxis") == "x";
        let grid = match text(map, "orientation") {
            "orthogonal" => Grid::Square,
            "isometric" => Grid::Isometric,
            "hexagonal" if columns => Grid::HexagonColumns,
            "hexagonal" => Grid::HexagonRows,
            "staggered" if !columns => Grid::IsometricRows,
            "staggered" => return Err("diamonds in shifted columns cannot be read".to_owned()),
            other => return Err(format!("maps that are `{other}` cannot be read")),
        };
        let side =
            if grid.is_hexagon() { number(map, "hexsidelength").unwrap_or(0.0) } else { 0.0 };
        let even = text(map, "staggerindex") == "even";
        let mut layout = Layout { grid, tile, side, even, size, first: 0 };
        layout.first = match grid {
            // Our odd rows are the ones further right, and rows count upwards.
            Grid::HexagonRows | Grid::IsometricRows => {
                let last = size[1].saturating_sub(1);
                if (last.rem_euclid(2) == 1) == layout.shifted(0) { last } else { last + 1 }
            }
            // Our odd columns are higher. Those of Tiled that are shifted are lower.
            Grid::HexagonColumns => i64::from(!layout.shifted(0)),
            _ => 0,
        };
        Ok(layout)
    }

    pub fn grid(&self) -> Grid {
        self.grid
    }

    /// How many pixels are one unit of the world.
    pub fn tile_width(&self) -> f64 {
        self.tile[0]
    }

    /// The size of the grid of the map in pixels.
    pub fn tile(&self) -> [f64; 2] {
        self.tile
    }

    pub fn is_isometric(&self) -> bool {
        self.grid == Grid::Isometric
    }

    fn shifted(&self, along: i64) -> bool {
        (along.rem_euclid(2) == 0) == self.even
    }

    /// From one row or column of hexagons or diamonds in rows to the next.
    fn step(&self) -> f64 {
        let along = usize::from(self.grid != Grid::HexagonColumns);
        (self.tile[along] + self.side) / 2.0
    }

    /// Our cell for the tile at this place of Tiled.
    pub fn cell(&self, x: i64, y: i64) -> Cell {
        let height = self.size[1];
        let [x, y] = match self.grid {
            Grid::Square | Grid::Isometric => {
                [x, height.saturating_sub(1).saturating_sub(y)]
            }
            Grid::HexagonRows | Grid::IsometricRows => [x, self.first.saturating_sub(y)],
            Grid::HexagonColumns => {
                [x.saturating_add(self.first), height.saturating_sub(1).saturating_sub(y)]
            }
        };
        let within = |at: i64| at.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
        Cell::new(within(x), within(y))
    }

    /// The size of our cells in units.
    pub fn cell_size(&self) -> [f64; 2] {
        let [width, height] = self.tile;
        // Our hexagons take three quarters of their size from one to the next.
        let [width, height] = match self.grid {
            Grid::HexagonRows => [width, self.step() * 4.0 / 3.0],
            Grid::HexagonColumns => [self.step() * 4.0 / 3.0, height],
            _ => [width, height],
        };
        [width / self.tile[0], height / self.tile[0]]
    }

    /// The middle of a tile of Tiled, in pixels.
    pub fn middle(&self, x: i64, y: i64) -> [f64; 2] {
        let [width, height] = self.tile;
        let [across, down] = [x as f64, y as f64];
        match self.grid {
            Grid::Square => [(across + 0.5) * width, (down + 0.5) * height],
            Grid::Isometric => [
                (across - down) * width / 2.0 + self.size[1] as f64 * width / 2.0,
                (across + down + 1.0) * height / 2.0,
            ],
            Grid::HexagonRows | Grid::IsometricRows => {
                let right = if self.shifted(y) { width / 2.0 } else { 0.0 };
                [across * width + width / 2.0 + right, down * self.step() + height / 2.0]
            }
            Grid::HexagonColumns => {
                let lower = if self.shifted(x) { height / 2.0 } else { 0.0 };
                [across * self.step() + width / 2.0, down * height + height / 2.0 + lower]
            }
        }
    }

    /// How high the whole map is, in pixels.
    fn height(&self) -> f64 {
        let [columns, rows] = self.size.map(|count| count as f64);
        let [_, height] = self.tile;
        if rows == 0.0 {
            return 0.0;
        }
        match self.grid {
            Grid::Square => rows * height,
            Grid::Isometric => (columns + rows) * height / 2.0,
            Grid::HexagonRows | Grid::IsometricRows => rows * self.step() + height - self.step(),
            Grid::HexagonColumns => rows * height + height / 2.0,
        }
    }

    /// Where a place in pixels of the map is in the world.
    pub fn world(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [x / self.tile[0], (self.height() - y) / self.tile[0]]
    }

    /// Where the object of a map has to be, so that its cells are where those of Tiled are.
    pub fn place_of_map(&self) -> [f64; 2] {
        let size = self.cell_size();
        let middle = self.grid.middle(self.cell(0, 0));
        let ours = [0, 1].map(|axis| middle[axis] as f64 * size[axis] / 4.0);
        let theirs = self.world(self.middle(0, 0));
        [theirs[0] - ours[0], theirs[1] - ours[1]]
    }

    /// Where the pixels of an object are on the screen. In an isometric map they are counted
    /// along the sides of the diamonds, both in heights of a tile.
    pub fn on_screen(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        if !self.is_isometric() {
            return [x, y];
        }
        let [width, height] = self.tile;
        let left = self.size[1] as f64 * width / 2.0;
        [(x - y) / height * width / 2.0 + left, (x + y) / 2.0]
    }

    /// How a tile with these flags is mirrored (0 or 1) and then turned.
    pub fn turned(&self, gid: u32) -> [u8; 2] {
        let [sideways, upwards, diagonal, third] =
            [SIDEWAYS, UPWARDS, DIAGONAL, THIRD].map(|flag| gid & flag != 0);
        if self.grid.is_hexagon() {
            // First mirrored, then turned clockwise by 60 and by 120 degrees. Mirroring up
            // and down is mirroring to the sides and half a turn.
            let clockwise = u8::from(diagonal) + 2 * u8::from(third);
            let turns = (u8::from(upwards) * 3 + 6 - clockwise % 6) % 6;
            return [u8::from(sideways != upwards), turns];
        }
        // First along the diagonal, then to the sides, then up and down.
        let [flip, turns] = match [sideways, upwards, diagonal] {
            [false, false, false] => [0, 0],
            [true, false, false] => [1, 0],
            [false, true, false] => [1, 2],
            [true, true, false] => [0, 2],
            [false, false, true] => [1, 1],
            [true, false, true] => [0, 3],
            [false, true, true] => [0, 1],
            [true, true, true] => [1, 3],
        };
        [flip, turns]
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Every tile of a map has to be where Tiled shows it, in every way that maps can lie.
    #[test]
    fn our_cells_are_where_the_tiles_of_tiled_are() {
        let ways = [
            ("orthogonal", "y", "odd", 0),
            ("isometric", "y", "odd", 0),
            ("hexagonal", "y", "odd", 8),
            ("hexagonal", "y", "even", 8),
            ("hexagonal", "x", "odd", 16),
            ("hexagonal", "x", "even", 16),
            ("staggered", "y", "odd", 0),
            ("staggered", "y", "even", 0),
        ];
        for (orientation, axis, index, side) in ways {
            // Heights that are odd and even, as they decide which rows are shifted.
            for (width, height) in [(6, 5), (5, 6), (0, 0)] {
                let map = json!({
                    "orientation": orientation, "staggeraxis": axis, "staggerindex": index,
                    "hexsidelength": side, "width": width, "height": height,
                    "infinite": width == 0, "tilewidth": 32, "tileheight": 24,
                });
                let layout = Layout::of(&map).unwrap();
                let place = layout.place_of_map();
                let size = layout.cell_size();
                for x in -2..6 {
                    for y in -2..6 {
                        let middle = layout.grid().middle(layout.cell(x, y));
                        let ours =
                            [0, 1].map(|axis| place[axis] + middle[axis] as f64 * size[axis] / 4.0);
                        let theirs = layout.world(layout.middle(x, y));
                        let way = (ours[0] - theirs[0]).hypot(ours[1] - theirs[1]);
                        let about = format!("{orientation} {axis} {index} {width}x{height}");
                        assert!(way < 1e-9, "{about}: tile {x} {y}: {ours:?} and {theirs:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn flags_turn_a_tile_as_tiled_draws_it() {
        let layout = Layout::of(&json!({
            "orientation": "orthogonal", "width": 1, "height": 1,
            "tilewidth": 8, "tileheight": 8,
        }));
        let layout = layout.unwrap();
        // The four corners of a tile, as x and y from its middle with y up.
        let corners = [[-1, 1], [1, 1], [1, -1], [-1, -1]];
        for flags in 0..8_u32 {
            let [flip, turns] = layout.turned(flags << 29);
            for [x, y] in corners {
                // Tiled, in its picture where y goes down: the diagonal, then the two axes.
                let (mut theirs_x, mut theirs_y) = (x, -y);
                if flags & 1 != 0 {
                    std::mem::swap(&mut theirs_x, &mut theirs_y);
                }
                if flags & 4 != 0 {
                    theirs_x = -theirs_x;
                }
                if flags & 2 != 0 {
                    theirs_y = -theirs_y;
                }
                let (mut ours_x, mut ours_y) = (if flip == 1 { -x } else { x }, y);
                for _ in 0..turns {
                    (ours_x, ours_y) = (-ours_y, ours_x);
                }
                assert_eq!((ours_x, ours_y), (theirs_x, -theirs_y), "flags {flags:03b}");
            }
        }
    }
}
