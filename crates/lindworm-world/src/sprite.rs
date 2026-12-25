use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use core::ops::RangeInclusive;

use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Table, Vec2};

use crate::{Clip, Color, Component, FieldValue, Kind, Objects, Sheet, TICKS_PER_SECOND};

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

/// Draws a picture, or one frame of a picture with many.
#[derive(Component, Debug)]
pub struct Sprite {
    /// A PNG file in the folder `pictures`.
    pub picture: PictureFile,
    /// Width and height of one frame.
    #[default(1, 1)]
    pub size: Vec2,
    /// Which frame is shown. They are counted from 0, from left to right and then
    /// from top to bottom.
    pub frame: i32,
    /// Shows it as in a mirror, for example to look to the left.
    pub flip: bool,
    /// The picture is multiplied with this color, so white leaves it as it is.
    #[default(0xFFFFFF)]
    pub color: Color,
    /// Adds its color to what is behind it, and lets it shine on what is around it.
    #[range(0..=1)]
    #[later]
    pub glow: Fx,
    /// Whatever has a higher number is drawn on top.
    pub order: i32,
}

/// Which frames of a picture an [`Animation`] shows.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub enum Frames {
    /// All of them, again and again.
    #[default]
    All,
    /// An animation that the picture has a name for, such as `walk`.
    Named(String),
    /// From the first to the last, again and again.
    Range(i32, i32),
}

impl From<&str> for Frames {
    fn from(text: &str) -> Frames {
        let is_number = |text: &str| text.bytes().all(|digit| digit.is_ascii_digit());
        let number = |text: &str| {
            Some(text).filter(|text| is_number(text))?.parse::<u16>().ok().map(i32::from)
        };
        let range = text.split_once('-');
        match range.and_then(|(first, last)| Some((number(first)?, number(last)?))) {
            Some((first, last)) => Frames::Range(first, last),
            None if text.is_empty() => Frames::All,
            None => Frames::Named(text.to_owned()),
        }
    }
}

impl From<RangeInclusive<i32>> for Frames {
    fn from(range: RangeInclusive<i32>) -> Frames {
        let (first, last) = range.into_inner();
        Frames::Range(first, last)
    }
}

impl StateHash for Frames {
    fn hash_into(&self, hasher: &mut StateHasher) {
        match self {
            Frames::All => 0u8.hash_into(hasher),
            Frames::Named(name) => {
                1u8.hash_into(hasher);
                name.hash_into(hasher);
            }
            Frames::Range(first, last) => {
                2u8.hash_into(hasher);
                first.hash_into(hasher);
                last.hash_into(hasher);
            }
        }
    }
}

impl FieldValue for Frames {
    const KIND: Kind = Kind::Frames;

    fn to_text(&self, _: &Objects) -> String {
        match self {
            Frames::All => String::new(),
            Frames::Named(name) => name.clone(),
            Frames::Range(first, last) => format!("{first}-{last}"),
        }
    }

    fn from_text(text: &str, _: &Objects) -> Option<Frames> {
        Some(text.into())
    }
}

/// Shows the frames of a sprite one after the other. The object needs a sprite.
#[derive(Component, Debug)]
pub struct Animation {
    /// An animation of the picture, such as `walk`. Without one, it shows all frames.
    pub frames: Frames,
    /// How fast it is. 1 is as fast as the picture says, and 2 twice as fast.
    #[default(1)]
    #[range(0..=4)]
    pub speed: Fx,
    /// How many frames have passed since it started.
    #[hidden]
    pub time: Fx,
    /// The part of a frame that is too small for `time`, kept so that nothing gets
    /// lost over many ticks.
    #[hidden]
    pub rest: i32,
    /// Whether the last frame was shown for its full time.
    #[hidden]
    pub over: bool,
}

impl Animation {
    /// An animation of the picture by its name, or frames such as `0..=3`.
    pub fn of(frames: impl Into<Frames>) -> Animation {
        Animation { frames: frames.into(), ..Animation::default() }
    }

    /// Starts an animation of the picture, given by its name, or frames such as
    /// `0..=3`. If they are playing already, they go on, so that a rule can call
    /// this in every tick.
    pub fn play(&mut self, frames: impl Into<Frames>) {
        let frames = frames.into();
        if self.frames != frames {
            self.frames = frames;
            self.start_over();
        }
    }

    /// Starts the same animation from its first frame.
    pub fn start_over(&mut self) {
        self.time = Fx::ZERO;
        self.rest = 0;
        self.over = false;
    }

