//! The sounds in a project, and what is heard of a run.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use lindworm_link::Soundscape;
use lindworm_player::SoundPlayer;
use lindworm_world::Part;

use crate::actions::part;
use crate::assets::{Asset, KnownFiles};
use crate::names::title;
use crate::outline::At;
use crate::project::files::name;
use crate::project::{Folder, OnDisk};
use crate::workspace::Workspace;

/// How long the loudspeakers stay open while there is nothing to hear.
const REST: Duration = Duration::from_secs(3);

/// How loud the user wants the editor to be. It has nothing to do with the volumes in
/// a game.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Loudness {
    /// From 0 to 1.
    pub volume: f32,
    /// Whether runs are silent. A file can still be tried out.
    pub is_muted: bool,
}

impl Default for Loudness {
    fn default() -> Loudness {
        Loudness { volume: 0.5, is_muted: false }
    }
}

#[derive(Default)]
pub struct SoundFiles {
    pub player: SoundPlayer,
    pub loudness: Loudness,
    files: KnownFiles,
    /// Something of the run can still be heard.
    is_playing: bool,
    last_use: Option<Instant>,
    /// What the run wanted to play that is not there.
    missing: BTreeSet<String>,
}

impl SoundFiles {
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.files.names()
    }

    pub fn exists(&self, name: &str) -> bool {
        self.files.exists(name)
    }

    pub fn problem(&self, name: &str) -> Option<&str> {
        self.files.problem(name)
    }

    pub fn missing(&self) -> impl Iterator<Item = &String> {
        self.missing.iter().filter(|name| !self.exists(name))
    }

    /// Changes together with the files of this kind.
    pub fn version(&self) -> u64 {
        self.files.version()
    }

    /// Loads what is new or has changed.
    pub fn refresh(&mut self, folder: &Folder, on_disk: &OnDisk) {
        let player = &mut self.player;
        self.files.refresh(Asset::Sound, folder, on_disk, |name, file| match file {
            Some(file) => player.add(name, file),
            None => {
                player.remove(name);
                Ok(())
            }
        });
    }

    /// Plays what is new in a run. `is_moving` says whether it goes on right now.
    pub fn hear(&mut self, news: Vec<Soundscape>, is_moving: bool) {
        let Loudness { volume, is_muted } = self.loudness;
        // Ears notice small differences more if it is quiet.
        self.player.set_volume(volume * volume);
        for now in news {
            self.note_missing(&now);
            if is_moving && !is_muted {
                self.player.hear(&now);
                self.is_playing = true;
            }
        }
        if (!is_moving || is_muted) && std::mem::take(&mut self.is_playing) {
            self.player.hush();
        }
        if self.is_playing || self.player.has_sample() {
            self.last_use = Some(Instant::now());
        } else if self.last_use.is_some_and(|last| last.elapsed() > REST) {
            self.last_use = None;
            self.player.close();
        }
    }

    fn note_missing(&mut self, now: &Soundscape) {
        let going = now.going.iter().map(|going| &going.heard);
        for heard in now.played.iter().chain(going) {
            // Without a name, nothing was chosen yet.
            if !heard.file.is_empty() && !self.exists(&heard.file) {
                self.missing.insert(heard.file.clone());
            }
        }
    }

    /// Plays a file to the user, or stops it.
    pub fn try_out(&mut self, name: &str) {
        self.player.try_out(name);
        self.last_use = Some(Instant::now());
    }

    /// A new run or new code may not play it any more.
    pub fn forget_missing(&mut self) {
        self.missing.clear();
    }
}

impl Workspace {
    /// Makes an object that plays a sound as soon as it is there.
    pub fn add_sound_object(&mut self, sound: &str, at: At) {
        let stem = name(sound).rsplit_once('.').map_or(sound, |(stem, _)| stem);
        let part: Part = part("sound", &[("file", sound)]);
        let name = title(&stem.replace(['-', ' '], "_"));
        self.add_object_with(&name, None, at, vec![part], Vec::new());
    }

    /// How far away the sound of an object can be heard, if that is limited.
    pub fn reach_of(&self, id: u32) -> Option<f32> {
        let object = self.document.whole(self.object(id)?);
        let reach = object.part("sound")?.field("reach")?.parse().ok();
        reach.filter(|reach| *reach > 0.0)
    }
}

#[cfg(test)]
pub mod tests {
    use std::fs;

    use lindworm_link::Heard;
    use lindworm_world::SceneObject;

    use super::*;
    use crate::findings::Goal;
    use crate::trial::Bench;

    /// A WAV file with a tenth of a second of silence.
    pub fn silence() -> Vec<u8> {
        const RATE: u32 = 8000;
        let bytes = RATE / 10 * 2;
        let mut file = b"RIFF".to_vec();
        file.extend((36 + bytes).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        file.extend([1u16, 1].map(u16::to_le_bytes).concat());
        file.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
        file.extend([2u16, 16].map(u16::to_le_bytes).concat());
        file.extend(b"data");
        file.extend(bytes.to_le_bytes());
        file.resize(file.len() + bytes as usize, 0);
        file
    }

    /// A bell that an object and the code play.
    fn bell(name: &str) -> Bench {
        let mut bench = Bench::empty(name, "Bells");
        let workspace = &mut bench.workspace;
        let folder = workspace.folder.path("sounds/big");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("bell.wav"), silence()).unwrap();
        workspace.look_at_files();
        workspace.add_sound_object("big/bell.wav", [1.0, 2.0]);
        workspace.selection.clear();
        workspace.new_component("Ring", "src").unwrap();
        let code = "pub fn ring(world: &mut World) { world.sounds.play(\"big/bell.wav\") }\n";
        workspace.code.current().unwrap().edit.insert(code);
        assert!(workspace.save());
        workspace.look_at_files();
        bench
    }

