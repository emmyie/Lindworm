//! What players choose for themselves, and find again the next time.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{Fx, StateHash, StateHasher, hash_fields};

use crate::field::short;
use crate::rebuild::Rebuild;
use crate::text::{escape, unescape};
use crate::{GameSettings, Saved};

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
        // This came with 0.2.0.
        if *rumble != Fx::ONE {
            "rumble".as_bytes().hash_into(hasher);
            rumble.hash_into(hasher);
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
        Settings { full_screen, vsync, fps_cap, smooth_edges, ..Settings::default() }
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
    fn numbers(&self) -> [(&'static str, Fx); 8] {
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
        ]
    }

    fn set_number(&mut self, name: &str, value: Fx) -> Option<()> {
        match name {
            "full_screen" => self.full_screen = value != Fx::ZERO,
            "resolution" => self.resolution = value.floor().max(0),
            "vsync" => self.vsync = value != Fx::ZERO,
            "fps_cap" => self.fps_cap = value.floor().clamp(0, Settings::MOST_FPS),
            "smooth_edges" => self.smooth_edges = value != Fx::ZERO,
            "mouse_speed" => self.mouse_speed = value,
            "interface_size" => self.interface_size = value,
            "rumble" => self.rumble = value,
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
    pub const WORDS: [&'static str; 4] = ["volume", "setting", "own_setting", Saved::WORD];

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
        all.map(line).chain(self.saved.lines()).collect()
    }

    /// Takes over one of the [`lines`](Chosen::lines), on top of what the game
    /// [begins with](Chosen::first). Returns nothing if it does not make sense.
    pub fn read(&mut self, line: &str) -> Option<()> {
        if let Some(rest) = line.strip_prefix(Saved::WORD).and_then(|rest| rest.strip_prefix(' ')) {
            return self.saved.read(rest);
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
        settings.interface_size = fx!(1.5);
        assert!(!seen.contains(&hash(&|hasher| settings.hash_into(hasher))));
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
