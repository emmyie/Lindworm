use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::Fx;

use crate::field::short;
use crate::rebuild::Rebuild;
use crate::{Color, Grid, Joints, SceneError, Swap, TICKS_PER_SECOND, TileForm, TileKind};

const HEADER: &str = "lindworm-frames 1";

/// How a picture is cut into frames, and what its animations are called. If the
/// frames are tiles, it also says which of them are solid, and which belong together.
/// All sprites and maps with this picture share it.
///
/// The editor keeps it in a file of its own, such as
/// `animations/player.png.frames`.
///
/// ```
/// use lindworm_world::Sheet;
///
/// let text = "lindworm-frames 1
///
/// columns 5
///
/// animation walk
///   frames 0 3
///   speed 10
///
/// animation hurt
///   frames 4 4
///   repeat false
/// ";
/// let sheet = Sheet::parse("player.png", text).unwrap();
/// assert_eq!(sheet.clip("walk").map(|clip| clip.last), Some(3));
/// assert_eq!(sheet.write(), text);
/// ```
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sheet {
    /// The name of the picture, such as `player.png`.
    pub picture: String,
    /// How many frames are next to each other.
    pub columns: i32,
    /// How many rows of frames there are.
    pub rows: i32,
    /// Blends the pixels of drawn or painted pictures. Without a word about it, the
    /// picture is as the [settings of the game](crate::GameSettings) say.
    pub smooth: Option<bool>,
    /// A picture that is drawn smaller than it is shows single pixels of it then, and not the
    /// mean of those next to each other.
    pub sharp_when_small: bool,
    /// Tiles that stay visible on a map that is drawn far out, where a pixel of the screen
    /// stands for many cells, such as those of a road.
    pub important: BTreeSet<i32>,
    /// The colors of tiles on a map that is drawn far out, instead of the mean of their pixels.
    pub map_colors: BTreeMap<i32, Color>,
    /// How many pixels at each side of a frame keep their shape when a sprite with it gets
    /// larger, such as the corners of a panel. Only what is between them is stretched. With 0,
    /// all of it is.
    pub edge: i32,
    /// How wide such a side is in the world.
    pub edge_size: Fx,
    /// How the cells of a map with these tiles lie next to each other.
    pub grid: Grid,
    /// The part of every tile that lies in its cell. The rest sticks out over the cells around
    /// it, such as the top of a tree. Without it, that is the whole tile.
    pub ground: Option<Ground>,
    pub clips: Vec<Clip>,
    /// The solid part of each tile that has one, by its number.
    pub forms: BTreeMap<i32, TileForm>,
    /// Tiles that move, such as water.
    pub motions: Vec<TileMotion>,
    /// Tiles that choose their own edges.
    pub kinds: Vec<TileKind>,
}

/// A part of a tile in pixels, counted from its lower left corner.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ground {
    pub left: i32,
    pub bottom: i32,
    pub width: i32,
    pub height: i32,
}

/// Tiles of which each shows several frames, one after the other. All that are the same do it
/// at the same time.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TileMotion {
    /// The first and the last of these tiles.
    pub first: i32,
    pub last: i32,
    /// How many frames each of them has, together with its own.
    pub frames: i32,
    /// How much higher the number of the next frame is. If the frames of a tile are next to
    /// each other, this is 1.
    pub step: i32,
    /// Frames per second.
    pub speed: Fx,
}

/// An animation of a picture.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Clip {
    pub name: String,
    /// Frames are counted from 0, from left to right and then from top to bottom.
    pub first: i32,
    pub last: i32,
    /// Frames per second.
    pub speed: Fx,
    /// Whether it starts over after the last frame.
    pub repeat: bool,
}

impl Clip {
    /// The speed of a new animation.
    pub const SPEED: Fx = Fx::int(8);

    pub fn new(name: &str, first: i32, last: i32) -> Clip {
        Clip { name: name.to_owned(), first, last, speed: Clip::SPEED, repeat: true }
    }
}

