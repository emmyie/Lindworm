//! The picture of a tileset. Lindworm cuts a picture into equal frames without anything
//! between them, so tilesets of other programs that are cut in another way are put into a
//! new picture.

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use lindworm_player::LARGEST_SIDE;
use lindworm_world::Sheet;

use super::model::{Pictures, file_name};

/// A picture for the folder `pictures`.
pub struct Cut {
    pub file: Vec<u8>,
    pub columns: i32,
    pub rows: i32,
    /// Some tiles had no room.
    pub left_out: bool,
}

/// Red, green, blue and opacity of every pixel, row after row from the top.
struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// Width and height of a PNG file.
pub fn size_of(path: &Path) -> Result<[u32; 2], String> {
    let problem = |error: &dyn std::fmt::Display| format!("{}: {error}", file_name(path));
    let file = fs::File::open(path).map_err(|error| problem(&error))?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let reader = decoder.read_info().map_err(|error| problem(&error))?;
    Ok([reader.info().width, reader.info().height])
}

/// The picture of a tileset, with the tiles at the frames of their numbers.
pub fn of(pictures: &Pictures) -> Result<Cut, String> {
    match pictures {
        Pictures::Cut { file, tile, margin, spacing, columns, count, transparent } => {
            if let Some(cut) = as_it_is(file, *tile, [*margin, *spacing, *columns, *count])
                && transparent.is_none()
            {
                return Ok(cut);
            }
            // A picture holds at most this many columns, so more cannot be cut into it.
            if *columns > most_columns() {
                return Err(format!("its {columns} columns are more than a picture holds"));
            }
            let mut image = read(file)?;
            if let Some(color) = transparent {
                image.make_transparent(*color);
            }
            let number = (*count).min(most_tiles());
            // What the list of parts takes, each with a number, a picture and a part of it.
            let each = std::mem::size_of::<(u32, &Image, [u32; 4])>() as u64;
            if !crate::memory::holds(u64::from(number).saturating_mul(each)) {
                return Err("its tiles are too many for this computer".to_owned());
            }
            let parts = (0..number).map(|number| {
                let at = |along: u32, side: u32| {
                    margin.saturating_add(along.saturating_mul(side.saturating_add(*spacing)))
                };
                let columns = (*columns).max(1);
                let left_top = [at(number % columns, tile[0]), at(number / columns, tile[1])];
                (number, &image, [left_top[0], left_top[1], tile[0], tile[1]])
            });
            arrange(*tile, (*columns).min(most_columns()), parts.collect(), *count > most_tiles())
        }
        Pictures::Loose(parts) => loose(parts),
        Pictures::Colors { side, colors } => squares(*side, colors),
    }
}

fn most_tiles() -> u32 {
    (Sheet::MOST * Sheet::MOST) as u32
}

fn most_columns() -> u32 {
    Sheet::MOST as u32
}

/// The file itself, if it is already cut as Lindworm cuts it.
fn as_it_is(path: &Path, [width, height]: [u32; 2], cut: [u32; 4]) -> Option<Cut> {
    let [margin, spacing, columns, count] = cut;
    let rows = count.div_ceil(columns.max(1));
    let most = most_columns();
    let fits = margin == 0 && spacing == 0 && (1..=most).contains(&columns) && rows <= most;
    let size = size_of(path).ok()?;
    let is_whole = size == [columns.checked_mul(width)?, rows.checked_mul(height)?];
    let is_small = size.iter().all(|side| *side <= LARGEST_SIDE);
    if !(fits && is_whole && is_small) {
        return None;
    }
    let file = fs::read(path).ok()?;
    Some(Cut { file, columns: columns as i32, rows: rows as i32, left_out: false })
}

