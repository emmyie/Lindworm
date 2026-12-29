use std::collections::BTreeMap;

use lindworm_app::sound::{self, Effects, Sound, Speakers, Start, Tone};
use lindworm_link::{Heard, Soundscape};
use lindworm_world::TICKS_PER_SECOND;

/// How many seconds it takes to go from one music to the next.
const MUSIC_FADE: f32 = 1.0;
/// Everything else that ends early fades quickly, so that it does not click.
const FADE: f32 = 0.05;
/// What is quieter than this cannot be heard, and gets no voice of its own:
/// a world full of humming machines then costs only what can be heard.
const SILENT: f32 = 0.001;
/// Fewer voices than this are cheaper to look up by scanning than by sorting
/// and halving. Measured with the fix-sound harness.
const FEW_VOICES: usize = 32;
/// Above this many entry comparisons, sorting what goes on is cheaper than
/// scanning it once for every voice. Measured with the fix-sound harness.
const SCAN_UP_TO: usize = 16384;

/// Whether a sound is loud enough to be worth mixing.
fn is_heard(volume: f32) -> bool {
    volume > SILENT
}
/// Whether two tones are the same down to the last bit, so that sending one
/// again would change nothing. Bits, not `==`: -0.0 and 0.0 compare equal, but
/// can make the mixer write different bits.
fn same_tone(a: Tone, b: Tone) -> bool {
    a.volume.to_bits() == b.volume.to_bits()
        && a.pan.to_bits() == b.pan.to_bits()
        && a.pitch.to_bits() == b.pitch.to_bits()
}
/// Rules can ask for any volume, but nobody should be hurt by it.
const LOUDEST: f32 = 4.0;
const AS_IT_IS: Heard =
    Heard { file: String::new(), group: String::new(), volume: 1.0, pan: 0.0, pitch: 1.0 };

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
    /// The bus of each group of sounds. The two that most games have are there from the
    /// start, so that their effects are in place before anything is heard on them. A file
    /// that is tried out is on bus 0, which is left as it is.
    buses: BTreeMap<String, u32>,
}

