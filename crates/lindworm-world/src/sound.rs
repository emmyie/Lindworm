//! What there is to hear. Rules say what is played, and never learn how: a run must
//! be the same with and without loudspeakers.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Rng, StateHash, StateHasher, Table, Vec2, hash_fields};

use crate::acoustics::{self, Effects};
use crate::blocks::distance;
use crate::rebuild::Rebuild;
use crate::view::{Cameras, View};
use crate::{Blocks, Choice, Component, FieldValue, Kind, Objects, Place};

/// The name of a file in the folder `sounds` of the project, such as `jump.wav`.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct SoundFile(pub String);

impl From<&str> for SoundFile {
    fn from(name: &str) -> SoundFile {
        SoundFile(name.to_owned())
    }
}

impl SoundFile {
    /// The files that it is one of, which is mostly only one.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        SoundFile::names_in(&self.0)
    }

    /// The files in a text such as `step1.wav, step2.wav`.
    pub fn names_in(text: &str) -> impl Iterator<Item = &str> {
        text.split(',').map(str::trim).filter(|name| !name.is_empty())
    }
}

impl StateHash for SoundFile {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.0.hash_into(hasher);
    }
}

impl FieldValue for SoundFile {
    const KIND: Kind = Kind::Sound;

    fn to_text(&self, _: &Objects) -> String {
        self.0.clone()
    }

    fn from_text(text: &str, _: &Objects) -> Option<SoundFile> {
        Some(text.into())
    }
}

/// How often a [`Sound`] is played.
#[derive(Choice, Default, Debug)]
pub enum Play {
    /// As soon as the object is there. It is heard to its end, even if the object is
    /// removed.
    #[default]
    Once,
    /// Again and again, for as long as the object is there.
    Loop,
    /// As the music of the game. It goes on until other music starts, also when the
    /// object is gone. The same music does not start over.
    Music,
}

/// Plays a sound. The place of the object says where it comes from.
#[derive(Component, Debug)]
pub struct Sound {
    /// A WAV or OGG file in the folder `sounds`. With several, such as `step1.wav, step2.wav`,
    /// it is one of them by chance, and never the same twice in a row.
    pub file: SoundFile,
    /// Once, again and again for as long as the object is there, or as the music of
    /// the game, which goes on until other music starts.
    pub play: Play,
    /// 1 is as loud as the file.
    #[default(1)]
    #[range(0..=1)]
    pub volume: Fx,
    /// 2 is an octave higher, and twice as fast.
    #[default(1)]
    #[range(0.5..=2)]
    pub pitch: Fx,
    /// How much the pitch changes by chance. With a little of it, a sound that is
    /// played often does not get boring.
    #[range(0..=0.5)]
    pub vary: Fx,
    /// How far from the middle of the view it can be heard. With 0, it does not
    /// matter where the object is.
    pub reach: Fx,
    /// All sounds of a group get louder and quieter together. Without a name, it is
    /// `effects`, or `music` for music.
    #[name]
    pub group: String,
    /// How many ticks ago it started.
    #[hidden]
    pub age: u32,
}

impl Sound {
    /// A file in the folder `sounds`, played as it is.
    pub fn of(file: impl Into<SoundFile>) -> Sound {
        Sound { file: file.into(), ..Sound::default() }
    }

    fn group(&self) -> &str {
        match self.play {
            _ if !self.group.is_empty() => &self.group,
            Play::Music => "music",
            Play::Once | Play::Loop => "effects",
        }
    }
}

impl From<&str> for Sound {
    fn from(file: &str) -> Sound {
        Sound::of(file)
    }
}

impl From<SoundFile> for Sound {
    fn from(file: SoundFile) -> Sound {
        Sound::of(file)
    }
}

/// Plays sounds, and knows how loud each group of them is.
#[derive(Clone, Default)]
pub struct Sounds {
    /// What was started during this tick.
    played: Vec<Played>,
    music: Option<Sound>,
    /// The groups whose volume was changed.
    groups: Vec<Group>,
    /// Which one it was last of several files.
    picks: Vec<Pick>,
    /// The groups that rules changed the sound of.
    effects: Vec<(String, Effects)>,
}

impl StateHash for Sounds {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Sounds { played, music, groups, picks, effects } = self;
        played.hash_into(hasher);
        music.hash_into(hasher);
        groups.hash_into(hasher);
        // These came later. The hashes that games have stored before stay the same.
        if !picks.is_empty() {
            picks.hash_into(hasher);
        }
        for (group, effects) in effects {
            group.hash_into(hasher);
            effects.hash_into(hasher);
        }
    }
}

#[derive(Clone)]
struct Pick {
    files: SoundFile,
    last: u32,
    /// How often one was chosen.
    count: u32,
}
hash_fields!(Pick { files, last, count });

impl Rebuild for Sounds {
    fn rebuilt(&self) -> Sounds {
        let Sounds { played, music, groups, picks, effects } = self;
        let (played, music) = (played.clone(), music.clone());
        let (groups, picks, effects) = (groups.clone(), picks.clone(), effects.clone());
        Sounds { played, music, groups, picks, effects }
    }
}

