//! What players choose for themselves, and find again the next time.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{Fx, StateHash, StateHasher, hash_fields};

use crate::field::short;
use crate::game_settings::is_code;
use crate::rebuild::Rebuild;
use crate::text::{escape, unescape};
use crate::{GameSettings, Saved};

/// In front of the language that was chosen.
const LANGUAGE: &str = "language";

/// What the player chose in the menu of a game. Rules show it and change it, and an
/// exported game remembers it. The window and the mouse follow at once.
///
/// ```
/// # use lindworm_world::{Settings, fx};
/// # let mut settings = Settings::default();
/// settings.full_screen = true;
/// // A game can have settings of its own, which are numbers.
/// settings.set("shake", fx!(0.5));
/// assert_eq!(settings.get("shake"), Some(fx!(0.5)));
/// assert_eq!(settings.get("blood"), None);
/// ```
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Settings {
    /// Whether the game fills the whole screen. The editor does not show this.
    pub full_screen: bool,
    /// How many rows of pixels the picture has, such as 1080 for 1920 x 1080. In a
    /// window this is its size, and on a full screen the picture is stretched. With 0,
    /// the window stays as large as it is, and the picture is as sharp as the screen.
    pub resolution: i32,
    /// Shows a new picture only when the screen is ready for it. Without this, the
    /// picture can tear, but shows a little sooner what the player does.
    pub vsync: bool,
    /// How many pictures are shown in a second at most, up to [`Settings::MOST_FPS`]. With
    /// 0, there is no limit but the one of [`vsync`](Settings::vsync). Rules always run 60
    /// times.
    pub fps_cap: i32,
    /// Blends the edges of shapes and pictures with what is behind them. Without this,
    /// every pixel of the screen has only one of the two colors, and what is turned has
    /// steps at its edges, as in old games.
    pub smooth_edges: bool,
    /// How fast the mouse is while the game has it for itself. See
    /// [`Pointer`](crate::Pointer).
    pub mouse_speed: Fx,
    /// How large every [`Overlay`](crate::Overlay) is that follows it. 1 is as it was made.
    pub interface_size: Fx,
    /// How strongly controllers shake, from 0 to 1.
    pub rumble: Fx,
    /// How bright everything is, for a screen that is too dark. 1 is as it was made, and black
    /// stays black. The editor does not show this.
    pub brightness: Fx,
    /// How much light shines around what glows, as a part of the
    /// [`bloom`](crate::Camera::bloom) of the camera.
    pub bloom: Fx,
    /// How far the picture shakes, as a part of what the rules ask for.
    pub shake: Fx,
    /// How many of all particles are drawn, from 0 to 1. For the rules, all of them are there.
    pub particles: Fx,
    /// With a [`resolution`](Settings::resolution), makes every pixel of the picture as large
    /// as a whole number of pixels on the screen, with sharp edges, as pixel art needs it.
    /// What is left over at the edges stays black. A window keeps its size then.
    pub whole_pixels: bool,
    /// Prepares only one picture ahead instead of two. Then the screen shows a little sooner
    /// what the player does, and a slow computer shows fewer pictures.
    pub low_latency: bool,
    /// Like [`fps_cap`](Settings::fps_cap), but only while another window is in front.
    pub background_fps_cap: i32,
    /// The code of the language that all texts are shown in, such as `nl`. Empty for a player
    /// who has not chosen one: then an exported game begins with the language of the computer,
    /// and the editor with that of the game.
    pub language: String,
    own: Vec<Own>,
}

impl Rebuild for Settings {
    fn rebuilt(&self) -> Settings {
        let Settings {
            full_screen,
            resolution,
            vsync,
            fps_cap,
            smooth_edges,
            mouse_speed,
            interface_size,
            rumble,
            brightness,
            bloom,
            shake,
            particles,
            whole_pixels,
            low_latency,
            background_fps_cap,
            language,
            own,
        } = self;
        Settings {
            full_screen: *full_screen,
            resolution: *resolution,
            vsync: *vsync,
            fps_cap: *fps_cap,
            smooth_edges: *smooth_edges,
            mouse_speed: *mouse_speed,
            interface_size: *interface_size,
            rumble: *rumble,
            brightness: *brightness,
            bloom: *bloom,
            shake: *shake,
            particles: *particles,
            whole_pixels: *whole_pixels,
            low_latency: *low_latency,
            background_fps_cap: *background_fps_cap,
            language: language.clone(),
            own: own.clone(),
        }
    }
}

