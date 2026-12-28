use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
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
    #[hidden]
    pub shown: Shown,
}

/// Which frames have just appeared.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Shown {
    /// Whether the first one was there since the animation started.
    has_begun: bool,
    /// The newest one, counted from the first of the animation.
    last: i32,
    /// How many came with it, of how many that there are.
    new: i32,
    of: i32,
    /// How many come in the next tick.
    next: i32,
}

/// What the editor shows.
impl fmt::Debug for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.has_begun {
            write!(f, "{} of {}", self.last + 1, self.of)
        } else {
            f.write_str("none")
        }
    }
}

/// Nothing. It follows from how the time and the speed were in the ticks before, which are in
/// the hashes of those. So a game keeps the hashes that it stored before there was any of this.
impl StateHash for Shown {
    fn hash_into(&self, _: &mut StateHasher) {}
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
        self.shown = Shown::default();
    }

    /// Whether this frame has just appeared, for example that of a step or a blow. It is true
    /// for one tick each time. Frames are counted from 0, which is the first of the animation
    /// that plays.
    ///
    /// ```
    /// # use lindworm_world::{Animation, EntityId};
    /// # extern crate lindworm_world as lindworm;
    /// # lindworm::project! { components {} systems {} }
    /// # fn walk(world: &mut World, id: EntityId) {
    /// if world.animation[id].reaches(2) {
    ///     world.sounds.play("step.wav");
    /// }
    /// # }
    /// ```
    pub fn reaches(&self, frame: i32) -> bool {
        let Shown { last, new, of, .. } = self.shown;
        // A fast one can skip some, which also count.
        (0..of).contains(&frame) && (last - frame).rem_euclid(of) < new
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
        const WHOLE: i64 = Fx::ONE.raw() * TICKS_PER_SECOND as i64;
        // Even nonsense from the rules must not stop the game. A speed below zero
        // counts as none, and a product that does not fit stops at the largest number.
        let count = frames_of(clip);
        self.shown = Shown {
            has_begun: true,
            last: self.time.floor().clamp(0, count - 1),
            new: if self.shown.has_begun { self.shown.next.min(count) } else { 1 },
            of: count,
            next: 0,
        };
        let speed = clip.speed.max(Fx::ZERO);
        let times = self.speed.max(Fx::ZERO);
        let count = Fx::int(frames_of(clip));
        let rest = i64::from(self.rest).clamp(0, WHOLE - 1);
        let new = speed.raw().saturating_mul(times.raw()).saturating_add(rest);
        let time = self.time.clamp(Fx::ZERO, count).raw() + new / WHOLE;
        let end = count.raw();
        self.over = !clip.repeat && time >= end;
        let now = (time / Fx::ONE.raw()).min(i64::from(i32::MAX)) as i32;
        let now = if clip.repeat { now } else { now.min(frames_of(clip) - 1) };
        self.shown.next = now - self.shown.last;
        self.rest = if self.over { 0 } else { (new % WHOLE) as i32 };
        let time = if clip.repeat { time % end } else { time.min(end) };
        self.time = Fx::from_raw(time);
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
    let mut lookup = SheetLookup::new(world.sheets);
    for (id, animation) in world.animations.iter_mut() {
        if let Some(sprite) = world.sprites.get_mut(id) {
            let clip = animation.clip(lookup.get(&sprite.picture));
            sprite.frame = animation.frame(&clip);
            animation.advance(&clip);
        }
    }
}

/// Shows the first frames of new objects, before their first tick.
pub fn begin_animations(world: Animated, sheets: &[Sheet], new: &[EntityId]) {
    let mut lookup = SheetLookup::new(sheets);
    for id in new.iter().copied() {
        if let (Some(animation), Some(sprite)) =
            (world.animations.get(id), world.sprites.get_mut(id))
        {
            sprite.frame = animation.frame(&animation.clip(lookup.get(&sprite.picture)));
        }
    }
}

/// How this picture is cut into frames, if it is.
pub fn sheet_of<'a>(sheets: &'a [Sheet], picture: &PictureFile) -> Option<&'a Sheet> {
    sheets.iter().find(|sheet| sheet.picture == picture.0)
}