impl Ground {
    /// More pixels than a tile has.
    pub const MOST: i32 = 1 << 16;

    /// Four numbers: the left edge, the lower edge, the width and the height.
    pub fn parse(text: &str) -> Option<Ground> {
        let mut numbers = text.split(' ').map(|word| word.parse::<i32>().ok());
        let mut next =
            |least: i32| numbers.next()?.filter(|number| (least..=Ground::MOST).contains(number));
        let (left, bottom) = (next(-Ground::MOST)?, next(-Ground::MOST)?);
        let (width, height) = (next(1)?, next(1)?);
        numbers.next().is_none().then_some(Ground { left, bottom, width, height })
    }
}

impl Rebuild for Sheet {
    fn rebuilt(&self) -> Sheet {
        let Sheet { picture, columns, rows, smooth, edge, edge_size, clips, .. } = self;
        let Sheet { grid, ground, forms, motions, kinds, sharp_when_small, .. } = self;
        let Sheet { important, map_colors, .. } = self;
        Sheet {
            picture: picture.clone(),
            columns: *columns,
            rows: *rows,
            smooth: *smooth,
            sharp_when_small: *sharp_when_small,
            important: important.clone(),
            map_colors: map_colors.clone(),
            edge: *edge,
            edge_size: *edge_size,
            grid: *grid,
            ground: *ground,
            clips: clips.clone(),
            forms: forms.clone(),
            motions: motions.clone(),
            kinds: kinds.clone(),
        }
    }
}

impl Sheet {
    /// The most columns or rows, so that the number of every tile fits into a cell of a map.
    pub const MOST: i32 = 16_383;

    /// How wide the sides of a picture with an edge are at first.
    pub const EDGE_SIZE: Fx = Fx::ratio(1, 2);

    /// A picture that is one single frame.
    pub fn new(picture: &str) -> Sheet {
        let picture = picture.to_owned();
        Sheet {
            picture,
            columns: 1,
            rows: 1,
            smooth: None,
            sharp_when_small: false,
            important: BTreeSet::new(),
            map_colors: BTreeMap::new(),
            edge: 0,
            edge_size: Sheet::EDGE_SIZE,
            grid: Grid::Square,
            ground: None,
            clips: Vec::new(),
            forms: BTreeMap::new(),
            motions: Vec::new(),
            kinds: Vec::new(),
        }
    }

    /// Whether the picture is a single frame, as smooth as others and without animations,
    /// so that no file is needed for it.
    pub fn is_plain(&self) -> bool {
        *self == Sheet::new(&self.picture)
    }

    /// The number of frames.
    pub fn count(&self) -> i32 {
        self.columns.clamp(1, Sheet::MOST) * self.rows.clamp(1, Sheet::MOST)
    }