impl StateHash for Settings {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Settings {
            full_screen,
            resolution,
            vsync,
            fps_cap,
            smooth_edges,
            mouse_speed,
            interface_size,
            rumble,
            brightness,
            bloom,
            shake,
            particles,
            whole_pixels,
            low_latency,
            background_fps_cap,
            language,
            own,
        } = self;
        full_screen.hash_into(hasher);
        resolution.hash_into(hasher);
        vsync.hash_into(hasher);
        mouse_speed.hash_into(hasher);
        own.hash_into(hasher);
        // These came with 0.1.8. The hashes that games have stored before stay the same. A
        // cap is never 0 here, so the two cannot be taken for each other.
        if !smooth_edges {
            smooth_edges.hash_into(hasher);
        }
        if *fps_cap != 0 {
            fps_cap.hash_into(hasher);
        }
        // And this with 0.1.9. The words before it tell it apart from a cap.
        if *interface_size != Fx::ONE {
            "interface_size".as_bytes().hash_into(hasher);
            interface_size.hash_into(hasher);
        }
        // These came with 0.2.0.
        let mut later = |name: &str, value: Fx, usual: Fx| {
            if value != usual {
                name.as_bytes().hash_into(hasher);
                value.hash_into(hasher);
            }
        };
        later("rumble", *rumble, Fx::ONE);
        later("brightness", *brightness, Fx::ONE);
        later("bloom", *bloom, Fx::ONE);
        later("shake", *shake, Fx::ONE);
        later("particles", *particles, Fx::ONE);
        later("whole_pixels", Fx::int((*whole_pixels).into()), Fx::ZERO);
        later("low_latency", Fx::int((*low_latency).into()), Fx::ZERO);
        later("background_fps_cap", Fx::int(*background_fps_cap), Fx::ZERO);
        // And this after it.
        if !language.is_empty() {
            "language".as_bytes().hash_into(hasher);
            language.hash_into(hasher);
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Own {
    name: String,
    value: Fx,
}
hash_fields!(Own { name, value });

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            full_screen: false,
            resolution: 0,
            vsync: true,
            fps_cap: 0,
            smooth_edges: true,
            mouse_speed: Fx::ONE,
            interface_size: Fx::ONE,
            rumble: Fx::ONE,
            brightness: Fx::ONE,
            bloom: Fx::ONE,
            shake: Fx::ONE,
            particles: Fx::ONE,
            whole_pixels: false,
            low_latency: false,
            background_fps_cap: 0,
            language: String::new(),
            own: Vec::new(),
        }
    }
}

impl Settings {
    /// The highest [`fps_cap`](Settings::fps_cap).
    pub const MOST_FPS: i32 = 1000;

    /// See [`GameSettings::first_settings`].
    pub(crate) fn first(game: &GameSettings) -> Settings {
        let GameSettings { full_screen, vsync, fps_cap, smooth_edges, .. } = *game;
        let GameSettings { resolution, whole_pixels, low_latency, background_fps_cap, .. } = *game;
        // Cut to what [`numbers`](Self::numbers) writes and [`set_number`](Self::set_number)
        // reads, so that a value out of range does not change silently across a save and a
        // load. The fields stay public, so rules can still write anything into them.
        Settings {
            full_screen,
            resolution: resolution.clamp(0, i16::MAX.into()),
            vsync,
            fps_cap: fps_cap.clamp(0, Settings::MOST_FPS),
            smooth_edges,
            whole_pixels,
            low_latency,
            background_fps_cap: background_fps_cap.clamp(0, Settings::MOST_FPS),
            ..Settings::default()
        }
    }

    /// A setting that only this game has, if it was ever set.
    pub fn get(&self, name: &str) -> Option<Fx> {
        self.own.iter().find(|own| own.name == name).map(|own| own.value)
    }

    pub fn set(&mut self, name: &str, value: Fx) {
        match self.own.iter_mut().find(|own| own.name == name) {
            Some(own) => own.value = value,
            None => self.own.push(Own { name: name.to_owned(), value }),
        }
    }

