use std::cell::{RefCell, RefMut};
use std::collections::BTreeMap;
use std::io::Cursor;

use lindworm_draw::{Atlas, Color, OWN_TEXTURE, PictureTextures, Shape, Spot};
use lindworm_link::{Drawn, FrameInfo};

use crate::charts::Charts;
use crate::fields::Fields;
use lindworm_world::{Grid, Tile};

/// Red, green, blue and opacity.
const DEPTH: u32 = 4;
const FIRST_SIZE: u32 = 512;
/// Pictures start at multiples of this in the atlas, so that the frames of most sheets fit the
/// pixels of its smaller copies.
const ALIGNED: u32 = 16;
/// The size of each atlas once there is more than one. Nearly every graphics card can hold
/// this much.
const PAGE_SIZE: u32 = 4096;
/// No picture may have more pixels than this along a side. It is the most that graphics
/// cards hold today.
pub const LARGEST_SIDE: u32 = 32_768;
/// Marks a picture that is missing or broken.
const MISSING: Color = Color::hex(0xFF_4F_D8);

/// The pictures of a game, ready to be drawn.
pub struct Pictures {
    textures: PictureTextures,
    loaded: BTreeMap<String, Loaded>,
    /// Whether the textures are to be filled anew.
    must_arrange: bool,
    /// Small pictures of parts of maps, which are made while they are drawn.
    charts: RefCell<Charts>,
    /// Which tile is in each place of what can be seen of maps.
    fields: RefCell<Fields>,
}

/// Where and how a tile is shown.
#[derive(Clone, Copy, Debug)]
pub struct TileLook {
    pub center: [f32; 2],
    /// Half the width and height of its cell.
    pub half: [f32; 2],
    /// In radians, counterclockwise.
    pub angle: f32,
    pub color: Color,
    pub grid: Grid,
    /// The part of the tile that lies in the cell, as in [`MapInfo`](lindworm_link::MapInfo).
    pub ground: Option<[i32; 4]>,
}

/// Where the middle of a picture is, seen from the middle of its cell, and half of its width and
/// height. `size` is that of the picture in pixels, and `half` half of that of the cell.
fn placed(ground: Option<[i32; 4]>, size: [u32; 2], half: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let Some([left, bottom, width, height]) = ground else { return ([0.0; 2], half) };
    let size = size.map(|side| side as f32);
    let (start, ground) = ([left as f32, bottom as f32], [width.max(1), height.max(1)]);
    let point = [0, 1].map(|axis| 2.0 * half[axis] / ground[axis] as f32);
    let middle = [0, 1].map(|axis| start[axis] + ground[axis] as f32 / 2.0);
    let way = [0, 1].map(|axis| (size[axis] / 2.0 - middle[axis]) * point[axis]);
    (way, [0, 1].map(|axis| size[axis] / 2.0 * point[axis]))
}

struct Loaded {
    /// Width and height.
    size: [u32; 2],
    /// Its colors, until they are in the textures. Keeping them in two places would take
    /// twice the memory.
    waiting: Option<Vec<u8>>,
    /// Nothing until it has a place.
    spot: Option<Spot>,
}

/// A decoded picture. The colors are already multiplied with the opacity, so that
/// they can be blended.
pub(crate) struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Which pixels of a frame can be seen, row by row from the top.
pub struct Seen {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<bool>,
}

impl Seen {
    /// Nothing outside of the frame is.
    pub fn is_in(&self, x: i32, y: i32) -> bool {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else { return false };
        x < self.width && y < self.height && self.pixels[y * self.width + x]
    }
}

impl Default for Pictures {
    fn default() -> Pictures {
        let textures = PictureTextures { pages: vec![page(FIRST_SIZE)], own: Vec::new() };
        let (charts, fields) = Default::default();
        Pictures { textures, loaded: BTreeMap::new(), must_arrange: false, charts, fields }
    }
}