    pub fn clip(&self, name: &str) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.name == name)
    }

    pub fn kind(&self, name: &str) -> Option<&TileKind> {
        self.kinds.iter().find(|kind| kind.name == name)
    }

    /// The kind that a tile belongs to. If there are several, the first one counts.
    pub fn kind_of(&self, number: i32) -> Option<&TileKind> {
        self.kinds.iter().find(|kind| kind.joints(number).is_some())
    }

    /// Which part of a tile is solid, if any.
    pub fn form(&self, number: i32) -> Option<TileForm> {
        self.forms.get(&number).copied()
    }

    /// What the tiles that move show instead of themselves after this many ticks.
    pub(crate) fn swaps(&self, ticks: u32) -> Vec<Swap> {
        let swap = |motion: &TileMotion| {
            let TileMotion { first, last, frames, step, speed } = *motion;
            let passed = i128::from(speed.max(Fx::ZERO).raw()) * i128::from(ticks);
            let passed = passed / i128::from(Fx::ONE.raw()) / i128::from(TICKS_PER_SECOND);
            // In i128 and cut to what fits in the number of a tile: a step too large looks
            // strange and does not stop the run.
            let by = (passed % i128::from(frames.max(1))) * i128::from(step);
            let by = by.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
            Swap { first, last, by }
        };
        self.motions.iter().map(swap).filter(|swap| swap.by != 0).collect()
    }

    /// # Errors
    ///
    /// If the text is something else, with the first line that is wrong.
    pub fn parse(picture: &str, text: &str) -> Result<Sheet, SceneError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(SceneError { line: 1, problem: "expected `lindworm-frames 1`" });
        }
        let mut sheet = Sheet::new(picture);
        for (line, number) in lines.zip(2..) {
            sheet.read_line(line).map_err(|problem| SceneError { line: number, problem })?;
        }
        Ok(sheet)
    }

    pub fn write(&self) -> String {
        let mut text = format!("{HEADER}\n");
        let mut has_gap = false;
        for line in self.lines() {
            let is_part = ["animation ", "kind "].iter().any(|word| line.starts_with(word));
            if !has_gap || is_part {
                text.push('\n');
                has_gap = true;
            }
            text.push_str(&line);
            text.push('\n');
        }
        text
    }

    /// Only what differs from a plain picture.
    pub(crate) fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for (name, count) in [("columns", self.columns), ("rows", self.rows)] {
            if count != 1 {
                lines.push(format!("{name} {count}"));
            }
        }
        if let Some(smooth) = self.smooth {
            lines.push(format!("smooth {smooth}"));
        }
        if self.sharp_when_small {
            lines.push("sharp_when_small true".to_owned());
        }
        if self.edge != 0 {
            lines.push(format!("edge {}", self.edge));
        }
        if self.edge_size != Sheet::EDGE_SIZE {
            lines.push(format!("edge_size {}", short(&self.edge_size, Fx::parse)));
        }
        if self.grid != Grid::Square {
            lines.push(format!("grid {}", self.grid.name()));
        }
        if let Some(Ground { left, bottom, width, height }) = self.ground {
            lines.push(format!("ground {left} {bottom} {width} {height}"));
        }
        for form in TileForm::all() {
            let tiles = self.forms.iter().filter(|(_, other)| **other == form);
            let tiles = ranges(tiles.map(|(number, _)| *number));
            if !tiles.is_empty() {
                lines.push(format!("solid {}{tiles}", form.name()));
            }
        }
        if !self.important.is_empty() {
            lines.push(format!("important{}", ranges(self.important.iter().copied())));
        }
        let mut colors: Vec<Color> = Vec::new();
        for color in self.map_colors.values() {
            if !colors.contains(color) {
                colors.push(*color);
            }
        }
        for color in colors {
            let tiles = self.map_colors.iter().filter(|(_, other)| **other == color);
            let tiles = ranges(tiles.map(|(number, _)| *number));
            let [red, green, blue, alpha] = color.0;
            let alpha = if alpha == 255 { String::new() } else { format!("{alpha:02x}") };
            lines.push(format!("map_color {red:02x}{green:02x}{blue:02x}{alpha}{tiles}"));
        }
        for motion in &self.motions {
            let TileMotion { first, last, frames, step, speed } = motion;
            let tiles = ranges(*first..=*last);
            let speed = short(speed, Fx::parse);
            lines.push(format!("moving{tiles} frames {frames} step {step} speed {speed}"));
        }
        for clip in &self.clips {
            lines.push(format!("animation {}", clip.name));
            lines.push(format!("  frames {} {}", clip.first, clip.last));
            if clip.speed != Clip::SPEED {
                lines.push(format!("  speed {}", short(&clip.speed, Fx::parse)));
            }
            if !clip.repeat {
                lines.push("  repeat false".to_owned());
            }
        }
        for kind in &self.kinds {
            lines.push(format!("kind {}", kind.name));
            for (number, joints) in &kind.tiles {
                lines.push(format!("  tile {number} {}", joints.write()));
            }
        }
        lines
    }

    pub(crate) fn read_line(&mut self, line: &str) -> Result<(), &'static str> {
        let content = line.trim_start_matches(' ');
        if content.is_empty() {
            return Ok(());
        }
        let (word, rest) = content.split_once(' ').unwrap_or((content, ""));
        match (line.len() - content.len(), word) {
            (0, "columns") => self.columns = side(rest)?,
            (0, "rows") => self.rows = side(rest)?,
            (0, "smooth") => self.smooth = Some(switch(rest)?),
            (0, "sharp_when_small") => self.sharp_when_small = switch(rest)?,
            (0, "edge") => {
                let edge = rest.parse().ok().filter(|edge| (0..=1024).contains(edge));
                self.edge = edge.ok_or("expected a number of pixels up to 1024")?;
            }
            (0, "edge_size") => {
                let size = Fx::parse(rest).filter(|size| *size >= Fx::ZERO);
                self.edge_size = size.ok_or("expected how wide the edge is")?;
            }
            (0, "grid") => {
                self.grid = Grid::named(rest).ok_or(
                    "expected `square`, `hexagon-rows`, `hexagon-columns`, `isometric` or \
                     `isometric-rows`",
                )?;
            }
            (0, "ground") => {
                let ground = Ground::parse(rest);
                self.ground = Some(ground.ok_or("expected four numbers of pixels")?);
            }
            (0, "animation") if self.clip(rest).is_some() => {
                return Err("the picture already has an animation with this name");
            }
            (0, "animation") if !is_clip_name(rest) => {
                return Err(
                    "expected a name without quotes or backslashes that starts with no digit",
                );
            }
            (0, "animation") => self.clips.push(Clip::new(rest, 0, 0)),
            (0, "solid") => self.read_solid(rest)?,
            (0, "important") => {
                let already = u32::try_from(self.important.len()).unwrap_or(u32::MAX);
                self.important.extend(frames(rest, already)?);
            }
            (0, "map_color") => {
                let (color, tiles) =
                    rest.split_once(' ').ok_or("expected a color and its tiles")?;
                let color = Color::parse(color).ok_or("expected a color such as ff8800")?;
                let already = u32::try_from(self.map_colors.len()).unwrap_or(u32::MAX);
                self.map_colors
                    .extend(frames(tiles, already)?.into_iter().map(|number| (number, color)));
            }
            (0, "moving") => self.motions.push(motion(rest)?),
            (0, "kind") if self.kind(rest).is_some() => {
                return Err("the picture already has a kind of tiles with this name");
            }
            (0, "kind") if !is_clip_name(rest) => {
                return Err(
                    "expected a name without quotes or backslashes that starts with no digit",
                );
            }
            (0, "kind") => {
                self.kinds.push(TileKind { name: rest.to_owned(), tiles: Vec::new() });
            }
            (0, _) => {
                return Err("expected `columns`, `rows`, `smooth`, `edge`, `edge_size`, `grid`, \
                            `ground`, `animation`, `solid`, `moving` or `kind`");
            }
            (2, "tile") => {
                let kind = self.kinds.last_mut().ok_or("expected a `kind` first")?;
                let (number, joints) = rest.split_once(' ').ok_or("expected a tile")?;
                let joints = Joints::parse(joints);
                let joints = joints.ok_or("expected nine signs, such as `... ### ###`")?;
                let number = frame(number)?;
                if kind.joints(number).is_some() {
                    return Err("the kind already has this tile");
                }
                kind.tiles.push((number, joints));
            }
            (2, _) => {
                let clip = self.clips.last_mut().ok_or("expected an `animation` first")?;
                match word {
                    "frames" => {
                        let ends =
                            rest.split_once(' ').ok_or("expected the first and last frame")?;
                        (clip.first, clip.last) = (frame(ends.0)?, frame(ends.1)?);
                    }
                    "speed" => {
                        let speed = Fx::parse(rest).filter(|speed| *speed >= Fx::ZERO);
                        clip.speed = speed.ok_or("expected the frames per second")?;
                    }
                    "repeat" => clip.repeat = switch(rest)?,
                    _ => return Err("expected `frames`, `speed` or `repeat`"),
                }
            }
            _ => return Err("expected two spaces less or more at the start"),
        }
        Ok(())
    }

    /// Such as `full 0-3 7`.
    fn read_solid(&mut self, text: &str) -> Result<(), &'static str> {
        let (name, tiles) = text.split_once(' ').ok_or("expected a form and its tiles")?;
        let form = TileForm::named(name).ok_or("there is no solid form with this name")?;
        let already = u32::try_from(self.forms.len()).unwrap_or(u32::MAX);
        self.forms.extend(frames(tiles, already)?.into_iter().map(|number| (number, form)));
        Ok(())
    }
}