    /// Those that every game has, as numbers.
    fn numbers(&self) -> [(&'static str, Fx); 15] {
        let switch = |is_on: bool| Fx::int(is_on.into());
        [
            ("full_screen", switch(self.full_screen)),
            ("resolution", Fx::int(self.resolution.clamp(0, i16::MAX.into()))),
            ("vsync", switch(self.vsync)),
            ("fps_cap", Fx::int(self.fps_cap.clamp(0, Settings::MOST_FPS))),
            ("smooth_edges", switch(self.smooth_edges)),
            ("mouse_speed", self.mouse_speed),
            ("interface_size", self.interface_size),
            ("rumble", self.rumble),
            ("brightness", self.brightness),
            ("bloom", self.bloom),
            ("shake", self.shake),
            ("particles", self.particles),
            ("whole_pixels", switch(self.whole_pixels)),
            ("low_latency", switch(self.low_latency)),
            ("background_fps_cap", Fx::int(self.background_fps_cap.clamp(0, Settings::MOST_FPS))),
        ]
    }

    fn set_number(&mut self, name: &str, value: Fx) -> Option<()> {
        match name {
            "full_screen" => self.full_screen = value != Fx::ZERO,
            "resolution" => self.resolution = value.floor().clamp(0, i16::MAX.into()),
            "vsync" => self.vsync = value != Fx::ZERO,
            "fps_cap" => self.fps_cap = value.floor().clamp(0, Settings::MOST_FPS),
            "smooth_edges" => self.smooth_edges = value != Fx::ZERO,
            "mouse_speed" => self.mouse_speed = value,
            "interface_size" => self.interface_size = value,
            "rumble" => self.rumble = value,
            "brightness" => self.brightness = value,
            "bloom" => self.bloom = value,
            "shake" => self.shake = value,
            "particles" => self.particles = value,
            "whole_pixels" => self.whole_pixels = value != Fx::ZERO,
            "low_latency" => self.low_latency = value != Fx::ZERO,
            "background_fps_cap" => {
                self.background_fps_cap = value.floor().clamp(0, Settings::MOST_FPS);
            }
            _ => return None,
        }
        Some(())
    }
}

/// Everything that the player chose and reached in a game, for the next one to start
/// with. It is a part of the start of a run, because rules can read it.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Chosen {
    /// Groups of sounds, and how loud they are.
    pub volumes: Vec<(String, Fx)>,
    pub settings: Settings,
    pub saved: Saved,
}

