use std::collections::BTreeMap;

use lindworm_app::sound::{self, Sound, Speakers, Start, Tone};
use lindworm_link::{Heard, Soundscape};
use lindworm_world::TICKS_PER_SECOND;

/// How many seconds it takes to go from one music to the next.
const MUSIC_FADE: f32 = 1.0;
/// Everything else that ends early fades quickly, so that it does not click.
const FADE: f32 = 0.05;
/// What is quieter than this cannot be heard.
const SILENT: f32 = 0.001;
/// Rules can ask for any volume, but nobody should be hurt by it.
const LOUDEST: f32 = 4.0;
const AS_IT_IS: Heard = Heard { file: String::new(), volume: 1.0, pan: 0.0, pitch: 1.0 };

/// Plays what there is to hear in a game.
pub struct SoundPlayer {
    /// How loud everything is, from 0 to 1.
    volume: f32,
    files: BTreeMap<String, Sound>,
    /// Opened for the first sound, as many games have none.
    speakers: Option<Speakers>,
    /// What goes on, with the object it comes from. The music comes from none.
    going: BTreeMap<Option<u64>, Voice>,
    /// A sound that is only tried out in the editor.
    sample: Option<Voice>,
    last_number: u64,
}

struct Voice {
    file: String,
    number: u64,
}

impl Default for SoundPlayer {
    fn default() -> SoundPlayer {
        SoundPlayer {
            volume: 1.0,
            files: BTreeMap::new(),
            speakers: None,
            going: BTreeMap::new(),
            sample: None,
            last_number: 0,
        }
    }
}

impl SoundPlayer {
    /// Adds a WAV or OGG file, or replaces it.
    ///
    /// # Errors
    ///
    /// If it is something else, or damaged.
    pub fn add(&mut self, name: &str, file: &[u8]) -> Result<(), String> {
        self.remove(name);
        self.files.insert(name.to_owned(), sound::read(file)?);
        Ok(())
    }

    pub fn remove(&mut self, name: &str) {
        self.files.remove(name);
    }

    /// Sets how loud everything is, from 0 to 1. What plays already follows with the
    /// next [`SoundPlayer::hear`], and a file that is tried out at once.
    pub fn set_volume(&mut self, volume: f32) {
        if self.volume == volume {
            return;
        }
        self.volume = volume;
        let tone = self.tone(&AS_IT_IS);
        if let (Some(voice), Some(speakers)) = (&self.sample, &mut self.speakers) {
            speakers.change(voice.number, tone);
        }
    }

    pub fn get(&self, name: &str) -> Option<&Sound> {
        self.files.get(name)
    }

    /// Plays what is new in this tick, and goes on with the rest. Call it for every
    /// tick, in order.
    pub fn hear(&mut self, now: &Soundscape) {
        if now.played.is_empty() && now.going.is_empty() && self.going.is_empty() {
            return;
        }
        if !self.speakers.get_or_insert_with(Speakers::open).are_ready() {
            return;
        }
        let had_music = self.going.contains_key(&None);
        self.end_what_is_over(now);
        for heard in loudest(&now.played) {
            self.start(heard, Start::default());
        }
        for going in &now.going {
            let tone = self.tone(&going.heard);
            if let (Some(voice), Some(speakers)) =
                (self.going.get(&going.object), &mut self.speakers)
            {
                speakers.change(voice.number, tone);
                continue;
            }
            // Something that has been going on for a while is not at its start, for
            // example when a run is watched from its middle.
            let is_next_music = going.object.is_none() && had_music;
            let age = going.age as f32 / TICKS_PER_SECOND as f32;
            let fade = match going.age {
                _ if is_next_music => MUSIC_FADE,
                0 | 1 => 0.0,
                _ => FADE,
            };
            let start = Start { repeats: true, age, fade };
            if let Some(voice) = self.start(&going.heard, start) {
                self.going.insert(going.object, voice);
            }
        }
    }