/// Tiles such as `0-3 7`. `already` is how many tiles the list already holds that this
/// line adds to: each list of a picture (`important`, `map_color`, the solid forms) holds
/// at most MOST_LISTED tiles in all, however many lines add to it, so that one short line
/// cannot fill the memory.
fn frames(text: &str, already: u32) -> Result<Vec<i32>, &'static str> {
    /// As numbers this is 32 MB, and a BTreeSet or BTreeMap of them takes several times
    /// that. It covers a picture of 2048 x 2048 tiles. A pick, easy to change.
    const MOST_LISTED: u32 = 8_388_608;
    let mut found = Vec::new();
    let mut total = already;
    for tiles in text.split_whitespace() {
        let (first, last) = tiles.split_once('-').unwrap_or((tiles, tiles));
        let (first, last) = (frame(first)?, frame(last)?);
        if last < first {
            return Err("expected a range that goes up, such as `0-3`");
        }
        total = total.saturating_add((last - first + 1) as u32);
        if total > MOST_LISTED {
            return Err("expected fewer tiles in one picture");
        }
        found.extend(first..=last);
    }
    Ok(found)
}

/// Numbers from the lowest to the highest, with a space before each, such as
/// ` 0-3 7`.
fn ranges(numbers: impl Iterator<Item = i32>) -> String {
    let mut ranges: Vec<[i32; 2]> = Vec::new();
    for number in numbers {
        match ranges.last_mut() {
            Some([_, last]) if *last + 1 == number => *last = number,
            _ => ranges.push([number; 2]),
        }
    }
    let write = |[first, last]: &[i32; 2]| {
        if first == last { format!(" {first}") } else { format!(" {first}-{last}") }
    };
    ranges.iter().map(write).collect()
}

