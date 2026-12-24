use alloc::borrow::ToOwned;
use alloc::string::String;
use core::ops::RangeInclusive;

use lindworm_sim::{Fx, StateHash, StateHasher, Table, Vec2};

use crate::{Color, Component, FieldValue, Kind, Objects, STEP};

/// The name of a file in the folder `pictures` of the project, such as
/// `player.png`.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct PictureFile(pub String);

impl From<&str> for PictureFile {
    fn from(name: &str) -> PictureFile {
        PictureFile(name.to_owned())
    }
}

impl StateHash for PictureFile {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.0.hash_into(hasher);
    }
}

impl FieldValue for PictureFile {
    const KIND: Kind = Kind::Picture;

    fn to_text(&self, _: &Objects) -> String {
        self.0.clone()
    }

    fn from_text(text: &str, _: &Objects) -> Option<PictureFile> {
        Some(text.into())
    }
}

/// Draws a picture, or one frame of a sheet with many.
#[derive(Component, Debug)]
pub struct Sprite {
    /// A PNG file in the folder `pictures`.
    pub picture: PictureFile,
    /// Width and height of one frame.
    #[default(1, 1)]
    pub size: Vec2,
    /// How many frames are next to each other in the picture.
    #[default(1)]
    #[range(1..=16)]
    pub columns: i32,
    /// How many rows of frames the picture has.
    #[default(1)]
    #[range(1..=16)]
    pub rows: i32,
    /// Which frame is shown. They are counted from 0, from left to right and then
    /// from top to bottom.
    #[range(0..=15)]
    pub frame: i32,
    /// Shows it as in a mirror, for example to look to the left.
    pub flip: bool,
    /// Blends the pixels of drawn or painted pictures. Leave it off for pixel art.
    pub smooth: bool,
    /// The picture is multiplied with this color, so white leaves it as it is.
    #[default(0xFFFFFF)]
    pub color: Color,
    /// Sprites and shapes with a higher number are drawn on top.
    pub order: i32,
}

/// Shows the frames of a sprite one after the other. The object needs a sprite.
#[derive(Component, Debug)]
pub struct Animation {
    /// The frame it starts with.
    #[range(0..=15)]
    pub first: i32,
    /// The frame it ends with.
    #[range(0..=15)]
    pub last: i32,
    /// Frames per second.
    #[default(8)]
    #[range(0..=30)]
    pub speed: Fx,
    /// Whether it starts over after the last frame. If not, it stays there.
    #[default(true)]
    pub repeat: bool,
    /// How many frames have passed since it started.
    #[hidden]
    pub time: Fx,
}

impl Animation {
    /// Plays these frames from the first one. If they are playing already, they go
    /// on, so that a rule can call this in every tick.
    pub fn play(&mut self, frames: RangeInclusive<i32>) {
        if (self.first, self.last) != (*frames.start(), *frames.end()) {
            (self.first, self.last) = frames.into_inner();
            self.time = Fx::ZERO;
        }
    }

    /// Whether the last frame was shown for its full time. It never is if the
    /// animation repeats.
    pub fn is_over(&self) -> bool {
        !self.repeat && self.time >= self.count()
    }

    fn count(&self) -> Fx {
        Fx::int(self.last.saturating_sub(self.first).clamp(0, 9_999) + 1)
    }

    /// The frame for this tick. Goes on to the next tick.
    fn step(&mut self) -> i32 {
        let count = self.count();
        let shown = self.time.floor().clamp(0, count.floor() - 1);
        self.time = (self.time + self.speed.max(Fx::ZERO) * STEP).min(count);
        if self.repeat && self.time >= count {
            self.time = Fx::ZERO;
        }
        self.first.saturating_add(shown)
    }
}

/// Runs at the end of every tick.
pub fn animate(sprites: &mut Table<Sprite>, animations: &mut Table<Animation>) {
    for (id, animation) in animations.iter_mut() {
        if let Some(sprite) = sprites.get_mut(id) {
            sprite.frame = animation.step();
        }
    }
}