    fn end_what_is_over(&mut self, now: &Soundscape) {
        let Some(speakers) = &mut self.speakers else { return };
        self.going.retain(|object, voice| {
            let goes_on = now
                .going
                .iter()
                .any(|going| going.object == *object && going.heard.file == voice.file);
            if !goes_on {
                speakers.stop(voice.number, if object.is_none() { MUSIC_FADE } else { FADE });
            }
            goes_on
        });
    }

    /// Nothing if there is no such file, or if it is not ready yet.
    fn start(&mut self, heard: &Heard, start: Start) -> Option<Voice> {
        let sound = self.files.get(&heard.file)?;
        self.last_number += 1;
        let number = self.last_number;
        let tone = self.tone(heard);
        let is_started = self.speakers.as_mut()?.start(number, sound, tone, start);
        is_started.then(|| Voice { file: heard.file.clone(), number })
    }

    /// Stops everything. What still goes on starts again where it would be by then,
    /// with the next [`SoundPlayer::hear`].
    pub fn hush(&mut self) {
        self.going.clear();
        if let Some(speakers) = &mut self.speakers {
            speakers.stop_all(FADE);
        }
    }

    /// Lets go of the loudspeakers, until there is something to play again.
    pub fn close(&mut self) {
        self.going.clear();
        self.speakers = None;
    }

    // Trying out a file

    /// Plays a file as it is, or stops it if it is playing.
    pub fn try_out(&mut self, name: &str) {
        let was_playing = self.is_trying_out(name);
        if let (Some(voice), Some(speakers)) = (self.sample.take(), &mut self.speakers) {
            speakers.stop(voice.number, FADE);
        }
        if !was_playing {
            self.speakers.get_or_insert_with(Speakers::open);
            let heard = Heard { file: name.to_owned(), ..AS_IT_IS };
            self.sample = self.start(&heard, Start::default());
        }
    }

    pub fn is_trying_out(&self, name: &str) -> bool {
        self.sample.as_ref().is_some_and(|voice| voice.file == name && self.is_playing(voice))
    }

    /// Whether any file is tried out.
    pub fn has_sample(&self) -> bool {
        self.sample.as_ref().is_some_and(|voice| self.is_playing(voice))
    }

    fn tone(&self, heard: &Heard) -> Tone {
        let volume = heard.volume.clamp(0.0, LOUDEST) * self.volume;
        Tone { volume, pan: heard.pan, pitch: heard.pitch }
    }

    fn is_playing(&self, voice: &Voice) -> bool {
        self.speakers.as_ref().is_some_and(|speakers| speakers.is_playing(voice.number))
    }
}

/// The same sound many times at once is only louder. When ten things break in one
/// tick, one of them is enough.
fn loudest(played: &[Heard]) -> Vec<&Heard> {
    let mut found: Vec<&Heard> = Vec::new();
    for heard in played.iter().filter(|heard| heard.volume > SILENT) {
        match found.iter_mut().find(|known| known.file == heard.file) {
            Some(known) if known.volume >= heard.volume => {}
            Some(known) => *known = heard,
            None => found.push(heard),
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_sound_is_heard_once_per_tick() {
        let heard =
            |file: &str, volume| Heard { file: file.to_owned(), volume, pan: 0.0, pitch: 1.0 };
        let played = [
            heard("hit.wav", 0.2),
            heard("jump.wav", 1.0),
            heard("hit.wav", 0.9),
            heard("hit.wav", 0.4),
            heard("far.wav", 0.0),
        ];
        let found: Vec<_> =
            loudest(&played).iter().map(|heard| (heard.file.as_str(), heard.volume)).collect();
        assert_eq!(found, [("hit.wav", 0.9), ("jump.wav", 1.0)]);
    }

    #[test]
    fn a_sound_comes_from_where_it_is() {
        let mut player = SoundPlayer::default();
        player.set_volume(0.5);
        let heard = Heard { file: "hit.wav".to_owned(), volume: 0.8, pan: -0.6, pitch: 1.5 };
        let tone = player.tone(&heard);
        assert_eq!((tone.volume, tone.pan, tone.pitch), (0.4, -0.6, 1.5));
    }
}