/// Whether an animation can have this name. It cannot start with a digit, because
/// text such as `0-3` stands for the frames themselves.
pub fn is_clip_name(name: &str) -> bool {
    let is_plain = !name.contains(['\n', '\r', '"', '\\']) && name.trim() == name;
    is_plain && !name.is_empty() && !name.starts_with(|first: char| first.is_ascii_digit())
}

/// Such as `64-67 frames 4 step 4 speed 6`.
fn motion(text: &str) -> Result<TileMotion, &'static str> {
    const EXPECTED: &str =
        "expected tiles and how they move, such as `64-67 frames 4 step 4 speed 6`";
    let words: Vec<&str> = text.split_whitespace().collect();
    let [tiles, "frames", frames, "step", step, "speed", speed] = words[..] else {
        return Err(EXPECTED);
    };
    let (first, last) = tiles.split_once('-').unwrap_or((tiles, tiles));
    let (first, last, step) = (frame(first)?, frame(last)?, frame(step)?);
    if last < first {
        return Err("expected a range that goes up, such as `64-67`");
    }
    let frames =
        frames.parse().ok().filter(|frames| (1..=Sheet::MOST * Sheet::MOST).contains(frames));
    let speed = Fx::parse(speed).filter(|speed| *speed >= Fx::ZERO).ok_or(EXPECTED)?;
    Ok(TileMotion { first, last, frames: frames.ok_or(EXPECTED)?, step, speed })
}

fn side(text: &str) -> Result<i32, &'static str> {
    let count = text.parse().ok().filter(|count| (1..=Sheet::MOST).contains(count));
    count.ok_or("expected a number from 1 to 16383")
}

