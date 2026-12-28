//! What the maker of a game chooses for all of it.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use lindworm_sim::Fx;

use crate::field::short;
use crate::text::{escape, unescape};
use crate::{Color, FarObjects, FieldValue, Objects, SceneError, Settings, WhenFar};

const HEADER: &str = "lindworm-game 1";

/// What the maker of a game chooses for all of it. [`Settings`] is what its players
/// choose, and some of them start from here.
///
/// The editor keeps it in the file `game.settings`, with a line for each value that is
/// not the usual one.
///
/// ```
/// use lindworm_world::GameSettings;
///
/// let text = "lindworm-game 1
///
/// title Night garden
/// full_screen true
/// gravity 0
/// ";
/// let game = GameSettings::parse(text).unwrap();
/// assert_eq!(game.title, "Night garden");
/// assert!(game.first_settings().full_screen);
/// assert_eq!(game.write(), text);
/// ```
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct GameSettings {
    /// The name in the title of the window. Empty for the name of the package.
    pub title: String,
    /// In any form, such as `1.2` or `2 beta`.
    pub version: String,
    /// A file in the folder `pictures`, or empty.
    pub icon: String,
    /// The width and height of the window when the game starts.
    pub window: [i32; 2],
    /// Whether the player can change the size of the window with the mouse.
    pub resizable: bool,
    /// See [`Settings::full_screen`]. This is for a player who has not chosen yet.
    pub full_screen: bool,
    /// See [`Settings::vsync`].
    pub vsync: bool,
    /// See [`Settings::fps_cap`].
    pub fps_cap: i32,
    /// See [`Settings::smooth_edges`].
    pub smooth_edges: bool,
    /// See [`Settings::resolution`].
    pub resolution: i32,
    /// See [`Settings::whole_pixels`].
    pub whole_pixels: bool,
    /// See [`Settings::low_latency`].
    pub low_latency: bool,
    /// See [`Settings::background_fps_cap`].
    pub background_fps_cap: i32,
    /// Whether the pixels of a picture are blended if its own page does not say so.
    pub smooth_pictures: bool,
    /// Of a camera in a scene that has no color of its own.
    pub background: Color,
    /// Of a body in a scene that has no gravity of its own.
    pub gravity: Fx,
    /// Whether physics may rest bodies that lie still, which saves a lot of time. Without it,
    /// none does, whatever it says of itself.
    pub sleeping: bool,
    /// The most cores of the processor that the game uses, or 0 for all of them. Runs stay the
    /// same with any number.
    pub cores: i32,
    /// The code of the language that the texts of the scenes are written in, such as `en`.
    pub language: String,
    /// What objects do far from all players, unless their component `far` says something else.
    /// `AsGame` is the same as `Runs` here.
    pub far: WhenFar,
    /// For `RunsSlower`: rules see far objects every so many ticks.
    pub far_every: i32,
    /// How many screens around what a player sees still count as near.
    pub far_screens: Fx,
    /// In a level that is loaded in regions: whether its objects leave with them.
    pub far_objects: FarObjects,
    /// After how many ticks a region arrives that is wanted. The disk has that long.
    pub load_ticks: i32,
    /// For how many steps ways may be searched in one tick. Walkers who do not get theirs
    /// wait for the next one. 0 is no limit.
    pub way_steps: i32,
}

impl Default for GameSettings {
    fn default() -> GameSettings {
        GameSettings {
            title: String::new(),
            version: String::new(),
            icon: String::new(),
            window: [1280, 720],
            resizable: true,
            full_screen: false,
            vsync: true,
            fps_cap: 0,
            smooth_edges: true,
            resolution: 0,
            whole_pixels: false,
            low_latency: false,
            background_fps_cap: 0,
            smooth_pictures: false,
            background: Color::hex(0x14_16_1B),
            gravity: Fx::int(20),
            sleeping: true,
            cores: 0,
            language: "en".to_owned(),
            far: WhenFar::Runs,
            far_every: 10,
            far_screens: Fx::int(2),
            far_objects: FarObjects::Stay,
            load_ticks: 30,
            way_steps: 50_000,
        }
    }
}

impl GameSettings {
    /// The largest width or height of a window that a game can ask for.
    pub const LARGEST_WINDOW: i32 = 16384;

    /// What a player starts with who has not chosen anything yet.
    pub fn first_settings(&self) -> Settings {
        Settings::first(self)
    }

    /// The field of this component that starts with a value from here, and that value as
    /// it is in a scene.
    pub fn default_of(&self, component: &str) -> Option<(&'static str, String)> {
        match component {
            "body" => Some(("gravity", short(&self.gravity, Fx::parse))),
            "camera" => Some(("background", self.background.to_string())),
            _ => None,
        }
    }