    fn file_of(workspace: &Workspace) -> &str {
        let is_bell = |object: &&SceneObject| object.part("sound").is_some();
        let bell = workspace.document.scene().objects.iter().find(is_bell).unwrap();
        bell.part("sound").unwrap().field("file").unwrap()
    }

    #[test]
    fn everything_follows_a_renamed_sound() {
        let mut bench = bell("rename-sound");
        assert!(bench.workspace.findings().is_empty());
        let before = bench.state();
        bench.workspace.rename_file("sounds/big/bell.wav", "gong").unwrap();
        assert_eq!(file_of(&bench.workspace), "big/gong.wav");
        assert!(bench.workspace.code_text("ring.rs").unwrap().contains("\"big/gong.wav\""));
        assert!(bench.workspace.findings().is_empty());
        bench.workspace.save();
        bench.check_undo(&before);

        bench.workspace.move_file("sounds/big/bell.wav", "sounds").unwrap();
        assert_eq!(file_of(&bench.workspace), "bell.wav");
        assert!(bench.workspace.move_file("sounds/bell.wav", "").unwrap_err().contains("Sounds"));
        assert!(bench.workspace.rename_file("sounds", "noise").is_err());
    }

    /// An object can name several sounds, and one of them is played by chance.
    #[test]
    fn each_sound_of_a_list_is_a_sound_of_its_own() {
        let mut bench = bell("sound-list");
        let workspace = &mut bench.workspace;
        fs::write(workspace.folder.path("sounds/ding.wav"), silence()).unwrap();
        workspace.look_at_files();
        let object = workspace.document.scene().objects[0].id;
        let list = vec![(object, "ding.wav, big/bell.wav".to_owned())];
        workspace.set_fields("sound", "file", list, None);
        assert_eq!(workspace.findings().len(), 0);
        workspace.save();
        workspace.rename_file("sounds/big/bell.wav", "gong").unwrap();
        assert_eq!(file_of(workspace), "ding.wav, big/gong.wav");
        assert_eq!(workspace.deletion("sounds/ding.wav").unwrap().without_sound, ["Bell"]);
        fs::remove_file(workspace.folder.path("sounds/ding.wav")).unwrap();
        workspace.look_at_files();
        let found: Vec<String> = workspace.findings().into_iter().map(|it| it.text).collect();
        assert_eq!(found, ["There is no sound ding.wav"]);
    }

    #[test]
    fn missing_and_damaged_sounds_are_found() {
        let mut bench = bell("missing-sound");
        let deletion = bench.workspace.deletion("sounds/big").unwrap();
        assert_eq!(deletion.without_sound, ["Bell"]);
        assert_eq!(deletion.uses, [("ring.rs".to_owned(), 1)]);
        let root = bench.root.join("sounds");
        fs::rename(root.join("big/bell.wav"), root.join("bell.wav")).unwrap();
        fs::write(root.join("song.ogg"), "no music").unwrap();
        let workspace = &mut bench.workspace;
        workspace.look_at_files();
        let texts = |workspace: &Workspace| {
            let findings = workspace.findings().into_iter();
            findings.map(|found| format!("{}. {}", found.text, found.details.join(" "))).collect()
        };
        let found: Vec<String> = texts(workspace);
        assert_eq!(
            found,
            [
                "song.ogg cannot be played. It is neither a WAV nor an OGG file",
                "There is no sound big/bell.wav. Bell needs it. There is one called bell.wav.",
                "There is no sound big/bell.wav. The code names it. There is one called bell.wav.",
            ]
        );
        assert_eq!(workspace.findings()[0].goal, Goal::File(Asset::Sound, "song.ogg".to_owned()));

        // The code puts this one together, and only plays it.
        let heard = |file: &str| Heard {
            file: file.to_owned(),
            group: "effects".to_owned(),
            volume: 1.0,
            pan: 0.0,
            pitch: 1.0,
        };
        let played = vec![heard("step3.wav"), heard("bell.wav"), heard("big/bell.wav")];
        let now = Soundscape { played, going: Vec::new(), effects: Vec::new() };
        workspace.sounds.note_missing(&now);
        let found: Vec<String> = texts(workspace);
        assert_eq!(found[3..], ["There is no sound step3.wav. The game wanted to play it."]);
    }

    #[test]
    fn sounds_from_elsewhere_are_copied() {
        let mut bench = Bench::empty("add-sound", "Bells");
        let elsewhere = bench.root.with_extension("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        let path = |name: &str| elsewhere.join(name);
        fs::write(path("bell.wav"), silence()).unwrap();
        fs::write(path("bell.mp3"), "").unwrap();
        fs::write(path("bell.ogg"), "no music").unwrap();
        bench.workspace.add_files(&[path("bell.wav")]);
        assert!(bench.exists("sounds/bell.wav") && bench.workspace.sounds.exists("bell.wav"));
        for (name, problem) in
            [("bell.mp3", "no PNG, WAV, OGG, TTF"), ("bell.ogg", "neither a WAV")]
        {
            bench.workspace.add_files(&[path(name)]);
            let notice = bench.workspace.notice.as_ref().unwrap();
            assert!(notice.is_error && notice.text.contains(problem), "{}", notice.text);
        }
        fs::remove_dir_all(elsewhere).unwrap();
    }
}