/// Pictures of their own, each at the lower left of its frame, which is where Tiled puts
/// larger tiles.
fn loose(parts: &BTreeMap<i32, (std::path::PathBuf, [u32; 4])>) -> Result<Cut, String> {
    let mut images: BTreeMap<&Path, Image> = BTreeMap::new();
    for (path, _) in parts.values() {
        if !images.contains_key(path.as_path()) {
            images.insert(path, read(path)?);
        }
    }
    let side = |axis: usize| parts.values().map(|(_, part)| part[2 + axis]).max().unwrap_or(1);
    let frame = [side(0).max(1), side(1).max(1)];
    let most = most_tiles() as i32;
    let highest = parts.keys().copied().filter(|number| *number < most).max().unwrap_or(0);
    let columns = (f64::from(highest + 1).sqrt().ceil() as u32).clamp(1, most_columns());
    let placed = parts.iter().filter(|(number, _)| (0..most).contains(*number));
    let placed = placed.filter_map(|(number, (path, part))| {
        Some((*number as u32, images.get(path.as_path())?, *part))
    });
    let left_out = parts.keys().any(|number| *number >= most);
    arrange(frame, columns, placed.collect(), left_out)
}

/// One square of each color, at the frame of its value.
fn squares(side: u32, colors: &BTreeMap<i32, [u8; 3]>) -> Result<Cut, String> {
    let side = side.clamp(1, 64);
    let one: Vec<Image> = colors
        .values()
        .map(|&[red, green, blue]| {
            let pixels = [red, green, blue, 255].repeat((side * side) as usize);
            Image { width: side, height: side, pixels }
        })
        .collect();
    let most = most_tiles() as i32;
    let parts = colors.keys().zip(&one).filter(|(number, _)| (0..most).contains(*number));
    let parts = parts.map(|(number, image)| (*number as u32, image, [0, 0, side, side]));
    let highest = colors.keys().copied().filter(|number| *number < most).max().unwrap_or(0);
    let columns = (f64::from(highest + 1).sqrt().ceil() as u32).clamp(1, most_columns());
    let left_out = colors.keys().any(|number| *number >= most);
    arrange([side, side], columns, parts.collect(), left_out)
}

/// Copies parts of pictures into the frames of their numbers.
fn arrange(
    [width, height]: [u32; 2],
    columns: u32,
    parts: Vec<(u32, &Image, [u32; 4])>,
    left_out: bool,
) -> Result<Cut, String> {
    let columns = columns.max(1);
    let highest = parts.iter().map(|(number, ..)| *number).max().unwrap_or(0);
    let rows = highest / columns + 1;
    let size = [columns.checked_mul(width), rows.checked_mul(height)];
    let [Some(across), Some(down)] = size else { return Err(too_large()) };
    if across > LARGEST_SIDE || down > LARGEST_SIDE {
        return Err(too_large());
    }
    let bytes = u64::from(across).saturating_mul(u64::from(down)).saturating_mul(4);
    if !crate::memory::holds(bytes) {
        return Err("the picture is too large for this computer".to_owned());
    }
    let pixels = vec![0; across as usize * down as usize * 4];
    let mut whole = Image { width: across, height: down, pixels };
    for (number, image, part) in parts {
        // Lower left of the frame.
        let left = number % columns * width;
        let top = number / columns * height + height.saturating_sub(part[3]);
        whole.draw(image, part, [left, top]);
    }
    let (columns, rows) = (columns as i32, rows as i32);
    Ok(Cut { file: whole.write()?, columns, rows, left_out })
}

fn too_large() -> String {
    format!("its tiles do not fit into a picture of {LARGEST_SIDE} pixels")
}

fn read(path: &Path) -> Result<Image, String> {
    let problem = |error: &dyn std::fmt::Display| format!("{}: {error}", file_name(path));
    let file = fs::read(path).map_err(|error| problem(&error))?;
    let mut decoder = png::Decoder::new(Cursor::new(file));
    let color8 = png::Transformations::normalize_to_color8();
    decoder.set_transformations(color8 | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|error| problem(&error))?;
    let (width, height) = (reader.info().width, reader.info().height);
    if width.max(height) > LARGEST_SIDE {
        return Err(problem(&"it is too large"));
    }
    let size = reader.output_buffer_size().ok_or_else(|| problem(&"it is too large"))?;
    if !crate::memory::holds(u64::try_from(size).unwrap_or(u64::MAX)) {
        return Err(problem(&"it is too large for this computer"));
    }
    let mut bytes = vec![0; size];
    let info = reader.next_frame(&mut bytes).map_err(|error| problem(&error))?;
    bytes.truncate(info.buffer_size());
    let pixels = match info.color_type {
        png::ColorType::Rgba => bytes,
        png::ColorType::GrayscaleAlpha => {
            let two = bytes.as_chunks::<2>().0.iter();
            two.flat_map(|&[gray, alpha]| [gray, gray, gray, alpha]).collect()
        }
        _ => return Err(problem(&"its colors cannot be read")),
    };
    Ok(Image { width: info.width, height: info.height, pixels })
}