struct Voice {
    file: String,
    number: u64,
    /// What the loudspeakers were last told, so that the same tone is not sent again.
    tone: Tone,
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
            buses: BTreeMap::from([("effects".to_owned(), 1), ("music".to_owned(), 2)]),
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
        if let (Some(voice), Some(speakers)) = (&mut self.sample, &mut self.speakers) {
            speakers.change(voice.number, tone);
            voice.tone = tone;
        }
    }

    pub fn get(&self, name: &str) -> Option<&Sound> {
        self.files.get(name)
    }

    /// Plays what is new in this tick, and goes on with the rest. Call it for every
    /// tick, in order.
    pub fn hear(&mut self, now: &Soundscape) {
        if now.played.is_empty() && now.going.is_empty() && self.going.is_empty() {
            // So that the next sound finds its bus as it should be.
            self.set_effects(now);
            return;
        }
        if !self.speakers.get_or_insert_with(Speakers::open).are_ready() {
            return;
        }
        let had_music = self.going.contains_key(&None);
        self.end_what_is_over(now);
        self.set_effects(now);
        for heard in loudest(&now.played) {
            // As with what goes on, only what can be heard gets a voice: at a master
            // volume of nothing, not even a one-shot does.
            if !is_heard(heard.volume.clamp(0.0, LOUDEST) * self.volume) {
                continue;
            }
            let bus = self.bus(&heard.group);
            self.start(heard, Start { bus, ..Start::default() });
        }
        for going in &now.going {
            let tone = self.tone(&going.heard);
            let known = self.going.get(&going.object).map(|voice| (voice.number, voice.tone));
            if let (Some((number, was)), Some(speakers)) = (known, &mut self.speakers) {
                if is_heard(tone.volume) {
                    // The same tone again would change nothing, so it is not sent.
                    if !same_tone(was, tone) {
                        speakers.change(number, tone);
                        if let Some(voice) = self.going.get_mut(&going.object) {
                            voice.tone = tone;
                        }
                    }
                } else {
                    // Out of earshot: it stops being mixed. If it comes near
                    // again, it starts where it would be by then.
                    speakers.stop(number, FADE);
                    self.going.remove(&going.object);
                }
                continue;
            }
            // Only what can be heard gets a voice, so that a world full of
            // humming machines costs only what is near enough to hear.
            if !is_heard(tone.volume) {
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
            let bus = self.bus(&going.heard.group);
            let start = Start { repeats: true, age, fade, bus };
            if let Some(voice) = self.start(&going.heard, start) {
                self.going.insert(going.object, voice);
            }
        }
    }

    /// Gives each group of sounds what happens to it now, before anything new is heard.
    fn set_effects(&mut self, now: &Soundscape) {
        let going = now.going.iter().map(|going| &going.heard);
        let named = now.effects.iter().map(|(group, _)| group);
        for group in now.played.iter().chain(going).map(|heard| &heard.group).chain(named) {
            self.bus(group);
        }
        let Some(speakers) = &mut self.speakers else { return };
        for (group, bus) in &self.buses {
            speakers.set_effects(*bus, effects_of(now, group));
        }
    }

    fn bus(&mut self, group: &str) -> u32 {
        if let Some(bus) = self.buses.get(group) {
            return *bus;
        }
        let bus = self.buses.len() as u32 + 1;
        self.buses.insert(group.to_owned(), bus);
        bus
    }

    fn end_what_is_over(&mut self, now: &Soundscape) {
        let Some(speakers) = &mut self.speakers else { return };
        if self.going.is_empty() {
            return;
        }
        // Scanning is cheaper with few voices to look up, or few entries to
        // scan through; sorting and halving pays off otherwise.
        if self.going.len() < FEW_VOICES || self.going.len() * now.going.len() <= SCAN_UP_TO {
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
            return;
        }
        // What goes on, sorted, so that each voice finds its place by halving
        // instead of scanning. Two entries for one object are both in it, as
        // they were in the scan; equal entries may be found in any order.
        let mut continues: Vec<(Option<u64>, &str)> = Vec::with_capacity(now.going.len());
        continues.extend(now.going.iter().map(|going| (going.object, going.heard.file.as_str())));
        continues.sort();
        self.going.retain(|object, voice| {
            let goes_on = continues.binary_search(&(*object, voice.file.as_str())).is_ok();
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
        is_started.then(|| Voice { file: heard.file.clone(), number, tone })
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

/// What happens to a group of sounds: the most of what is said for it and for all of them.
fn effects_of(now: &Soundscape, group: &str) -> Effects {
    let said = now.effects.iter().filter(|(name, _)| name == group || name == "all");
    said.fold(Effects::default(), |most, (_, effects)| {
        let hall = if effects.hall > most.hall { effects.hall_size } else { most.hall_size };
        let after = if effects.echo > most.echo { effects.echo_after } else { most.echo_after };
        Effects {
            dull: most.dull.max(effects.dull),
            hall: most.hall.max(effects.hall),
            hall_size: hall,
            echo: most.echo.max(effects.echo),
            echo_after: after,
        }
    })
}

/// The same sound many times at once is only louder. When ten things break in one
/// tick, one of them is enough.
fn loudest(played: &[Heard]) -> Vec<&Heard> {
    let mut found: Vec<&Heard> = Vec::new();
    for heard in played.iter().filter(|heard| is_heard(heard.volume)) {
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
        let heard = |file: &str, volume| Heard { file: file.to_owned(), volume, ..AS_IT_IS };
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
    fn a_group_gets_what_is_said_for_it_and_for_all() {
        let effects = |dull, hall, hall_size| lindworm_link::Effects {
            dull,
            hall,
            hall_size,
            echo: 0.0,
            echo_after: 0.3,
        };
        let now = Soundscape {
            effects: vec![
                ("all".to_owned(), effects(0.5, 0.2, 0.9)),
                ("effects".to_owned(), effects(0.1, 0.6, 0.4)),
            ],
            ..Soundscape::default()
        };
        let of = effects_of(&now, "effects");
        assert_eq!((of.dull, of.hall, of.hall_size), (0.5, 0.6, 0.4));
        let of = effects_of(&now, "music");
        assert_eq!((of.dull, of.hall, of.hall_size), (0.5, 0.2, 0.9));
    }

    #[test]
    fn what_cannot_be_heard_gets_no_voice() {
        // At the threshold itself there is no voice: this pins `>` and not `>=` in is_heard.
        assert!(!is_heard(0.0));
        assert!(!is_heard(SILENT));
        assert!(is_heard(0.01));
        assert!(is_heard(1.0));
    }

    #[test]
    fn a_sound_comes_from_where_it_is() {
        let mut player = SoundPlayer::default();
        player.set_volume(0.5);
        let heard = Heard { file: "hit.wav".to_owned(), volume: 0.8, pan: -0.6, ..AS_IT_IS };
        let heard = Heard { pitch: 1.5, ..heard };
        let tone = player.tone(&heard);
        assert_eq!((tone.volume, tone.pan, tone.pitch), (0.4, -0.6, 1.5));
    }
}