impl Pictures {
    /// Adds a PNG file, or replaces the one of that name. Call
    /// [`arrange`](Self::arrange) after all of them.
    ///
    /// # Errors
    ///
    /// If it is no PNG file, or if it is too large. A picture that had the name
    /// before is then still shown.
    pub fn add(&mut self, name: &str, file: &[u8]) -> Result<(), String> {
        let Image { width, height, pixels } = Image::read(file)?;
        let new = Loaded { size: [width, height], waiting: Some(pixels), spot: None };
        let old = self.loaded.insert(name.to_owned(), new);
        self.charts.get_mut().clear();
        // An atlas cannot give space back, so a replaced picture starts them over.
        self.must_arrange |= old.is_some() || !self.place(name);
        if !self.must_arrange
            && let Some(loaded) = self.loaded.get_mut(name)
        {
            loaded.waiting = None;
        }
        Ok(())
    }

    pub fn remove(&mut self, name: &str) {
        self.must_arrange |= self.loaded.remove(name).is_some();
        self.charts.get_mut().clear();
    }

    /// Finds a place for all pictures, after some were replaced or removed, or when they
    /// do not fit any more.
    pub fn arrange(&mut self) {
        if std::mem::take(&mut self.must_arrange) {
            self.place_all();
            self.charts.get_mut().clear();
        }
    }

    /// Width and height in pixels.
    pub fn size(&self, name: &str) -> Option<[u32; 2]> {
        self.loaded.get(name).map(|loaded| loaded.size)
    }

    /// One row of a picture, counted from its top.
    fn row<'a>(&'a self, loaded: &'a Loaded, row: u32) -> &'a [u8] {
        let [width, _] = loaded.size;
        match (&loaded.waiting, loaded.spot) {
            (Some(pixels), _) => {
                let line = width as usize * 4;
                &pixels[row as usize * line..][..line]
            }
            (None, Some(spot)) => self.textures.row(spot, row),
            (None, None) => unreachable!("a picture without a place keeps its colors"),
        }
    }

    /// Which pixels of a frame are at least half as strong as they can be.
    pub fn seen(&self, frame: &FrameInfo) -> Option<Seen> {
        let loaded = self.loaded.get(&frame.picture)?;
        let [width, height] = loaded.size;
        let whole = Spot { left: 0, top: 0, width, height, page: 0 };
        let spot = part(whole, frame, frame.number)?;
        let pixels = (spot.top..spot.top + spot.height).flat_map(|row| {
            let line = &self.row(loaded, row)[(spot.left * DEPTH) as usize..];
            let alpha = line[..(spot.width * DEPTH) as usize].as_chunks::<4>().0;
            alpha.iter().map(|pixel| pixel[3] >= 128)
        });
        let pixels = pixels.collect();
        Some(Seen { width: spot.width as usize, height: spot.height as usize, pixels })
    }

    /// What the pictures are drawn from.
    pub fn textures(&mut self) -> &mut PictureTextures {
        &mut self.textures
    }

    /// The small pictures of parts of maps, if there are any yet.
    pub fn charts_atlas(&mut self) -> Option<&mut Atlas> {
        self.charts.get_mut().atlas()
    }

    /// Call this before the views of each new picture are drawn, into an area that has this many
    /// pixels of the screen per unit.
    pub fn begin_frame(&self, scale: f32) {
        self.charts.borrow_mut().begin(scale);
        self.fields.borrow_mut().begin();
    }

