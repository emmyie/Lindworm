use std::time::Duration;
use std::{io, mem};

use lindworm_app::{
    Controls, Icon, KeyCode, Layer, Program, Screen, WindowSize, open_window, storage,
};
use lindworm_draw::{Atlas, Canvas, Color};
use lindworm_link::{PointerInfo, Scenery, SettingsInfo, WishInfo, soundscape};
use lindworm_run::{Crash, step_or_crash};
use lindworm_world::{Actions, Chosen, GameSettings, Pad, Project, Scene, Sim, TICKS_PER_SECOND};
use web_time::SystemTime;

use crate::{
    Fit, Fonts, KeyReader, Media, NORMAL_RATIO, Pictures, SoundPlayer, TOO_MANY, between,
    hold_mouse, icon_of, paint_crosshair,
};

/// After a pause longer than this, the game slows down instead of racing to
/// catch up.
pub const LONGEST_CATCH_UP: Duration = Duration::from_millis(100);
/// What the keys that the player chose are saved as.
const CHOSEN_KEYS: &str = "keys";
/// What the volumes and the settings that the player chose are saved as, together with
/// the progress in the game.
const CHOSEN: &str = "settings";
/// Rules can save something in every tick, which is no reason to write to the disk that
/// often. A page in a browser can be gone at any moment, and does not write to it itself.
const SAVE_EVERY: Duration = Duration::from_secs(if cfg!(target_family = "wasm") { 0 } else { 1 });

/// Plays a game in a window of its own, or in the whole page of a browser.
/// `name` is the name of its package. The pictures, sounds and fonts are files with
/// their names.
///
/// # Errors
///
/// If the scene cannot be read, or if the window or the graphics card cannot be
/// used. In a browser this returns at once, and later problems are thrown
/// as exceptions.
pub fn play<W: Project>(
    name: &str,
    scene: Result<Scene, String>,
    pictures: &[(&str, &[u8])],
    sounds: &[(&str, &[u8])],
    fonts: &[(&str, &[u8])],
) -> io::Result<()> {
    #[cfg(target_family = "wasm")]
    lindworm_app::show_panics();
    let scene = scene.map_err(io::Error::other)?;
    let saved = load_chosen(name, &scene.game);
    let icon = read_icon(&scene, pictures);
    let scene = Scene { chosen: saved.clone(), ..scene };
    let start = Sim::<W>::new(new_seed(), &scene);
    let pictures = read_pictures(pictures);
    let sounds = read_sounds(sounds);
    let fonts = read_fonts(fonts);
    let mut keys = KeyReader::new(&scene.actions);
    let chosen = storage::load(name, CHOSEN_KEYS).map(|text| Actions::parse(&text));
    match chosen {
        Some(Ok(chosen)) => keys.take_over(&chosen),
        Some(Err(problem)) => eprintln!("The keys that were chosen cannot be read: {problem}"),
        None => {}
    }
    let player = Player {
        package: name.to_owned(),
        title: title(name, &scene.game),
        icon,
        game: scene.game.clone(),
        saved_keys: keys.chosen(),
        saved,
        since_saving: SAVE_EVERY,
        settings: lindworm_link::settings(&start.game().blocks()),
        keys,
        before: start.clone(),
        now: start,
        clock: Duration::ZERO,
        mouse: [0, 0],
        crash: None,
        pictures,
        sounds,
        fonts,
    };
    open_window(player).map_err(io::Error::other)
}

fn load_chosen(name: &str, game: &GameSettings) -> Chosen {
    Chosen::from_lines(storage::load(name, CHOSEN).unwrap_or_default().lines(), game)
}

fn read_icon(scene: &Scene, pictures: &[(&str, &[u8])]) -> Option<Icon> {
    /// Sharp enough for a large screen.
    const SIDE: u32 = 128;
    let name = scene.game.icon.as_str();
    let (_, file) = pictures.iter().find(|(picture, _)| *picture == name)?;
    match icon_of(file, scene.sheet(name), SIDE) {
        Ok(icon) => Some(icon),
        Err(problem) => {
            eprintln!("{name}: {problem}");
            None
        }
    }
}

fn read_pictures(files: &[(&str, &[u8])]) -> Pictures {
    let mut pictures = Pictures::default();
    for (name, file) in files {
        if let Err(problem) = pictures.add(name, file) {
            eprintln!("{name}: {problem}");
        }
    }
    pictures.arrange();
    for (name, _) in files.iter().filter(|(name, _)| pictures.is_left_out(name)) {
        eprintln!("{name}: {TOO_MANY}");
    }
    pictures
}

fn read_sounds(files: &[(&str, &[u8])]) -> SoundPlayer {
    let mut sounds = SoundPlayer::default();
    for (name, file) in files {
        if let Err(problem) = sounds.add(name, file) {
            eprintln!("{name}: {problem}");
        }
    }
    sounds
}