fn frame(text: &str) -> Result<i32, &'static str> {
    let most = Sheet::MOST * Sheet::MOST;
    let number = text.parse().ok().filter(|number| (0..most).contains(number));
    number.ok_or("expected the number of a frame, counted from 0")
}

fn switch(text: &str) -> Result<bool, &'static str> {
    text.parse().map_err(|_| "expected `true` or `false`")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_with_tiles_is_written_as_it_was_read() {
        let text = "lindworm-frames 1

columns 8
rows 4
edge 5
edge_size 0.25
solid full 0-3 7
solid bottom-right 9
important 12-14
map_color ff8800 2 5
map_color 00000080 6

animation flow
  frames 20 23

kind wall
  tile 0 ... .## .##
  tile 1 ... ### ###

kind water
  tile 20 ### ### ###
";
        let sheet = Sheet::parse("land.png", text).unwrap();
        assert_eq!(sheet.write(), text);
        assert_eq!(sheet.form(2), Some(TileForm::FULL));
        assert_eq!((sheet.form(4), sheet.form(9)), (None, TileForm::named("bottom-right")));
        assert_eq!(sheet.kind_of(20).map(|kind| kind.name.as_str()), Some("water"));
        let corner = sheet.kind("wall").and_then(|kind| kind.joints(0)).unwrap();
        assert!(corner.has([1, -1]) && !corner.has([-1, 0]));
        assert_eq!(sheet.important, BTreeSet::from([12, 13, 14]));
        assert_eq!(sheet.map_colors.get(&5), Some(&Color::hex(0xff_8800)));
    }

    #[test]
    fn mistakes_in_tiles_are_found() {
        for (line, problem) in [
            ("edge -1", "expected a number of pixels up to 1024"),
            ("edge_size wide", "expected how wide the edge is"),
            ("solid full", "expected a form and its tiles"),
            ("solid round 1", "there is no solid form with this name"),
            ("solid full 1-x", "expected the number of a frame, counted from 0"),
            ("important 5-2", "expected a range that goes up, such as `0-3`"),
            ("important 0-9999999", "expected fewer tiles in one picture"),
            (
                "moving 5-2 frames 4 step 4 speed 6",
                "expected a range that goes up, such as `64-67`",
            ),
            ("  tile 1 ### ### ###", "expected a `kind` first"),
            ("kind 3", "expected a name without quotes or backslashes that starts with no digit"),
            ("kind a\n  tile 1 ###", "expected nine signs, such as `... ### ###`"),
        ] {
            let error = Sheet::parse("land.png", &format!("lindworm-frames 1\n{line}\n"));
            assert_eq!(error.unwrap_err().problem, problem, "{line}");
        }
    }

    /// A motion whose step is too large is cut to what fits in the number of a
    /// tile, rather than overflowing when the swaps are made.
    #[test]
    fn a_step_too_large_is_cut() {
        let text = "lindworm-frames 1\n\nmoving 0-1 frames 268402689 step 268402688 speed 60\n";
        let sheet = Sheet::parse("land.png", text).unwrap();
        let swaps = sheet.swaps(200_000_000);
        assert_eq!(swaps.len(), 1);
        assert_eq!(swaps[0].by, i32::MAX);
    }

    /// Lines that are each within the bound together list too many tiles.
    #[test]
    fn too_many_tiles_in_one_picture_are_refused() {
        let text = "lindworm-frames 1\n\nimportant 0-5000000\nimportant 5000001-10000000\n";
        let error = Sheet::parse("land.png", text).unwrap_err();
        assert_eq!(error.problem, "expected fewer tiles in one picture");
        // Each line alone is within the bound.
        for line in ["important 0-5000000", "important 5000001-10000000"] {
            let text = format!("lindworm-frames 1\n\n{line}\n");
            assert!(Sheet::parse("land.png", &text).is_ok(), "{line}");
        }
    }
}