    pub(crate) fn charts(&self) -> RefMut<'_, Charts> {
        self.charts.borrow_mut()
    }

    pub(crate) fn fields(&self) -> RefMut<'_, Fields> {
        self.fields.borrow_mut()
    }

    /// The mean color of all pixels of a frame, which are multiplied with their opacity.
    pub(crate) fn mean(&self, frame: &FrameInfo, number: i32) -> [u8; 4] {
        let Some(loaded) = self.loaded.get(&frame.picture) else {
            // As strong as the box that is shown for a tile without a picture.
            let Color([r, g, b, _]) = MISSING;
            return [r / 4, g / 4, b / 4, 64];
        };
        let [width, height] = loaded.size;
        let whole = Spot { left: 0, top: 0, width, height, page: 0 };
        let Some(spot) = part(whole, frame, number) else { return [0; 4] };
        let mut sum = [0u64; 4];
        for row in spot.top..spot.top + spot.height {
            let line = &self.row(loaded, row)[(spot.left * DEPTH) as usize..];
            for pixel in line[..(spot.width * DEPTH) as usize].as_chunks::<4>().0 {
                sum = std::array::from_fn(|part| sum[part] + u64::from(pixel[part]));
            }
        }
        let count = u64::from(spot.width * spot.height).max(1);
        sum.map(|part| ((part + count / 2) / count) as u8)
    }

    /// Gives a picture a place. No if the only atlas is still too small for it.
    fn place(&mut self, name: &str) -> bool {
        let Some(loaded) = self.loaded.get_mut(name) else { return false };
        let Some(pixels) = &loaded.waiting else { return true };
        loaded.spot = place_in(&mut self.textures, loaded.size, pixels);
        loaded.spot.is_some()
    }

    /// Lets the colors of all pictures with a place be in the textures alone.
    fn forget_colors(&mut self) {
        for loaded in self.loaded.values_mut() {
            if loaded.spot.is_some() {
                loaded.waiting = None;
            }
        }
    }

    /// Takes the colors of all pictures out of the textures again.
    fn take_back_colors(&mut self) {
        let textures = &self.textures;
        for loaded in self.loaded.values_mut().filter(|loaded| loaded.waiting.is_none()) {
            let Some(spot) = loaded.spot.take() else { continue };
            let rows = (0..spot.height).flat_map(|row| textures.row(spot, row));
            loaded.waiting = Some(rows.copied().collect());
        }
    }

    /// Fills new textures: one atlas that is just large enough, or as many of the
    /// largest ones as are needed.
    fn place_all(&mut self) {
        self.take_back_colors();
        let mut names: Vec<String> = self.loaded.keys().cloned().collect();
        // Rows of similar height waste the least space.
        names.sort_by_key(|name| std::cmp::Reverse(self.loaded[name].size[1]));
        let mut size = FIRST_SIZE;
        loop {
            self.textures = PictureTextures { pages: vec![page(size)], own: Vec::new() };
            if names.iter().all(|name| self.place(name)) {
                self.forget_colors();
                return;
            }
            size *= 2;
        }
    }

    /// Where a frame is in the textures. Nothing if there is nothing to show.
    pub fn spot(&self, frame: &FrameInfo) -> Option<Spot> {
        self.spot_of(frame, frame.number)
    }

    /// The same for another frame of the picture.
    fn spot_of(&self, frame: &FrameInfo, number: i32) -> Option<Spot> {
        let spot = self.loaded.get(&frame.picture)?.spot?;
        part(spot, frame, number)
    }

    /// The shape that shows a tile of a map, with its middle at `center` in the world.
    pub fn tile(&self, item: TileLook, frame: &FrameInfo, tile: Tile) -> Shape {
        let TileLook { center, half, angle, color, grid, ground } = item;
        let turn = std::f32::consts::TAU / f32::from(grid.turns());
        let angle = angle + f32::from(tile.turns) * turn;
        // A tile that lies on its side has its own width along the height of the cell.
        let is_lying = grid.turns() == 4 && tile.turns % 2 == 1;
        let half = if is_lying { [half[1], half[0]] } else { half };
        let Some(spot) = self.spot_of(frame, tile.number) else {
            let width = half[0].min(half[1]) * 0.15;
            return Shape::rect(center, half, MISSING.opacity(0.25))
                .bordered(width, MISSING)
                .turned(angle);
        };
        let ([mut x, y], half) = placed(ground, [spot.width, spot.height], half);
        if tile.flip {
            x = -x;
        }
        let half = [if tile.flip { -half[0] } else { half[0] }, half[1]];
        let shape = Shape::tile(center, half, spot, frame.smooth, color);
        let shape = shape.sharp_when_small(frame.sharp_when_small).turned(angle);
        // The middle of the picture, from that of the cell, turns with the tile.
        let [cosine, sine] = shape.turn;
        let center = [center[0] + x * cosine - y * sine, center[1] + x * sine + y * cosine];
        Shape { center, ..shape }
    }

    /// How far the picture of a tile can reach from the middle of its cell, however it is turned,
    /// if this is half the width and height of the cell.
    pub fn tile_reach(&self, frame: &FrameInfo, ground: Option<[i32; 4]>, half: [f32; 2]) -> f32 {
        let size = self.spot_of(frame, 0).map(|spot| [spot.width, spot.height]);
        let reach = |half: [f32; 2]| {
            let ([x, y], half) = placed(ground, size.unwrap_or([1, 1]), half);
            (x.abs() + half[0]).hypot(y.abs() + half[1])
        };
        // One that lies on its side is stretched the other way.
        reach(half).max(reach([half[1], half[0]]))
    }

    /// The nine shapes that show a sprite whose corners keep their form. Nothing if its
    /// picture is stretched as a whole.
    pub(crate) fn stretched(&self, item: &Drawn, frame: &FrameInfo) -> Option<[Shape; 9]> {
        let spot = self.spot(frame).filter(|_| frame.edge > 0)?;
        // There is always something between the two sides.
        let most = spot.width.min(spot.height).saturating_sub(1) / 2;
        let edge = (frame.edge as u32).min(most);
        let size = frame.edge_size.min(item.half[0]).min(item.half[1]);
        let pixels = |start: u32, length: u32| {
            [(start, edge), (start + edge, length - 2 * edge), (start + length - edge, edge)]
        };
        let [columns, rows] = [pixels(spot.left, spot.width), pixels(spot.top, spot.height)];
        // The middle of each part and half of its length, from the left or from the top.
        let places = |half: f32| {
            let side = half - size / 2.0;
            [(-side, size / 2.0), (0.0, half - size), (side, size / 2.0)]
        };
        let [across, down] = item.half.map(places);
        let (sine, cosine) = item.angle.sin_cos();
        Some(std::array::from_fn(|at| {
            let (column, row) = (at % 3, at / 3);
            let ((x, half_width), (y, half_height)) = (across[column], down[row]);
            let center =
                [item.center[0] + x * cosine + y * sine, item.center[1] + x * sine - y * cosine];
            // In a mirror, the right side is on the left.
            let (left, width) = columns[if frame.flip { 2 - column } else { column }];
            let half = [if frame.flip { -half_width } else { half_width }, half_height];
            let (top, height) = rows[row];
            let spot = Spot { left, top, width, height, page: spot.page };
            let shape = Shape::tile(center, half, spot, frame.smooth, Color(item.color));
            shape.sharp_when_small(frame.sharp_when_small).turned(item.angle)
        }))
    }

    /// The shape that shows a sprite.
    pub(crate) fn shape(&self, item: &Drawn, frame: &FrameInfo) -> Shape {
        let Some(spot) = self.spot(frame) else {
            let width = item.half[0].min(item.half[1]) * 0.15;
            return Shape::rect(item.center, item.half, MISSING.opacity(0.25))
                .bordered(width, MISSING)
                .turned(item.angle);
        };
        // A picture with a negative width is mirrored.
        let half = [if frame.flip { -item.half[0] } else { item.half[0] }, item.half[1]];
        let shape = Shape::picture(item.center, half, spot, frame.smooth, Color(item.color));
        shape.sharp_when_small(frame.sharp_when_small).turned(item.angle)
    }
}