fn read_fonts(files: &[(&str, &[u8])]) -> Fonts {
    let mut fonts = Fonts::default();
    for (name, file) in files {
        if let Err(problem) = fonts.add(name, file) {
            eprintln!("{name}: {problem}");
        }
    }
    fonts
}

/// A seed that differs every time.
pub fn new_seed() -> u64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    now.as_micros() as u64
}

/// Without a title, `night-garden` becomes "Night garden".
fn title(name: &str, game: &GameSettings) -> String {
    if !game.title.trim().is_empty() {
        return game.title.clone();
    }
    let name = name.replace(['-', '_'], " ");
    let mut letters = name.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
}

struct Player<W: Project> {
    package: String,
    title: String,
    icon: Option<Icon>,
    game: GameSettings,
    keys: KeyReader,
    saved_keys: Actions,
    saved: Chosen,
    since_saving: Duration,
    /// What the window and the mouse follow.
    settings: SettingsInfo,
    before: Sim<W>,
    now: Sim<W>,
    /// Time that has passed but was not played yet.
    clock: Duration,
    mouse: [i16; 2],
    crash: Option<Crash>,
    pictures: Pictures,
    sounds: SoundPlayer,
    fonts: Fonts,
}

impl<W: Project> Program for Player<W> {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn window_size(&self) -> WindowSize {
        match self.settings.resolution {
            0 => WindowSize::Normal(self.game.window.map(|side| side.max(1) as u32)),
            rows => WindowSize::Pixels(size_of(rows)),
        }
    }

    fn is_resizable(&self) -> bool {
        self.game.resizable
    }

    fn icon(&self) -> Option<Icon> {
        self.icon.clone()
    }

    fn opens_full_screen(&self) -> bool {
        self.settings.full_screen
    }

    fn frame(&mut self, controls: &mut Controls, screen: Screen, elapsed: Duration) -> Vec<Layer> {
        let viewport = [0.0, 0.0, screen.size[0], screen.size[1]];
        hold_mouse(controls, viewport, &self.settings);
        let is_full =
            controls.pressed(KeyCode::F11) || controls.alt() && controls.pressed(KeyCode::Enter);
        controls.full_screen ^= is_full;

        self.keys.read(controls);
        self.save_keys();
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.clock = (self.clock + elapsed).min(longest_catch_up(self.settings.fps_cap));
        let mut has_switched = controls.full_screen != self.settings.full_screen;
        while self.clock >= tick && self.crash.is_none() {
            self.clock -= tick;
            self.before.clone_from(&self.now);
            let mut pad = self.keys.pad(self.mouse);
            if mem::take(&mut has_switched) {
                pad = pad.with_switched_window();
            }
            if let Err(crash) = step(&mut self.now, pad) {
                eprintln!("{crash}");
                // The last good state stays on the screen.
                self.now.clone_from(&self.before);
                self.crash = Some(crash);
                self.sounds.hush();
                break;
            }
            self.sounds.hear(&soundscape(&self.now.game().soundscape()));
            if let Some(wish) = self.now.game().blocks().keys.wish() {
                let wish = lindworm_link::wish(wish);
                // A page cannot close itself, and would only stand still.
                controls.quit |= wish == WishInfo::Quit && !cfg!(target_family = "wasm");
                self.keys.grant(&wish);
            }
        }

        self.since_saving += elapsed;
        if self.since_saving >= SAVE_EVERY {
            self.save_chosen();
        }
        self.follow_settings(controls);

        let part = (self.clock.as_secs_f32() / tick.as_secs_f32()).min(1.0);
        let mut scenery = between(&scenery(&self.before), &scenery(&self.now), part);
        self.keys.fill_in(&mut scenery);
        let fit = Fit::new(&scenery, screen.size);
        let [x, y] = controls.mouse_pixels;
        let from_middle = [x - screen.size[0] / 2.0, screen.size[1] / 2.0 - y];
        self.mouse = fit.mouse(from_middle);
        self.fonts.begin_frame();
        let media = Media { pictures: &self.pictures, fonts: &self.fonts };
        let mut canvas = fit.canvas(&scenery, media);
        if self.settings.pointer == PointerInfo::Crosshair && self.crash.is_none() {
            paint_crosshair(&mut canvas, fit.world(from_middle));
        }
        if let Some(crash) = &self.crash {
            show_crash(&mut canvas, crash);
        }
        vec![Layer { viewport, canvas }]
    }

    fn pictures(&mut self) -> Option<&mut Atlas> {
        Some(self.pictures.atlas())
    }

    fn signs(&mut self) -> Option<&mut Atlas> {
        Some(self.fonts.atlas())
    }
}

impl<W: Project> Drop for Player<W> {
    fn drop(&mut self) {
        self.save_chosen();
    }
}

impl<W: Project> Player<W> {
    fn save_keys(&mut self) {
        let chosen = self.keys.chosen();
        if chosen == self.saved_keys {
            return;
        }
        if let Err(problem) = storage::save(&self.package, CHOSEN_KEYS, &chosen.write()) {
            eprintln!("Cannot save the keys: {problem}");
        }
        self.saved_keys = chosen;
    }