#[derive(Clone)]
struct Played {
    sound: Sound,
    place: Option<Vec2>,
}
hash_fields!(Played { sound, place });

#[derive(Clone)]
struct Group {
    name: String,
    volume: Fx,
}
hash_fields!(Group { name, volume });

impl Sounds {
    /// Plays a sound once, equally loud on both sides.
    ///
    /// ```
    /// # use lindworm_world::{Fx, Sound, Sounds, fx};
    /// # let mut sounds = Sounds::default();
    /// sounds.play("jump.wav");
    /// sounds.play(Sound { volume: fx!(0.5), vary: fx!(0.1), ..Sound::of("step.wav") });
    /// ```
    pub fn play(&mut self, sound: impl Into<Sound>) {
        self.add(sound.into(), None);
    }

    /// Plays a sound once, at a place in the world. The further it is away from the
    /// middle of the view, the quieter it is. If the sound does not say how far it
    /// [reaches](Sound::reach), it can be heard a little beyond the edge of the view.
    pub fn play_at(&mut self, sound: impl Into<Sound>, place: Vec2) {
        self.add(sound.into(), Some(place));
    }

    fn add(&mut self, sound: Sound, place: Option<Vec2>) {
        let file = self.pick(sound.file);
        self.played.push(Played { sound: Sound { file, play: Play::Once, ..sound }, place });
    }

    /// One of several files. The chance is not that of the rules, so that a sound never
    /// changes what happens.
    fn pick(&mut self, files: SoundFile) -> SoundFile {
        let names: Vec<&str> = files.names().collect();
        let count = names.len() as u32;
        if count < 2 {
            return files;
        }
        let known = self.picks.iter().position(|pick| pick.files == files);
        let known = known.unwrap_or_else(|| {
            self.picks.push(Pick { files: files.clone(), last: count, count: 0 });
            self.picks.len() - 1
        });
        let pick = &mut self.picks[known];
        let mut chance = Rng::new(pick.count.into(), count.into());
        // Among all but the last one, which is only one of them after the first time.
        let is_first = pick.last >= count;
        let chosen = chance.below(if is_first { count } else { count - 1 });
        pick.last = chosen + u32::from(!is_first && chosen >= pick.last);
        pick.count = pick.count.wrapping_add(1);
        let chosen = names.into_iter().zip(0..).find(|(_, number)| *number == pick.last);
        chosen.map_or_else(SoundFile::default, |(name, _)| SoundFile::from(name))
    }

    /// Plays this again and again, and fades out the music from before. If it is
    /// already playing, it goes on.
    pub fn play_music(&mut self, music: impl Into<Sound>) {
        let music = music.into();
        let is_it = |last: &Sound| {
            last.file == music.file || music.file.names().any(|name| name == last.file.0)
        };
        let last = self.music.take().filter(is_it);
        let (file, age) = match last {
            Some(last) => (last.file, last.age),
            None => (self.pick(music.file), 0),
        };
        self.music = Some(Sound { file, play: Play::Music, age, ..music });
    }

    /// Fades the music out.
    pub fn stop_music(&mut self) {
        self.music = None;
    }

    /// The file of the music that is playing.
    pub fn music(&self) -> Option<&str> {
        self.music.as_ref().map(|music| music.file.0.as_str())
    }

    /// How loud all sounds of a group are. 1 is as loud as they were made. Sounds are
    /// in the group `effects` and music in the group `music`, if they do not name
    /// another one. The group `all` is every sound.
    pub fn set_volume(&mut self, group: &str, volume: Fx) {
        match self.groups.iter_mut().find(|known| known.name == group) {
            Some(known) => known.volume = volume,
            None => self.groups.push(Group { name: group.to_owned(), volume }),
        }
    }

    pub fn volume(&self, group: &str) -> Fx {
        let known = self.groups.iter().find(|known| known.name == group);
        known.map_or(Fx::ONE, |known| known.volume)
    }

    /// All groups whose volume was changed. A finished game keeps them for the next
    /// start.
    pub fn volumes(&self) -> Vec<(String, Fx)> {
        self.groups.iter().map(|group| (group.name.clone(), group.volume)).collect()
    }

    /// Changes how all sounds of a group are heard, until it is set again: muffled, in a
    /// large room or with an echo. The group `all` is every sound. Areas with the
    /// component [`Acoustics`](crate::Acoustics) come on top: of each effect, the most
    /// counts. `Effects::default()` takes it away again.
    pub fn set_effects(&mut self, group: &str, effects: Effects) {
        self.effects.retain(|(known, _)| known != group);
        if !effects.is_plain() {
            self.effects.push((group.to_owned(), effects));
        }
    }

    /// What was set with [`Sounds::set_effects`] for a group.
    pub fn effects(&self, group: &str) -> Effects {
        let known = self.effects.iter().find(|(known, _)| known == group);
        known.map_or_else(Effects::default, |(_, effects)| *effects)
    }

    pub(crate) fn all_effects(&self) -> &[(String, Effects)] {
        &self.effects
    }