    /// # Errors
    ///
    /// If the text is something else, with the first line that is wrong.
    pub fn parse(text: &str) -> Result<GameSettings, SceneError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(SceneError { line: 1, problem: "expected `lindworm-game 1`" });
        }
        let mut game = GameSettings::default();
        for (line, number) in lines.zip(2..) {
            if !line.trim().is_empty() {
                game.read_line(line).map_err(|problem| SceneError { line: number, problem })?;
            }
        }
        Ok(game)
    }

    pub fn write(&self) -> String {
        let lines = self.lines();
        let gap = if lines.is_empty() { "" } else { "\n" };
        let lines: String = lines.iter().map(|line| format!("{line}\n")).collect();
        format!("{HEADER}\n{gap}{lines}")
    }

    /// Only what differs from the usual values.
    pub(crate) fn lines(&self) -> Vec<String> {
        let usual = GameSettings::default().values();
        let values = self.values().into_iter().zip(usual);
        let values = values.filter(|(value, usual)| value != usual);
        values.map(|((name, value), _)| format!("{name} {value}")).collect()
    }

    /// The name of every setting, and its value as it is in the file.
    pub fn values(&self) -> [(&'static str, String); 25] {
        let GameSettings {
            title,
            version,
            icon,
            window: [width, height],
            resizable,
            full_screen,
            vsync,
            fps_cap,
            smooth_edges,
            resolution,
            whole_pixels,
            low_latency,
            background_fps_cap,
            smooth_pictures,
            background,
            gravity,
            sleeping,
            cores,
            language,
            far,
            far_every,
            far_screens,
            far_objects,
            load_ticks,
            way_steps,
        } = self;
        [
            ("title", escape(title)),
            ("version", escape(version)),
            ("icon", escape(icon)),
            ("window", format!("{width} {height}")),
            ("resizable", resizable.to_string()),
            ("full_screen", full_screen.to_string()),
            ("vsync", vsync.to_string()),
            ("fps_cap", fps_cap.to_string()),
            ("background_fps_cap", background_fps_cap.to_string()),
            ("low_latency", low_latency.to_string()),
            ("resolution", resolution.to_string()),
            ("whole_pixels", whole_pixels.to_string()),
            ("smooth_edges", smooth_edges.to_string()),
            ("smooth_pictures", smooth_pictures.to_string()),
            ("background", background.to_string()),
            ("gravity", short(gravity, Fx::parse)),
            ("sleeping", sleeping.to_string()),
            ("cores", cores.to_string()),
            ("language", language.clone()),
            ("far", far.to_text(&Objects::new())),
            ("far_every", far_every.to_string()),
            ("far_screens", short(far_screens, Fx::parse)),
            ("far_objects", far_objects.to_text(&Objects::new())),
            ("load_ticks", load_ticks.to_string()),
            ("way_steps", way_steps.to_string()),
        ]
    }

    pub(crate) fn read_line(&mut self, line: &str) -> Result<(), &'static str> {
        let (name, value) = line.split_once(' ').unwrap_or((line, ""));
        self.set(name, value)
    }

    /// Changes one of the [`values`](GameSettings::values).
    ///
    /// # Errors
    ///
    /// If there is no such setting, or if the value does not fit it.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), &'static str> {
        match name {
            "title" => self.title = unescape(value),
            "version" => self.version = unescape(value),
            "icon" => self.icon = unescape(value),
            "window" => self.window = read_size(value)?,
            "resizable" => self.resizable = read_switch(value)?,
            "full_screen" => self.full_screen = read_switch(value)?,
            "vsync" => self.vsync = read_switch(value)?,
            "fps_cap" => self.fps_cap = read_cap(value)?,
            "background_fps_cap" => self.background_fps_cap = read_cap(value)?,
            "low_latency" => self.low_latency = read_switch(value)?,
            "resolution" => self.resolution = read_rows(value)?,
            "whole_pixels" => self.whole_pixels = read_switch(value)?,
            "smooth_edges" => self.smooth_edges = read_switch(value)?,
            "smooth_pictures" => self.smooth_pictures = read_switch(value)?,
            "background" => {
                self.background = Color::parse(value).ok_or("expected a color such as `ffdf9a`")?;
            }
            "gravity" => self.gravity = Fx::parse(value).ok_or("expected a number")?,
            "sleeping" => self.sleeping = read_switch(value)?,
            "cores" => self.cores = read_cores(value)?,
            "language" if is_code(value) => self.language = value.to_owned(),
            "language" => return Err("expected the code of a language such as `en`"),
            "far" => {
                let does = WhenFar::from_text(value, &Objects::new());
                self.far = does.ok_or("expected Rests, Runs or RunsSlower")?;
            }
            "far_every" => {
                let every = value.parse().ok().filter(|every| *every >= 1);
                self.far_every = every.ok_or("expected a whole number from 1 on")?;
            }
            "far_screens" => {
                let screens = Fx::parse(value).filter(|screens| *screens >= Fx::ZERO);
                self.far_screens = screens.ok_or("expected a number from 0 on")?;
            }
            "far_objects" => {
                let does = FarObjects::from_text(value, &Objects::new());
                self.far_objects = does.ok_or("expected Stay or Leave")?;
            }
            "load_ticks" => {
                let ticks = value.parse().ok().filter(|ticks| *ticks >= 0);
                self.load_ticks = ticks.ok_or("expected a whole number from 0 on")?;
            }
            "way_steps" => {
                let steps = value.parse().ok().filter(|steps| *steps >= 0);
                self.way_steps = steps.ok_or("expected a whole number from 0 on")?;
            }
            _ => return Err("there is no such setting"),
        }
        Ok(())
    }
}