    fn save_chosen(&mut self) {
        let chosen = self.now.game().blocks().chosen();
        if chosen == self.saved {
            return;
        }
        if let Err(problem) =
            storage::save(&self.package, CHOSEN, &chosen.lines(&self.game).join("\n"))
        {
            eprintln!("Cannot save the settings and the progress: {problem}");
        }
        self.saved = chosen;
        self.since_saving = Duration::ZERO;
    }

    /// Changes the window when the player chose something else for it. If something else
    /// switched it, the setting says so after the next tick, and nothing is left to do.
    fn follow_settings(&mut self, controls: &mut Controls) {
        let mut settings = lindworm_link::settings(&self.now.game().blocks());
        if self.crash.is_some() {
            // The player needs the mouse to close the window.
            settings.pointer = PointerInfo::Arrow;
        }
        let last = mem::replace(&mut self.settings, settings);
        let settings = &self.settings;
        if settings.full_screen != last.full_screen {
            controls.full_screen = settings.full_screen;
        }
        let is_window = !controls.full_screen;
        let has_changed = settings.resolution != last.resolution
            || is_window && settings.full_screen != last.full_screen;
        if settings.resolution > 0 && is_window && has_changed {
            controls.wanted_size = Some(size_of(settings.resolution));
        }
        // A window has the size that was chosen, but a screen and a page do not.
        let is_stretched = controls.full_screen || cfg!(target_family = "wasm");
        controls.rows = if is_stretched { settings.resolution as u32 } else { 0 };
        controls.is_unsynced = !settings.vsync;
        controls.fps_cap = settings.fps_cap;
    }
}

/// Width and height of a picture with this many rows, in the shape of most screens.
fn size_of(rows: i32) -> [u32; 2] {
    let rows = rows.max(1) as u32;
    [(rows as f32 * NORMAL_RATIO).round() as u32, rows]
}

/// How much time a frame may catch up on. If the game wants long frames, those are not a
/// computer that is too slow, and the rules have to keep their speed.
fn longest_catch_up(fps_cap: u32) -> Duration {
    let gap = Duration::from_secs(1).checked_div(fps_cap).unwrap_or_default();
    LONGEST_CATCH_UP + gap
}

/// Does one tick of the rules. A crash names that tick as the editor does, which
/// counts the first one as 1.
fn step<W: Project>(sim: &mut Sim<W>, pad: Pad) -> Result<(), Crash> {
    step_or_crash(sim, &[pad]).map_err(|crash| Crash { tick: crash.tick + 1, ..crash })
}

fn scenery<W: Project>(sim: &Sim<W>) -> Scenery {
    // What the rules draw for the person who makes the game is not for players.
    Scenery { marks: Vec::new(), ..lindworm_link::picture(&sim.game().picture()) }
}

/// Players can then tell the author what went wrong.
fn show_crash(canvas: &mut Canvas, crash: &Crash) {
    const LETTERS: usize = 60;
    let [width, height] = canvas.view_half;
    let [x, y] = canvas.camera;
    canvas.rect([x, y], [width, height], Color::hex(0x14161B).opacity(0.85));
    let line = height * 0.06;
    canvas.text([x, y + line * 4.0], line * 1.5, Color::hex(0xF27C7C), "The game stopped");
    let mut top = y + line * 1.5;
    for text in wrap(&crash.to_string(), LETTERS) {
        let size = (line * 0.8).min(width * 1.8 / LETTERS as f32);
        canvas.text([x, top], size, Color::hex(0xE8ECF5), &text);
        top -= line * 1.4;
    }
}

fn wrap(text: &str, letters: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last_mut().expect("there is always a line");
        if last.is_empty() {
            last.push_str(word);
        } else if last.chars().count() + 1 + word.chars().count() <= letters {
            last.extend([" ", word]);
        } else {
            lines.push(word.to_owned());
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails in its third tick.
    fn fail(world: &mut World) {
        assert!(world.tick < 3, "no further");
    }

    lindworm_world::project! {
        components {}
        systems { fail }
    }

    #[test]
    fn a_low_cap_does_not_slow_the_rules_down() {
        for cap in [1, 5, 10, 30] {
            let gap = Duration::from_secs(1) / cap;
            assert!(longest_catch_up(cap) >= gap + LONGEST_CATCH_UP, "{cap}");
        }
        assert_eq!(longest_catch_up(0), LONGEST_CATCH_UP);
    }

    #[test]
    fn a_crash_names_the_tick_that_could_not_be_done() {
        let mut sim = Sim::<World>::new(0, &Scene::default());
        assert!(step(&mut sim, Pad::default()).is_ok());
        assert!(step(&mut sim, Pad::default()).is_ok());
        let crash = step(&mut sim, Pad::default()).expect_err("the rule fails");
        assert_eq!((crash.tick, crash.system), (3, "fail"));
    }
}
