//! What players choose for themselves, and find again the next time.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{Fx, hash_fields};

use crate::Saved;
use crate::field::short;
use crate::text::{escape, unescape};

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
    /// How fast the mouse is while the game has it for itself. See
    /// [`Pointer`](crate::Pointer).
    pub mouse_speed: Fx,
    own: Vec<Own>,
}
hash_fields!(Settings { full_screen, resolution, vsync, mouse_speed, own });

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
            mouse_speed: Fx::ONE,
            own: Vec::new(),
        }
    }
}

impl Settings {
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
    fn numbers(&self) -> [(&'static str, Fx); 4] {
        let switch = |is_on: bool| Fx::int(is_on.into());
        [
            ("full_screen", switch(self.full_screen)),
            ("resolution", Fx::int(self.resolution.clamp(0, i16::MAX.into()))),
            ("vsync", switch(self.vsync)),
            ("mouse_speed", self.mouse_speed),
        ]
    }

    fn set_number(&mut self, name: &str, value: Fx) -> Option<()> {
        match name {
            "full_screen" => self.full_screen = value != Fx::ZERO,
            "resolution" => self.resolution = value.floor().max(0),
            "vsync" => self.vsync = value != Fx::ZERO,
            "mouse_speed" => self.mouse_speed = value,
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

    /// One line for each choice, such as `volume 0.5 music`.
    pub fn lines(&self) -> Vec<String> {
        let volumes = self.volumes.iter().map(|(name, volume)| ("volume", name.as_str(), *volume));
        let first = Settings::default().numbers();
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

    /// Takes over one of the [`lines`](Chosen::lines). Returns nothing if it does not
    /// make sense.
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
        for line in chosen.lines() {
            read.read(&line).unwrap();
        }
        assert_eq!(read, chosen);
        assert_eq!(chosen.lines()[..2], ["volume 0.5 music", "setting 1 full_screen"]);
        assert_eq!(Chosen::default().lines(), Vec::<String>::new());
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