fn page(size: u32) -> Atlas {
    Atlas::new(size, DEPTH).aligned(ALIGNED)
}

/// Puts a picture where it fits: into an atlas, or into a texture of its own if it is too
/// large for one. Nothing if the only atlas is to be larger first.
fn place_in(textures: &mut PictureTextures, size: [u32; 2], pixels: &[u8]) -> Option<Spot> {
    let [width, height] = &size;
    // Each also needs an empty pixel after it.
    if *width >= PAGE_SIZE || *height >= PAGE_SIZE {
        return Some(textures.add_own([*width, *height], pixels));
    }
    for (number, page) in (0..).zip(&mut textures.pages) {
        if let Some(spot) = page.add(*width, *height, pixels) {
            return Some(Spot { page: number, ..spot });
        }
    }
    if textures.pages.last().is_some_and(|page| page.size() < PAGE_SIZE) {
        return None;
    }
    // The graphics card cannot put more than these together.
    if textures.pages.len() >= usize::from(OWN_TEXTURE) {
        return Some(textures.add_own([*width, *height], pixels));
    }
    let number = textures.pages.len() as u16;
    let mut next = page(PAGE_SIZE);
    let spot = next.add(*width, *height, pixels)?;
    textures.pages.push(next);
    Some(Spot { page: number, ..spot })
}

