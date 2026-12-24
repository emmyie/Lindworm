use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use lindworm_sim::Fx;

use crate::SceneError;
use crate::field::short;

const HEADER: &str = "lindworm-frames 1";

/// How a picture is cut into frames, and what its animations are called. All
/// sprites with this picture share it.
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
    /// Blends the pixels of drawn or painted pictures.
    pub smooth: bool,
    pub clips: Vec<Clip>,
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

impl Sheet {
    /// The most columns or rows.
    pub const MOST: i32 = 64;

    /// A picture that is one single frame.
    pub fn new(picture: &str) -> Sheet {
        let picture = picture.to_owned();
        Sheet { picture, columns: 1, rows: 1, smooth: false, clips: Vec::new() }
    }

    /// Whether the picture is a single frame, not smoothed and without animations,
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
            if !has_gap || line.starts_with("animation ") {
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
        if self.smooth {
            lines.push("smooth true".to_owned());
        }
        for clip in &self.clips {
            lines.push(format!("animation {}", clip.name));
            lines.push(format!("  frames {} {}", clip.first, clip.last));
            if clip.speed != Clip::SPEED {
                lines.push(format!("  speed {}", short(&clip.speed.to_string())));
            }
            if !clip.repeat {
                lines.push("  repeat false".to_owned());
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
            (0, "smooth") => self.smooth = switch(rest)?,
            (0, "animation") if self.clip(rest).is_some() => {
                return Err("the picture already has an animation with this name");
            }
            (0, "animation") if !is_clip_name(rest) => {
                return Err(
                    "expected a name without quotes or backslashes that starts with no digit",
                );
            }
            (0, "animation") => self.clips.push(Clip::new(rest, 0, 0)),
            (0, _) => return Err("expected `columns`, `rows`, `smooth` or `animation`"),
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
}

/// Whether an animation can have this name. It cannot start with a digit, because
/// text such as `0-3` stands for the frames themselves.
pub fn is_clip_name(name: &str) -> bool {
    let is_plain = !name.contains(['\n', '\r', '"', '\\']) && name.trim() == name;
    is_plain && !name.is_empty() && !name.starts_with(|first: char| first.is_ascii_digit())
}

fn side(text: &str) -> Result<i32, &'static str> {
    let count = text.parse().ok().filter(|count| (1..=Sheet::MOST).contains(count));
    count.ok_or("expected a number from 1 to 64")
}

fn frame(text: &str) -> Result<i32, &'static str> {
    let most = Sheet::MOST * Sheet::MOST;
    let number = text.parse().ok().filter(|number| (0..most).contains(number));
    number.ok_or("expected the number of a frame, counted from 0")
}

fn switch(text: &str) -> Result<bool, &'static str> {
    text.parse().map_err(|_| "expected `true` or `false`")
}