impl Chosen {
    /// The words that its lines start with.
    pub const WORDS: [&'static str; 5] =
        ["volume", "setting", "own_setting", LANGUAGE, Saved::WORD];

    /// What a player of this game starts with.
    pub fn first(game: &GameSettings) -> Chosen {
        Chosen { settings: game.first_settings(), ..Chosen::default() }
    }

    /// The same with these [`lines`](Chosen::lines) on top. One that makes no sense is as
    /// if it had never been chosen.
    pub fn from_lines<T: AsRef<str>>(
        lines: impl IntoIterator<Item = T>,
        game: &GameSettings,
    ) -> Chosen {
        let mut chosen = Chosen::first(game);
        for line in lines {
            chosen.read(line.as_ref());
        }
        chosen
    }

    /// One line for each choice, such as `volume 0.5 music`. A setting that is as the
    /// game began has none, so that it follows if the next version of the game begins in
    /// another way.
    pub fn lines(&self, game: &GameSettings) -> Vec<String> {
        let volumes = self.volumes.iter().map(|(name, volume)| ("volume", name.as_str(), *volume));
        let first = game.first_settings().numbers();
        let settings = self.settings.numbers().into_iter().zip(first);
        let settings = settings.filter(|(now, first)| now != first);
        let settings = settings.map(|((name, value), _)| ("setting", name, value));
        let own = self.settings.own.iter().map(|own| ("own_setting", own.name.as_str(), own.value));
        let all = volumes.chain(settings).chain(own);
        let line = |(word, name, value): (&str, &str, Fx)| {
            format!("{word} {} {}", short(&value, Fx::parse), escape(name))
        };
        let language = Some(&self.settings.language).filter(|language| !language.is_empty());
        let language = language.map(|language| format!("{LANGUAGE} {language}"));
        all.map(line).chain(language).chain(self.saved.lines()).collect()
    }

    /// Takes over one of the [`lines`](Chosen::lines), on top of what the game
    /// [begins with](Chosen::first). Returns nothing if it does not make sense.
    pub fn read(&mut self, line: &str) -> Option<()> {
        if let Some(rest) = line.strip_prefix(Saved::WORD).and_then(|rest| rest.strip_prefix(' ')) {
            return self.saved.read(rest);
        }
        if let Some(code) = line.strip_prefix(LANGUAGE).and_then(|rest| rest.strip_prefix(' ')) {
            self.settings.language = Some(code).filter(|code| is_code(code))?.to_owned();
            return Some(());
        }
        let mut words = line.splitn(3, ' ');
        let (word, value) = (words.next()?, Fx::parse(words.next()?)?);
        let name = unescape(words.next()?);
        match word {
            "volume" => self.volumes.push((name, value)),
            "setting" => self.settings.set_number(&name, value)?,
            "own_setting" => self.settings.set(&name, value),
            _ => return None,
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use lindworm_sim::fx;

    use super::*;

    #[test]
    fn everything_is_the_same_after_it_was_written_down() {
        let mut settings = Settings {
            full_screen: true,
            resolution: 1080,
            vsync: false,
            fps_cap: 144,
            smooth_edges: false,
            mouse_speed: fx!(1.5),
            interface_size: fx!(1.2),
            rumble: fx!(0.1),
            brightness: fx!(1.3),
            bloom: fx!(0.2),
            shake: fx!(0.3),
            particles: fx!(0.4),
            whole_pixels: true,
            low_latency: true,
            background_fps_cap: 10,
            language: "nl".to_owned(),
            ..Settings::default()
        };
        settings.set("shake", fx!(0.2));
        settings.set("two words", fx!(-3));
        let volumes = [("music".to_owned(), fx!(0.5))].into();
        let mut saved = Saved::default();
        saved.set("gold", 40_000);
        let chosen = Chosen { volumes, settings, saved };
        let mut read = Chosen::default();
        let game = GameSettings::default();
        for line in chosen.lines(&game) {
            read.read(&line).unwrap();
        }
        assert_eq!(read, chosen);
        let usual = Settings::default().numbers();
        let changed =
            chosen.settings.numbers().into_iter().zip(usual).all(|(one, other)| one != other);
        assert!(changed, "this has to try all of them");
        assert_eq!(chosen.lines(&game)[..2], ["volume 0.5 music", "setting 1 full_screen"]);
        assert_eq!(Chosen::default().lines(&game), Vec::<String>::new());
    }

    /// Otherwise a game that begins on a full screen would do so again after every start.
    #[test]
    fn a_choice_against_the_settings_of_the_game_is_written_down() {
        let game = GameSettings { full_screen: true, vsync: false, ..GameSettings::default() };
        let mut chosen = Chosen::first(&game);
        assert_eq!(chosen.lines(&game), Vec::<String>::new());
        chosen.settings.full_screen = false;
        assert_eq!(chosen.lines(&game), ["setting 0 full_screen"]);
        let mut read = Chosen::first(&game);
        read.read("setting 0 full_screen").unwrap();
        assert_eq!(read, chosen);
    }

    /// A setting of the game that is out of range is cut where it enters, so that writing
    /// it down and reading it back does not change it silently.
    #[test]
    fn a_setting_of_the_game_out_of_range_is_cut_where_it_enters() {
        let game = GameSettings {
            resolution: 100_000,
            fps_cap: 100_000,
            background_fps_cap: -5,
            ..GameSettings::default()
        };
        let settings = Settings::first(&game);
        assert_eq!(settings.resolution, i32::from(i16::MAX));
        assert_eq!(settings.fps_cap, Settings::MOST_FPS);
        assert_eq!(settings.background_fps_cap, 0);
        let mut read = Settings::default();
        for (name, value) in settings.numbers() {
            read.set_number(name, value).unwrap();
        }
        assert_eq!(read.resolution, settings.resolution);
        assert_eq!(read.fps_cap, settings.fps_cap);
        assert_eq!(read.background_fps_cap, settings.background_fps_cap);
    }

    /// The hash of the settings as they were in 0.1.7.
    #[test]
    fn older_hashes_stay_the_same() {
        struct Old {
            full_screen: bool,
            resolution: i32,
            vsync: bool,
            mouse_speed: Fx,
            own: Vec<Own>,
        }
        hash_fields!(Old { full_screen, resolution, vsync, mouse_speed, own });
        let hash = |value: &dyn Fn(&mut StateHasher)| {
            let mut hasher = StateHasher::new();
            value(&mut hasher);
            hasher.finish()
        };
        let old = Old {
            full_screen: false,
            resolution: 0,
            vsync: true,
            mouse_speed: Fx::ONE,
            own: Vec::new(),
        };
        let mut settings = Settings::default();
        let before = hash(&|hasher| settings.hash_into(hasher));
        assert_eq!(before, hash(&|hasher| old.hash_into(hasher)));
        let mut seen = Vec::from([before]);
        for (smooth_edges, fps_cap) in [(false, 0), (true, 1), (true, 60), (false, 60)] {
            (settings.smooth_edges, settings.fps_cap) = (smooth_edges, fps_cap);
            let now = hash(&|hasher| settings.hash_into(hasher));
            assert!(!seen.contains(&now), "{smooth_edges} {fps_cap}");
            seen.push(now);
        }
        // Each of the others counts as well, and none is taken for another.
        for (name, value) in Settings::default().numbers() {
            let mut settings = Settings::default();
            let other = if value == Fx::ZERO { Fx::ONE } else { Fx::ZERO };
            settings.set_number(name, other).unwrap();
            let now = hash(&|hasher| settings.hash_into(hasher));
            // The two that are tried above.
            let is_known = ["fps_cap", "smooth_edges"].contains(&name);
            assert_eq!(seen.contains(&now), is_known, "{name}");
            seen.push(now);
        }
    }

    #[test]
    fn nonsense_is_noticed() {
        let mut chosen = Chosen::default();
        for line in ["", "volume", "volume loud music", "setting 1 blood", "wish 1 cake"] {
            assert_eq!(chosen.read(line), None, "{line}");
        }
        assert_eq!(chosen, Chosen::default());
    }
}