/// Looks up sheets in one operation, indexing them only when linear lookups add up.
pub(crate) struct SheetLookup<'a> {
    sheets: &'a [Sheet],
    index: Option<Vec<u32>>,
    linear: u32,
}

impl<'a> SheetLookup<'a> {
    const LINEAR: u32 = 8;

    pub(crate) fn new(sheets: &'a [Sheet]) -> SheetLookup<'a> {
        SheetLookup { sheets, index: None, linear: 0 }
    }

    #[expect(clippy::disallowed_types, reason = "checks a sheet position before indexing")]
    fn sheet(&self, at: u32) -> Option<&'a Sheet> {
        let at = usize::try_from(at).ok()?;
        self.sheets.get(at)
    }

    pub(crate) fn get(&mut self, picture: &PictureFile) -> Option<&'a Sheet> {
        // A short list is cheaper to scan than to index. A list too long for u32 positions stays
        // linear, which keeps its behavior unchanged on 64-bit targets.
        if self.index.is_none()
            && self.linear >= Self::LINEAR
            && let Some(count) =
                u32::try_from(self.sheets.len()).ok().filter(|count| *count > Self::LINEAR)
        {
            let mut index: Vec<u32> = (0..count).collect();
            // The original position breaks ties and keeps the first sheet first.
            index.sort_by(|one, other| {
                let one_picture = self.sheet(*one).map(|sheet| sheet.picture.as_str());
                let other_picture = self.sheet(*other).map(|sheet| sheet.picture.as_str());
                one_picture.cmp(&other_picture).then_with(|| one.cmp(other))
            });
            self.index = Some(index);
        }
        if let Some(index) = &self.index {
            let at = index.partition_point(|at| {
                self.sheet(*at).is_some_and(|sheet| sheet.picture.as_str() < picture.0.as_str())
            });
            let sheet = index.get(at).and_then(|at| self.sheet(*at))?;
            return (sheet.picture.as_str() == picture.0.as_str()).then_some(sheet);
        }
        self.linear = self.linear.saturating_add(1);
        sheet_of(self.sheets, picture)
    }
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

    /// A step must be heard once for each time that its frame comes, however fast it is.
    #[test]
    fn a_frame_is_reached_once_in_every_round() {
        for speed in [7, 24, 60, 90, 200] {
            let clip = Clip { speed: Fx::int(speed), ..Clip::new("", 5, 9) };
            let mut animation = Animation::default();
            let mut reached = [0; 5];
            let mut before = None;
            for _ in 0..600 {
                let shown = animation.frame(&clip) - clip.first;
                animation.advance(&clip);
                if before != Some(shown) {
                    assert!(animation.reaches(shown), "frame {shown} at {speed} per second");
                }
                before = Some(shown);
                for (count, frame) in reached.iter_mut().zip(0..) {
                    *count += u32::from(animation.reaches(frame));
                }
                assert!(!animation.reaches(5) && !animation.reaches(-1));
            }
            // Ten seconds, and five frames in each round. The last round may be cut short.
            let rounds = (speed * 2) as u32;
            let is_right = |count: &u32| count.abs_diff(rounds) <= 1;
            assert!(reached.iter().all(is_right), "{reached:?} at {speed} per second");
        }
    }

    #[test]
    fn the_editor_says_which_frame_is_there() {
        let mut animation = Animation { time: Fx::int(2), ..Animation::default() };
        assert_eq!(format!("{:?}", animation.shown), "none");
        animation.advance(&Clip::new("", 5, 9));
        assert_eq!(format!("{:?}", animation.shown), "3 of 5");
    }

    #[test]
    fn an_animation_that_ends_reaches_its_last_frame_once() {
        let clip = Clip { repeat: false, speed: Fx::int(30), ..Clip::new("", 0, 3) };
        let mut animation = Animation::default();
        let mut count = 0;
        for _ in 0..60 {
            animation.advance(&clip);
            count += u32::from(animation.reaches(3));
        }
        assert_eq!((count, animation.is_over()), (1, true));
    }

    fn sheet(name: &str, columns: i32) -> Sheet {
        Sheet { columns, ..Sheet::new(name) }
    }

    #[test]
    fn lookup_keeps_the_first_duplicate() {
        let sheets: Vec<_> = [sheet("same.png", 1), sheet("other.png", 2), sheet("same.png", 3)]
            .into_iter()
            .chain((0..9).map(|number| sheet(&format!("sheet-{number}.png"), number)))
            .collect();
        let (same, other) = (PictureFile::from("same.png"), PictureFile::from("other.png"));
        let mut lookup = SheetLookup::new(&sheets);
        for _ in 0..SheetLookup::LINEAR + 2 {
            assert_eq!(lookup.get(&same).map(|sheet| sheet.columns), Some(1));
            assert_eq!(lookup.get(&other).map(|sheet| sheet.columns), Some(2));
        }
        assert!(lookup.index.is_some());
    }

    #[test]
    fn lookup_keeps_missing_sheets_missing() {
        let sheets = [sheet("one.png", 1), sheet("two.png", 2)];
        let missing = PictureFile::from("missing.png");
        let mut lookup = SheetLookup::new(&sheets);
        for _ in 0..SheetLookup::LINEAR + 2 {
            assert_eq!(lookup.get(&missing), None);
        }
        assert!(lookup.index.is_none());
    }

    #[test]
    fn lookup_handles_distinct_pictures_in_any_order() {
        let sheets: Vec<_> =
            (0..32).map(|number| sheet(&format!("sheet-{number}.png"), number)).collect();
        let mut lookup = SheetLookup::new(&sheets);
        for number in (0..32).chain((0..32).rev()) {
            let picture = PictureFile::from(format!("sheet-{number}.png").as_str());
            assert_eq!(lookup.get(&picture), sheet_of(&sheets, &picture));
        }
        assert_eq!(lookup.get(&PictureFile::from("missing.png")), None);
        assert!(lookup.index.is_some());
        assert!(lookup.sheet(u32::MAX).is_none());
    }

    fn advance_linearly(
        sprites: &mut Table<Sprite>,
        animations: &mut Table<Animation>,
        sheets: &[Sheet],
    ) {
        for (id, animation) in animations.iter_mut() {
            if let Some(sprite) = sprites.get_mut(id) {
                let clip = animation.clip(sheet_of(sheets, &sprite.picture));
                sprite.frame = animation.frame(&clip);
                animation.advance(&clip);
            }
        }
    }

    #[test]
    fn animation_matches_linear_lookup() {
        let sheets: Vec<_> = (0..12)
            .map(|number| sheet(&format!("sheet-{number}.png"), number % 4 + 1))
            .chain([sheet("sheet-0.png", 4)])
            .collect();
        let mut pool = lindworm_sim::Pool::new();
        let mut sprites = Table::new();
        let mut animations = Table::new();
        let mut expected_sprites = Table::new();
        let mut expected_animations = Table::new();
        for number in 0..24 {
            let id = pool.add(());
            let name = if number % 5 == 0 {
                "missing.png".to_owned()
            } else {
                format!("sheet-{}.png", number % 12)
            };
            for (sprites, animations) in
                [(&mut sprites, &mut animations), (&mut expected_sprites, &mut expected_animations)]
            {
                sprites.set(id, Sprite { picture: name.as_str().into(), ..Sprite::default() });
                animations.set(id, Animation::default());
            }
        }
        for _ in 0..3 {
            animate(Animated {
                sprites: &mut sprites,
                animations: &mut animations,
                sheets: &sheets,
            });
            advance_linearly(&mut expected_sprites, &mut expected_animations, &sheets);
            for (id, sprite) in sprites.iter() {
                let animation = animations.get(id).unwrap();
                let expected = expected_animations.get(id).unwrap();
                assert_eq!(sprite.frame, expected_sprites.get(id).unwrap().frame);
                assert_eq!(
                    (animation.time, animation.rest, animation.over, animation.shown),
                    (expected.time, expected.rest, expected.over, expected.shown)
                );
            }
        }
    }
}