    /// Whether the last frame was shown for its full time. It never is if the
    /// animation repeats.
    pub fn is_over(&self) -> bool {
        self.over
    }

    /// The frame to show now.
    fn frame(&self, clip: &Clip) -> i32 {
        clip.first.saturating_add(self.time.floor().clamp(0, frames_of(clip) - 1))
    }

    /// Goes on by one tick.
    fn advance(&mut self, clip: &Clip) {
        // How many of the smallest steps of `rest` are one of the smallest steps of
        // `time`.
        const WHOLE: i64 = Fx::ONE.raw() as i64 * TICKS_PER_SECOND as i64;
        // Even nonsense from the rules must not stop the game. A speed below zero
        // counts as none, and the two highest numbers still have a product that fits.
        let speed = clip.speed.max(Fx::ZERO);
        let times = self.speed.max(Fx::ZERO);
        let count = Fx::int(frames_of(clip));
        let new = i64::from(speed.raw()) * i64::from(times.raw())
            + i64::from(self.rest).clamp(0, WHOLE - 1);
        let time = i64::from(self.time.clamp(Fx::ZERO, count).raw()) + new / WHOLE;
        let end = i64::from(count.raw());
        self.over = !clip.repeat && time >= end;
        self.rest = if self.over { 0 } else { (new % WHOLE) as i32 };
        let time = if clip.repeat { time % end } else { time.min(end) };
        self.time = Fx::from_raw(time as i32);
    }

    /// What to show. The first frame stands for a name that the picture does not
    /// have, and is over at once, so that nothing waits for it forever.
    fn clip(&self, sheet: Option<&Sheet>) -> Clip {
        let last = |sheet: &Sheet| sheet.count() - 1;
        match &self.frames {
            Frames::All => Clip::new("", 0, sheet.map_or(0, last)),
            Frames::Range(first, last) => Clip::new("", *first, *last),
            Frames::Named(name) => match sheet.and_then(|sheet| sheet.clip(name)) {
                Some(clip) => clip.clone(),
                None => Clip { repeat: false, ..Clip::new("", 0, 0) },
            },
        }
    }
}

/// From 1 to 10,000.
fn frames_of(clip: &Clip) -> i32 {
    clip.last.saturating_sub(clip.first).clamp(0, 9_999) + 1
}

/// The part of a world that plays animations.
pub struct Animated<'a> {
    pub sprites: &'a mut Table<Sprite>,
    pub animations: &'a mut Table<Animation>,
    pub sheets: &'a [Sheet],
}

/// Runs at the end of every tick.
pub fn animate(world: Animated) {
    for (id, animation) in world.animations.iter_mut() {
        if let Some(sprite) = world.sprites.get_mut(id) {
            let clip = animation.clip(sheet_of(world.sheets, &sprite.picture));
            sprite.frame = animation.frame(&clip);
            animation.advance(&clip);
        }
    }
}

/// Shows the first frames of new objects, before their first tick.
pub fn begin_animations(world: Animated, sheets: &[Sheet], new: &[EntityId]) {
    for id in new.iter().copied() {
        if let (Some(animation), Some(sprite)) =
            (world.animations.get(id), world.sprites.get_mut(id))
        {
            sprite.frame = animation.frame(&animation.clip(sheet_of(sheets, &sprite.picture)));
        }
    }
}

/// How this picture is cut into frames, if it is.
pub fn sheet_of<'a>(sheets: &'a [Sheet], picture: &PictureFile) -> Option<&'a Sheet> {
    sheets.iter().find(|sheet| sheet.picture == picture.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frame that is reached after some ticks.
    fn after(ticks: u32, per_second: Fx, times: Fx, clip: Clip) -> (i32, bool) {
        let clip = Clip { speed: per_second, ..clip };
        let mut animation = Animation { speed: times, ..Animation::default() };
        for _ in 0..ticks {
            animation.advance(&clip);
        }
        (animation.frame(&clip), animation.is_over())
    }

    #[test]
    fn every_speed_is_taken_as_it_is() {
        let clip = Clip::new("", 0, 999);
        // Ten frames in every tick.
        assert_eq!(after(3, Fx::int(600), Fx::ONE, clip.clone()), (30, false));
        assert_eq!(after(3, Fx::int(3), Fx::int(200), clip.clone()), (30, false));
        let once = Clip { repeat: false, ..clip.clone() };
        assert_eq!(after(1, Fx::MAX, Fx::MAX, once), (999, true));
        assert!(after(1000, Fx::MAX, Fx::MAX, clip).0 < 1000);
    }
}