    pub(crate) fn begin_tick(&mut self) {
        self.played.clear();
        if let Some(music) = &mut self.music {
            music.age = music.age.saturating_add(1);
        }
    }
}

/// What it takes to play the sounds of objects.
pub struct Sounding<'a> {
    pub objects: &'a Objects,
    pub place: &'a Table<Place>,
    pub sound: &'a mut Table<Sound>,
    pub sounds: &'a mut Sounds,
}

/// Runs at the end of every tick, and starts the sounds of new objects.
pub fn play_objects(world: Sounding) {
    for (id, sound) in world.sound.iter_mut() {
        if sound.age == 0 {
            match sound.play {
                Play::Once => {
                    let place = world.objects.place(world.place, id).position;
                    let has_place = sound.reach > Fx::ZERO;
                    world.sounds.add(sound.clone(), has_place.then_some(place));
                }
                Play::Loop => {}
                Play::Music => world.sounds.play_music(sound.clone()),
            }
        }
        sound.age = sound.age.saturating_add(1);
    }
}

/// Everything there is to hear after a tick. Like a [`Picture`](crate::Picture), it
/// follows from the state alone.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Soundscape {
    /// What started during this tick, and is heard once.
    pub played: Vec<Heard>,
    /// What goes on until it is no longer in this list.
    pub going: Vec<Going>,
    /// What happens to the sounds of each group that something happens to. The group `all`
    /// is every sound.
    pub effects: Vec<(String, Effects)>,
}

/// A sound that goes on.
#[derive(Clone, PartialEq, Debug)]
pub struct Going {
    /// Which object it comes from. The music comes from none.
    pub object: Option<EntityId>,
    /// How many ticks ago it started.
    pub age: u32,
    pub heard: Heard,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Heard {
    /// A file in the folder `sounds`.
    pub file: String,
    /// Which sounds it belongs to.
    pub group: String,
    pub volume: Fx,
    pub pitch: Fx,
    /// Where it comes from, seen from the middle of the view, and how far away it can
    /// be heard. Nothing if it is everywhere the same.
    pub place: Option<(Vec2, Fx)>,
}

impl Soundscape {
    pub fn new(blocks: &Blocks) -> Soundscape {
        let sounds = blocks.sounds;
        let mut views = Cameras::of(blocks).views();
        // Nobody stands where a map in the corner looks.
        views.retain(|view| !view.is_small);
        let played = (0..).zip(&sounds.played).map(|(number, played)| {
            let chance = Rng::new(blocks.tick.into(), number);
            heard(blocks, &views, &played.sound, played.place, chance)
        });
        let mut going = Vec::new();
        for (id, sound) in blocks.sound.iter() {
            // While the game is paused, nothing in it makes a noise.
            if matches!(sound.play, Play::Loop) && sound.age > 0 && !blocks.is_paused {
                let place = blocks.objects.place(blocks.place, id).position;
                let place = (sound.reach > Fx::ZERO).then_some(place);
                let heard = heard(blocks, &views, sound, place, Rng::new(id.to_bits(), 0));
                going.push(Going { object: Some(id), age: sound.age - 1, heard });
            }
        }
        if let Some(music) = &sounds.music {
            let heard = heard(blocks, &views, music, None, Rng::new(0, 0));
            going.push(Going { object: None, age: music.age, heard });
        }
        Soundscape { played: played.collect(), going, effects: acoustics::wanted(blocks, &views) }
    }
}

/// The chance is not that of the rules, so that a sound never changes what happens.
///
/// If several players share the window, each sound is heard as by the one who is closest to it.
fn heard(
    blocks: &Blocks,
    views: &[View],
    sound: &Sound,
    place: Option<Vec2>,
    mut chance: Rng,
) -> Heard {
    let group = blocks.sounds.volume(sound.group()).saturating_mul(blocks.sounds.volume("all"));
    // What goes on was not picked when it started, so it has to be the same one every time, and
    // comes before all else that is left to chance.
    let names: Vec<&str> = sound.file.names().collect();
    let file = if names.len() < 2 {
        sound.file.0.clone()
    } else {
        let chosen = chance.below(names.len() as u32);
        let found = names.into_iter().zip(0..).find(|(_, number)| *number == chosen);
        found.map_or_else(String::new, |(name, _)| name.to_owned())
    };
    let vary = sound.vary.clamp(Fx::ZERO, Fx::ONE);
    let varied = if vary > Fx::ZERO { chance.between(-vary, vary) } else { Fx::ZERO };
    let from_view = |place: Vec2| {
        let ways = views.iter().map(|view| {
            let way = distance(view.center, place);
            let reach = if sound.reach > Fx::ZERO {
                sound.reach
            } else {
                view.height.saturating_mul(Fx::ratio(3, 2))
            };
            (way, reach)
        });
        ways.min_by_key(|(way, _)| way.length_squared()).unwrap_or_default()
    };
    Heard {
        file,
        group: sound.group().to_owned(),
        volume: sound.volume.saturating_mul(group),
        pitch: sound.pitch.saturating_mul(Fx::ONE + varied),
        place: place.map(from_view),
    }
}