/// Where the first frame of an image is that is cut into this many.
pub(crate) fn frame_of(image: &Image, columns: i32, rows: i32) -> Option<Spot> {
    let picture = String::new();
    let frame = FrameInfo { picture, columns, rows, number: 0, ..FrameInfo::default() };
    let whole = Spot { left: 0, top: 0, width: image.width, height: image.height, page: 0 };
    part(whole, &frame, 0)
}

/// Where one frame is. Nothing if the picture has fewer pixels than frames.
fn part(spot: Spot, frame: &FrameInfo, number: i32) -> Option<Spot> {
    let count = |value: i32| u32::try_from(value).unwrap_or(1).max(1);
    let (columns, rows) = (count(frame.columns), count(frame.rows));
    let (width, height) = (spot.width / columns, spot.height / rows);
    if width == 0 || height == 0 {
        return None;
    }
    // A number that is too high starts over, so that there is always something.
    // There are no more frames than pixels, which an `i32` can count.
    let number = number.rem_euclid((columns * rows) as i32) as u32;
    Some(Spot {
        left: spot.left + number % columns * width,
        top: spot.top + number / columns * height,
        width,
        height,
        page: spot.page,
    })
}

impl Image {
    pub fn read(file: &[u8]) -> Result<Image, String> {
        let problem = |error: png::DecodingError| format!("it is no PNG file: {error}");
        let mut decoder = png::Decoder::new(Cursor::new(file));
        // Eight bits for each part, and always with opacity.
        let color8 = png::Transformations::normalize_to_color8();
        decoder.set_transformations(color8 | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().map_err(problem)?;
        // Before it needs any memory.
        let (width, height) = (reader.info().width, reader.info().height);
        if width > LARGEST_SIDE || height > LARGEST_SIDE {
            let most = LARGEST_SIDE;
            return Err(format!("it has {width} x {height} pixels, and only {most} x {most} fit"));
        }
        let size = reader.output_buffer_size().ok_or("it is too large")?;
        let mut read = vec![0; size];
        let info = reader.next_frame(&mut read).map_err(problem)?;
        read.truncate(info.buffer_size());
        let pixels: Vec<[u8; 4]> = match info.color_type {
            png::ColorType::GrayscaleAlpha => {
                read.as_chunks().0.iter().map(|&[gray, alpha]| [gray, gray, gray, alpha]).collect()
            }
            png::ColorType::Rgba => read.as_chunks().0.to_vec(),
            _ => return Err("its colors cannot be read".to_owned()),
        };
        let pixels = pixels.into_iter().flat_map(multiplied).collect();
        Ok(Image { width: info.width, height: info.height, pixels })
    }
}

fn multiplied([red, green, blue, alpha]: [u8; 4]) -> [u8; 4] {
    let part = |color: u8| (u16::from(color) * u16::from(alpha)).div_ceil(255) as u8;
    [part(red), part(green), part(blue), alpha]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture in which every pixel has the same color.
    fn png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        png_of(width, height, png::ColorType::Rgba, &color)
    }

