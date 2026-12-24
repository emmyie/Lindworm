use std::io;
use std::time::Duration;

use lindworm_app::{Controls, KeyCode, Layer, Program, Screen, open_window, storage};
use lindworm_draw::{Atlas, Canvas, Color};
use lindworm_link::Scenery;
use lindworm_run::{Crash, step_or_crash};
use lindworm_world::{Actions, Pad, Project, Scene, Sim, TICKS_PER_SECOND};
use web_time::SystemTime;

use crate::{Fit, KeyReader, Pictures, TOO_MANY, between};

/// After a pause longer than this, the game slows down instead of racing to
/// catch up.
pub const LONGEST_CATCH_UP: Duration = Duration::from_millis(100);
/// What the keys that the player chose are saved as.
const CHOSEN_KEYS: &str = "keys";

/// Plays a game in a window of its own, or in the whole page of a browser.
/// `name` is the name of its package. The pictures are PNG files with their names.
///
/// # Errors
///
/// If the scene cannot be read, or if the window or the graphics card cannot be
/// used. In a browser this returns at once, and later problems are thrown
/// as exceptions.
pub fn play<W: Project>(
    name: &str,
    scene: Result<Scene, String>,
    files: &[(&str, &[u8])],
) -> io::Result<()> {
    #[cfg(target_family = "wasm")]
    lindworm_app::show_panics();
    let scene = scene.map_err(io::Error::other)?;
    let start = Sim::<W>::new(new_seed(), &scene);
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
    let mut keys = KeyReader::new(&scene.actions);
    let chosen = storage::load(name, CHOSEN_KEYS).map(|text| Actions::parse(&text));
    match chosen {
        Some(Ok(chosen)) => keys.take_over(&chosen),
        Some(Err(problem)) => eprintln!("The keys that were chosen cannot be read: {problem}"),
        None => {}
    }
    let player = Player {
        package: name.to_owned(),
        title: title(name),
        saved_keys: keys.chosen(),
        keys,
        before: start.clone(),
        now: start,
        clock: Duration::ZERO,
        mouse: [0, 0],
        crash: None,
        pictures,
    };
    open_window(player).map_err(io::Error::other)
}

/// A seed that differs every time.
pub fn new_seed() -> u64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    now.as_micros() as u64
}

/// Turns `night-garden` into "Night garden".
fn title(name: &str) -> String {
    let name = name.replace(['-', '_'], " ");
    let mut letters = name.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
}

struct Player<W: Project> {
    package: String,
    title: String,
    keys: KeyReader,
    saved_keys: Actions,
    before: Sim<W>,
    now: Sim<W>,
    /// Time that has passed but was not played yet.
    clock: Duration,
    mouse: [i16; 2],
    crash: Option<Crash>,
    pictures: Pictures,
}

impl<W: Project> Program for Player<W> {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn frame(&mut self, controls: &mut Controls, screen: Screen, elapsed: Duration) -> Vec<Layer> {
        let is_full =
            controls.pressed(KeyCode::F11) || controls.alt() && controls.pressed(KeyCode::Enter);
        controls.full_screen ^= is_full;

        self.keys.read(controls);
        self.save_keys();
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.clock = (self.clock + elapsed).min(LONGEST_CATCH_UP);
        while self.clock >= tick && self.crash.is_none() {
            self.clock -= tick;
            self.before.clone_from(&self.now);
            let pad = self.keys.pad(self.mouse);
            if let Err(crash) = step(&mut self.now, pad) {
                eprintln!("{crash}");
                // The last good state stays on the screen.
                self.now.clone_from(&self.before);
                self.crash = Some(crash);
            }
            if let Some(wish) = self.now.game().blocks().keys.wish() {
                self.keys.grant(&lindworm_link::wish(wish));
            }
        }

        let part = (self.clock.as_secs_f32() / tick.as_secs_f32()).min(1.0);
        let mut scenery = between(&scenery(&self.before), &scenery(&self.now), part);
        self.keys.fill_in(&mut scenery);
        let fit = Fit::new(&scenery, screen.size);
        let [x, y] = controls.mouse_pixels;
        self.mouse = fit.mouse([x - screen.size[0] / 2.0, screen.size[1] / 2.0 - y]);
        let mut canvas = fit.canvas(&scenery, &self.pictures);
        if let Some(crash) = &self.crash {
            show_crash(&mut canvas, crash);
        }
        let viewport = [0.0, 0.0, screen.size[0], screen.size[1]];
        vec![Layer { viewport, canvas }]
    }

    fn pictures(&mut self) -> Option<&mut Atlas> {
        Some(self.pictures.atlas())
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
}

/// Does one tick of the rules. A crash names that tick as the editor does, which
/// counts the first one as 1.
fn step<W: Project>(sim: &mut Sim<W>, pad: Pad) -> Result<(), Crash> {
    step_or_crash(sim, &[pad]).map_err(|crash| Crash { tick: crash.tick + 1, ..crash })
}

fn scenery<W: Project>(sim: &Sim<W>) -> Scenery {
    lindworm_link::picture(&sim.game().picture())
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
    fn a_crash_names_the_tick_that_could_not_be_done() {
        let mut sim = Sim::<World>::new(0, &Scene::default());
        assert!(step(&mut sim, Pad::default()).is_ok());
        assert!(step(&mut sim, Pad::default()).is_ok());
        let crash = step(&mut sim, Pad::default()).expect_err("the rule fails");
        assert_eq!((crash.tick, crash.system), (3, "fail"));
    }
}