/// Whether a text can be the code of a language, such as `pt-BR`. It is also the name of a
/// file.
pub fn is_code(text: &str) -> bool {
    let is_part =
        |part: &str| !part.is_empty() && part.bytes().all(|letter| letter.is_ascii_alphanumeric());
    text.split('-').all(is_part)
}

fn read_switch(text: &str) -> Result<bool, &'static str> {
    text.parse().map_err(|_| "expected `true` or `false`")
}

fn read_cap(text: &str) -> Result<i32, &'static str> {
    let cap = text.parse().ok().filter(|cap| (0..=Settings::MOST_FPS).contains(cap));
    cap.ok_or("expected a whole number from 0 to 1000")
}

fn read_cores(text: &str) -> Result<i32, &'static str> {
    let cores = text.parse().ok().filter(|cores| *cores >= 0);
    cores.ok_or("expected a whole number from 0 on")
}

fn read_rows(text: &str) -> Result<i32, &'static str> {
    let rows = text.parse().ok().filter(|rows| (0..=GameSettings::LARGEST_WINDOW).contains(rows));
    rows.ok_or("expected a whole number from 0 to 16384")
}

fn read_size(text: &str) -> Result<[i32; 2], &'static str> {
    let side = |text: &str| {
        text.parse().ok().filter(|side| (1..=GameSettings::LARGEST_WINDOW).contains(side))
    };
    let size = text.split_once(' ').and_then(|(width, height)| Some([side(width)?, side(height)?]));
    size.ok_or("expected a width and a height from 1 to 16384")
}

/// Reads the file of a game, if it has one.
///
/// # Errors
///
/// If it is damaged.
pub fn read(text: Option<&str>) -> Result<GameSettings, String> {
    let game = text.map_or(Ok(GameSettings::default()), GameSettings::parse);
    game.map_err(|error| "game.settings: ".to_owned() + &error.to_string())
}

#[cfg(test)]
mod tests {
    use lindworm_sim::fx;

    use super::*;

    fn other() -> GameSettings {
        GameSettings {
            title: "Two\nlines".to_owned(),
            version: "1.2 beta".to_owned(),
            icon: "bugs/moth.png".to_owned(),
            window: [800, 600],
            resizable: false,
            full_screen: true,
            vsync: false,
            fps_cap: 120,
            smooth_edges: false,
            resolution: 180,
            whole_pixels: true,
            low_latency: true,
            background_fps_cap: 15,
            smooth_pictures: true,
            background: Color([1, 2, 3, 4]),
            gravity: fx!(-9.8),
            sleeping: false,
            cores: 2,
            language: "pt-BR".to_owned(),
            far: WhenFar::RunsSlower,
            far_every: 30,
            far_screens: fx!(1.5),
            far_objects: FarObjects::Leave,
            load_ticks: 0,
            way_steps: 123,
        }
    }

    #[test]
    fn every_value_comes_back_from_its_text() {
        let game = other();
        assert_eq!(game.lines().len(), game.values().len());
        assert_eq!(GameSettings::parse(&game.write()), Ok(game));
        let usual = GameSettings::default();
        assert_eq!(usual.write(), "lindworm-game 1\n");
        assert_eq!(GameSettings::parse(&usual.write()), Ok(usual));
    }

    #[test]
    fn a_mistake_is_named_with_its_line() {
        for line in [
            "cheat true",
            "vsync yes",
            "window 800",
            "window 0 600",
            "background red",
            "gravity",
            "fps_cap 1001",
            "fps_cap -1",
            "far Sleeps",
            "far_every 0",
            "far_screens -1",
            "far_objects Gone",
            "load_ticks -1",
            "cores -1",
            "sleeping never",
            "resolution -1",
            "background_fps_cap none",
            "language",
            "language ../en",
        ] {
            let problem = GameSettings::parse(&format!("{HEADER}\n\n{line}\n")).unwrap_err();
            assert_eq!(problem.line, 3, "{line}");
        }
        assert_eq!(GameSettings::parse("title Moth").unwrap_err().line, 1);
    }

    /// The editor writes a component that has these values without them.
    #[test]
    fn the_usual_values_are_those_of_new_components() {
        let game = GameSettings::default();
        assert_eq!(game.gravity, crate::Body::default().gravity);
        assert_eq!(game.background, crate::Camera::default().background);
        assert_eq!(game.first_settings(), Settings::default());
    }
}