    fn png_of(width: u32, height: u32, kind: png::ColorType, color: &[u8]) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, height);
        encoder.set_color(kind);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&color.repeat((width * height) as usize)).unwrap();
        writer.finish().unwrap();
        file
    }

    fn frame(columns: i32, rows: i32, number: i32) -> FrameInfo {
        let picture = "a.png".to_owned();
        FrameInfo { picture, columns, rows, number, ..FrameInfo::default() }
    }

    #[test]
    fn the_corners_of_a_panel_keep_their_form() {
        let mut pictures = Pictures::default();
        pictures.add("a.png", &png(12, 12, [255; 4])).unwrap();
        let spot = pictures.spot(&frame(1, 1, 0)).unwrap();
        let item = |half: [f32; 2], angle: f32| {
            let look = lindworm_link::DrawnLook::Text(Default::default());
            Drawn {
                object: 0,
                center: [5.0, 0.0],
                angle,
                half,
                color: [255; 4],
                glow: 0.0,
                look,
                area: None,
                repeat: [0.0; 2],
                stays: false,
            }
        };
        let panel = FrameInfo { edge: 3, edge_size: 0.5, ..frame(1, 1, 0) };
        let parts = pictures.stretched(&item([4.0, 2.0], 0.0), &panel).unwrap();
        assert_eq!((parts[0].center, parts[0].half), ([1.25, 1.75], [0.25, 0.25]));
        assert_eq!((parts[5].center, parts[5].half), ([8.75, 0.0], [0.25, 1.5]));
        assert_eq!((parts[4].center, parts[4].half), ([5.0, 0.0], [3.5, 1.5]));
        let pixels = |part: &Shape| [part.spot[0] - spot.left as f32, part.spot[2]];
        assert_eq!([0, 1, 2].map(|at| pixels(&parts[at])), [[0.0, 3.0], [3.0, 6.0], [9.0, 3.0]]);

        // The upper left corner of a panel that is turned to the left is below on the left.
        let quarter = std::f32::consts::FRAC_PI_2;
        let turned = pictures.stretched(&item([4.0, 2.0], quarter), &panel).unwrap();
        let [x, y] = turned[0].center;
        assert!((x - 3.25).abs() < 0.001 && (y + 3.75).abs() < 0.001, "{x} {y}");
        let mirror = FrameInfo { flip: true, ..panel.clone() };
        let mirrored = pictures.stretched(&item([4.0, 2.0], 0.0), &mirror).unwrap();
        assert_eq!((pixels(&mirrored[0]), mirrored[0].half), ([9.0, 3.0], [-0.25, 0.25]));

        // One that is smaller than its corners, and one with more edge than pixels.
        let small = pictures.stretched(&item([0.2, 0.1], 0.0), &panel).unwrap();
        assert_eq!((small[0].half, small[4].half), ([0.05, 0.05], [0.1, 0.0]));
        let wide = FrameInfo { edge: 100, ..panel };
        assert_eq!(
            pixels(&pictures.stretched(&item([4.0; 2], 0.0), &wide).unwrap()[1]),
            [5.0, 2.0]
        );
        assert!(pictures.stretched(&item([4.0; 2], 0.0), &frame(1, 1, 0)).is_none());
    }

    /// A tree of 32 x 48 pixels that stands on a diamond of 32 x 16 at its foot.
    #[test]
    fn a_tile_stands_on_its_ground() {
        let mut pictures = Pictures::default();
        pictures.add("a.png", &png(32, 48, [255; 4])).unwrap();
        let look = |ground| TileLook {
            center: [10.0, 5.0],
            half: [1.0, 0.5],
            angle: 0.0,
            color: Color::hex(0xff_ff_ff),
            grid: Grid::Isometric,
            ground,
        };
        let tile = |ground, tile| pictures.tile(look(ground), &frame(1, 1, 0), tile);
        let whole = tile(None, Tile::new(0));
        assert_eq!((whole.center, whole.half), ([10.0, 5.0], [1.0, 0.5]));
        let tree = tile(Some([0, 0, 32, 16]), Tile::new(0));
        assert_eq!((tree.center, tree.half), ([10.0, 6.0], [1.0, 1.5]));
        // A ground that is not in the middle, also in a mirror.
        let ground = Some([8, 0, 16, 16]);
        assert_eq!(tile(ground, Tile::new(0)).center, [10.0, 6.0]);
        let ground = Some([0, 0, 16, 16]);
        assert_eq!(tile(ground, Tile::new(0)).center, [11.0, 6.0]);
        let mirrored = tile(ground, Tile { flip: true, ..Tile::new(0) });
        assert_eq!((mirrored.center, mirrored.half), ([9.0, 6.0], [-2.0, 1.5]));
        let reach = pictures.tile_reach(&frame(1, 1, 0), Some([0, 0, 32, 16]), [1.0, 0.5]);
        assert!(reach >= 2.5, "{reach}");

        // Hexagons turn by a sixth.
        let hexagon = TileLook { grid: Grid::HexagonRows, ..look(None) };
        let turned = pictures.tile(hexagon, &frame(1, 1, 0), Tile { turns: 5, ..Tile::new(0) });
        assert_eq!(turned.half, [1.0, 0.5]);
        let (sine, cosine) = (std::f32::consts::TAU * 5.0 / 6.0).sin_cos();
        assert!((turned.turn[0] - cosine).abs() < 0.001 && (turned.turn[1] - sine).abs() < 0.001);
    }

    #[test]
    fn frames_are_counted_like_words_on_a_page() {
        let spot = Spot { left: 100, top: 50, width: 64, height: 32, page: 3 };
        let place = |number| part(spot, &frame(4, 2, 0), number).map(|spot| (spot.left, spot.top));
        assert_eq!(place(0), Some((100, 50)));
        assert_eq!(place(3), Some((148, 50)));
        assert_eq!(place(4), Some((100, 66)));
        assert_eq!(place(8), place(0), "it starts over");
        assert_eq!(place(-1), place(7));
        assert_eq!(part(spot, &frame(65, 1, 0), 0), None, "a frame has at least one pixel");
        assert_eq!(part(spot, &frame(0, -3, 0), 0), Some(spot), "nonsense shows the whole picture");
    }

    #[test]
    fn files_without_opacity_or_color_are_read() {
        let read = |color, bytes: &[u8]| {
            let mut file = Vec::new();
            let mut encoder = png::Encoder::new(&mut file, 1, 1);
            encoder.set_color(color);
            if color == png::ColorType::Indexed {
                encoder.set_palette([10, 20, 30].as_slice());
            }
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(bytes).unwrap();
            writer.finish().unwrap();
            Image::read(&file).unwrap().pixels
        };
        assert_eq!(read(png::ColorType::Grayscale, &[7]), [7, 7, 7, 255]);
        assert_eq!(read(png::ColorType::GrayscaleAlpha, &[255, 128]), [128, 128, 128, 128]);
        assert_eq!(read(png::ColorType::Rgb, &[1, 2, 3]), [1, 2, 3, 255]);
        assert_eq!(read(png::ColorType::Indexed, &[0]), [10, 20, 30, 255]);
    }

    #[test]
    fn pictures_can_be_replaced_and_the_space_grows() {
        let mut pictures = Pictures::default();
        for number in 0..5 {
            pictures.add(&format!("{number}.png"), &png(300, 300, [200, 100, 0, 128])).unwrap();
        }
        pictures.arrange();
        assert_eq!(pictures.textures.pages[0].size(), 1024);
        assert!(pictures.loaded.values().all(|loaded| loaded.spot.is_some()));
        assert!(pictures.loaded.values().all(|loaded| loaded.waiting.is_none()), "once is enough");
        assert_eq!(pictures.row(&pictures.loaded["0.png"], 0)[..4], [101, 51, 0, 128]);

        pictures.add("0.png", &png(16, 8, [255; 4])).unwrap();
        assert_eq!(pictures.size("0.png"), Some([16, 8]));
        assert!(pictures.add("0.png", b"text").is_err());
        assert_eq!(pictures.size("0.png"), Some([16, 8]), "the last good one stays");
        assert!(pictures.add("large.png", &png(LARGEST_SIDE + 1, 1, [0; 4])).is_err());
        // The others come out of the old textures and into new ones.
        pictures.arrange();
        assert_eq!(pictures.row(&pictures.loaded["4.png"], 299)[..4], [101, 51, 0, 128]);
        assert_eq!(pictures.row(&pictures.loaded["0.png"], 7)[60..], [255; 4]);
    }

    #[test]
    fn pictures_that_one_atlas_cannot_hold_go_into_more() {
        let mut pictures = Pictures::default();
        let name = |number: u32| format!("{number}.png");
        // Four of them fill an atlas.
        for number in 0..6 {
            pictures.add(&name(number), &png(2000, 2000, [255; 4])).unwrap();
        }
        pictures.arrange();
        assert_eq!((pictures.textures.pages.len(), pictures.textures.own.len()), (2, 0));
        let page = |number| pictures.loaded[&name(number)].spot.unwrap().page;
        assert_eq!([0, 1, 2, 3, 4, 5].map(page), [0, 0, 0, 0, 1, 1]);
        // One more finds room in the last one, without the others moving.
        let before = pictures.loaded[&name(5)].spot;
        pictures.add("small.png", &png(8, 8, [255; 4])).unwrap();
        pictures.arrange();
        assert_eq!(pictures.loaded[&name(5)].spot, before);

        // Fewer of them need less again.
        for number in 0..5 {
            pictures.remove(&name(number));
        }
        pictures.arrange();
        assert_eq!((pictures.textures.pages.len(), pictures.textures.pages[0].size()), (1, 2048));
    }

    #[test]
    fn a_picture_that_is_too_large_for_an_atlas_has_a_texture_of_its_own() {
        let mut pictures = Pictures::default();
        pictures.add("wide.png", &png(5000, 8, [255; 4])).unwrap();
        pictures.add("tall.png", &png(8, 4096, [255; 4])).unwrap();
        pictures.add("small.png", &png(8, 8, [255; 4])).unwrap();
        pictures.arrange();
        let page = |name: &str| pictures.loaded[name].spot.unwrap().page;
        assert_eq!(page("small.png"), 0);
        let (tall, wide) = (page("tall.png"), page("wide.png"));
        assert!(tall >= OWN_TEXTURE && wide >= OWN_TEXTURE && tall != wide);
        let second = FrameInfo { picture: "wide.png".to_owned(), ..frame(2, 1, 1) };
        let spot = pictures.spot(&second).unwrap();
        assert_eq!((spot.left, spot.width, spot.page), (2500, 2500, wide));
        // Also those in textures of their own come out of them again.
        pictures.add("small.png", &png(8, 8, [1, 2, 3, 255])).unwrap();
        pictures.arrange();
        assert_eq!(pictures.row(&pictures.loaded["tall.png"], 4095), [255; 32]);
        assert_eq!(pictures.row(&pictures.loaded["wide.png"], 7)[19_996..], [255; 4]);
    }

    #[test]
    fn pictures_without_opacity_are_opaque() {
        let pixels = |kind, color: &[u8]| Image::read(&png_of(2, 1, kind, color)).unwrap().pixels;
        let gray = pixels(png::ColorType::Grayscale, &[90]);
        assert_eq!(gray, [90, 90, 90, 255].repeat(2));
        let colored = pixels(png::ColorType::Rgb, &[200, 100, 0]);
        assert_eq!(colored, [200, 100, 0, 255].repeat(2));
    }
}