impl Image {
    fn make_transparent(&mut self, color: [u8; 3]) {
        let pixels = self.pixels.as_chunks_mut::<4>().0.iter_mut();
        pixels.filter(|pixel| pixel[..3] == color).for_each(|pixel| pixel[3] = 0);
    }

    /// Copies a part of another picture, given as left, top, width and height, to a place
    /// in this one. What lies outside of either is left out.
    fn draw(&mut self, from: &Image, [left, top, width, height]: [u32; 4], to: [u32; 2]) {
        let width = width.min(from.width.saturating_sub(left)).min(self.width - to[0]);
        let height = height.min(from.height.saturating_sub(top)).min(self.height - to[1]);
        let start = |x: u32, y: u32, row: u32| (y as usize * row as usize + x as usize) * 4;
        for line in 0..height {
            let source = start(left, top + line, from.width);
            let target = start(to[0], to[1] + line, self.width);
            let length = width as usize * 4;
            self.pixels[target..target + length]
                .copy_from_slice(&from.pixels[source..source + length]);
        }
    }

    fn write(&self) -> Result<Vec<u8>, String> {
        let problem = |error: png::EncodingError| format!("the picture cannot be written: {error}");
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().map_err(problem)?;
        writer.write_image_data(&self.pixels).map_err(problem)?;
        writer.finish().map_err(problem)?;
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::test_folder;

    #[test]
    fn a_tileset_with_margin_and_spacing_is_cut_anew() {
        let folder = test_folder("import-picture");
        let path = folder.join("tiles.png");
        // Two tiles of 2x2 pixels, with a margin of 1 and a spacing of 1: the first
        // red, the second green, all else blue.
        let [red, green, blue] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
        let mut pixels = Vec::new();
        for y in 0..4 {
            for x in 0..7 {
                let inside = (1..3).contains(&y);
                let color = match x {
                    1 | 2 if inside => red,
                    4 | 5 if inside => green,
                    _ => blue,
                };
                pixels.extend_from_slice(&color);
            }
        }
        fs::write(&path, Image { width: 7, height: 4, pixels }.write().unwrap()).unwrap();
        let cut = of(&Pictures::Cut {
            file: path.clone(),
            tile: [2, 2],
            margin: 1,
            spacing: 1,
            columns: 2,
            count: 2,
            transparent: None,
        });
        let cut = cut.unwrap();
        assert_eq!((cut.columns, cut.rows, cut.left_out), (2, 1, false));
        fs::write(&path, cut.file).unwrap();
        let written = read(&path).unwrap();
        assert_eq!((written.width, written.height), (4, 2));
        let row = [red, red, green, green].concat();
        assert_eq!(written.pixels, [row.clone(), row].concat());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn more_columns_than_a_picture_holds_are_refused() {
        let folder = test_folder("import-picture-columns");
        let path = folder.join("tiles.png");
        let pixels = [255, 0, 0, 255].repeat(4);
        fs::write(&path, Image { width: 2, height: 2, pixels }.write().unwrap()).unwrap();
        let cut = of(&Pictures::Cut {
            file: path.clone(),
            tile: [1, 1],
            margin: 0,
            spacing: 0,
            columns: most_columns() + 1,
            count: 4,
            transparent: None,
        });
        let Err(error) = cut else { panic!("more columns than a picture holds were accepted") };
        assert!(error.contains("columns"), "{error}");
        fs::remove_dir_all(folder).unwrap();
    }
}
