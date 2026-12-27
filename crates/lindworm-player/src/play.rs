use std::time::Duration;
use std::{io, mem};

use lindworm_app::{
    Controls, Icon, KeyCode, Layer, Program, Quality, Screen, WindowSize, languages, open_window,
    storage,
};
use lindworm_draw::{Atlas, Canvas, Color, PictureTextures};
use lindworm_link::{PointerInfo, RegionFiles, Scenery, SettingsInfo, WishInfo, soundscape};
use lindworm_run::Crash;
use lindworm_world::{
    Actions, Before, Chosen, GameSettings, Pad, Project, Scene, Sim, TICKS_PER_SECOND,
};
use web_time::{Instant, SystemTime};

use crate::dev::Dev;
use crate::{
    Fit, Fonts, KeyReader, Media, NORMAL_RATIO, Pictures, SoundPlayer, between, hold_mouse,
    icon_of, layers, paint_crosshair,
};

/// After a pause longer than this, the game slows down instead of racing to
/// catch up.
pub const LONGEST_CATCH_UP: Duration = Duration::from_millis(100);
/// How long one tick of the rules lasts.
const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// How long the ticks of one frame may take in a game that is too slow. It is three ticks,
/// because a screen that waits for its refresh makes each frame a little longer than its
/// work, and fewer ticks then have to share that. With two, such a game could run a third
/// slower than without a limit. With four, it would show fewer pictures.
const SLOW_FRAME: Duration = TICK.saturating_mul(3);
/// What the keys that the player chose are saved as.
const CHOSEN_KEYS: &str = "keys";
/// What the volumes and the settings that the player chose are saved as, together with
/// the progress in the game.
const CHOSEN: &str = "settings";
/// Rules can save something in every tick, which is no reason to write to the disk that
/// often. A page in a browser can be gone at any moment, and does not write to it itself.
const SAVE_EVERY: Duration = Duration::from_secs(if cfg!(target_family = "wasm") { 0 } else { 1 });

/// Gives the levels that are loaded in regions what an export has for them: a file beside
/// the program, or what is in the page. Without either, they keep what the scenes came with.
fn give_land(scene: &mut Scene, name: &str) -> io::Result<()> {
    if !scene.has_regions() {
        return Ok(());
    }
    #[cfg(target_family = "wasm")]
    let land = lindworm_app::page_bytes("lindwormLand").map(RegionFiles::from_bytes);
    #[cfg(not(target_family = "wasm"))]
    let land = {
        let file = std::env::current_exe()?.with_file_name(format!("{name}.land"));
        file.is_file().then(|| RegionFiles::open(&file))
    };
    match land {
        Some(land) => {
            scene.land = None;
            land?.give_to(scene);
        }
        None if scene.land.is_none() => {
            return Err(io::Error::other(format!("The file {name}.land is missing.")));
        }
        None => {}
    }
    Ok(())
}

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
    let mut scene = scene.map_err(io::Error::other)?;
    give_land(&mut scene, name)?;
    let mut saved = load_chosen(name, &scene.game);
    let language = scene.best_language(languages()).to_owned();
    if saved.settings.language.is_empty() {
        saved.settings.language.clone_from(&language);
    }
    let icon = read_icon(&scene, pictures);
    let scene = Scene { chosen: saved.clone(), ..scene };
    let mut start = Sim::<W>::new(new_seed(), &scene);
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
        language,
        since_saving: SAVE_EVERY,
        settings: lindworm_link::settings(&start.game().blocks()),
        keys,
        before: Before::new(&mut start),
        now: start,
        seen: Vec::new(),
        clock: Clock::default(),
        mouse: [0, 0],
        window: 0,
        crash: None,
        dev: Dev::default(),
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

/// How a tick looks in a window of this shape.
struct Seen {
    tick: u32,
    window: u16,
    views: Vec<Scenery>,
}

/// Works out what these two ticks look like. That takes the longest of all with many
/// particles, and each tick is needed for more than one frame.
fn look<W: Project>(seen: &mut Vec<Seen>, ticks: [&Sim<W>; 2], window: u16) {
    let mut old = mem::take(seen);
    for sim in ticks {
        let is_it = |seen: &Seen| (seen.tick, seen.window) == (sim.tick(), window);
        let known = old.iter().position(is_it).map(|place| old.swap_remove(place));
        let new = || Seen { tick: sim.tick(), window, views: views(sim, window) };
        seen.push(known.unwrap_or_else(new));
    }
}

struct Player<W: Project> {
    package: String,
    title: String,
    icon: Option<Icon>,
    game: GameSettings,
    keys: KeyReader,
    saved_keys: Actions,
    saved: Chosen,
    /// The one that the game has for this computer.
    language: String,
    since_saving: Duration,
    /// What the window and the mouse follow.
    settings: SettingsInfo,
    before: Before<W>,
    now: Sim<W>,
    /// What the last frame showed of these two.
    seen: Vec<Seen>,
    clock: Clock,
    mouse: [i16; 2],
    /// The shape of the window, as in [`Pad::with_window`].
    window: u16,
    crash: Option<Crash>,
    dev: Dev,
    pictures: Pictures,
    sounds: SoundPlayer,
    fonts: Fonts,
}

impl<W: Project> Program for Player<W> {
    fn title(&self) -> String {
        let blocks = self.now.game().blocks();
        blocks.scenes.in_language(&self.title, &blocks.settings.language).into_owned()
    }

    fn window_size(&self) -> WindowSize {
        match self.settings.resolution {
            rows if rows > 0 && !self.settings.whole_pixels => WindowSize::Pixels(size_of(rows)),
            _ => WindowSize::Normal(self.game.window.map(|side| side.max(1) as u32)),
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
        let fps_cap = controls.current_cap();
        self.clock.pass(elapsed, fps_cap);
        let mut has_switched = controls.full_screen != self.settings.full_screen;
        while self.crash.is_none() && self.clock.take_tick() {
            let began = Instant::now();
            self.before.follow(&mut self.now);
            let pads = self.keys.pads(self.mouse);
            let mut first = pads.first().with_window(self.window);
            if mem::take(&mut has_switched) {
                first = first.with_switched_window();
            }
            self.keys.next_tick();
            if let Err(crash) = step(&mut self.dev, &mut self.now, &pads.with_first(first)) {
                eprintln!("{crash}");
                // The last good state stays on the screen.
                self.now = self.before.sim().clone();
                self.crash = Some(crash);
                self.sounds.hush();
                break;
            }
            self.sounds.hear(&soundscape(&self.now.game().soundscape()));
            self.keys.follow(&lindworm_link::settings(&self.now.game().blocks()));
            if let Some(wish) = self.now.game().blocks().keys.wish() {
                let wish = lindworm_link::wish(wish);
                // A page cannot close itself, and would only stand still.
                controls.quit |= wish == WishInfo::Quit && !cfg!(target_family = "wasm");
                self.keys.grant(&wish);
            }
            if self.clock.gives_up(began.elapsed(), fps_cap) {
                break;
            }
        }

        self.since_saving += elapsed;
        if self.since_saving >= SAVE_EVERY {
            self.save_chosen();
        }
        self.follow_settings(controls);
        if self.crash.is_none() {
            controls.rumble = self.keys.rumble(&self.settings);
        }

        let part = self.clock.part();
        look(&mut self.seen, [self.before.sim(), &self.now], self.window);
        let mut views = between(&self.seen[0].views, &self.seen[1].views, part);
        views.iter_mut().for_each(|view| self.keys.fill_in(view));
        let fit = Fit::new(&views[0], screen.size);
        let [x, y] = controls.mouse_pixels;
        let from_middle = [x - screen.size[0] / 2.0, screen.size[1] / 2.0 - y];
        self.mouse = fit.mouse(from_middle);
        self.window = fit.window();
        self.fonts.allow(controls.largest_picture);
        self.fonts.begin_frame();
        self.pictures.begin_frame(1.0);
        let media = Media { pictures: &self.pictures, fonts: &self.fonts };
        let mut layers = layers(&views, viewport, media);
        if let (Some(Layer { canvas, .. }), Some(top)) = (layers.last_mut(), views.last()) {
            if self.settings.pointer == PointerInfo::Crosshair && self.crash.is_none() {
                paint_crosshair(canvas, Fit::new(top, screen.size).world(from_middle));
            }
            if let Some(crash) = &self.crash {
                show_crash(canvas, crash);
            }
        }
        self.dev.frame(controls, screen, &mut layers, (&views, &self.now));
        layers
    }

    fn pictures(&mut self) -> Option<&mut PictureTextures> {
        Some(self.pictures.textures())
    }

    fn signs(&mut self) -> Option<&mut Atlas> {
        Some(self.fonts.atlas())
    }

    fn charts(&mut self) -> Option<&mut Atlas> {
        self.pictures.charts_atlas()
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
        let mut written = chosen.clone();
        // Whoever did not choose a language gets a better one as soon as the game has it.
        if written.settings.language == self.language {
            written.settings.language.clear();
        }
        let lines = written.lines(&self.game).join("\n");
        if let Err(problem) = storage::save(&self.package, CHOSEN, &lines) {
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
            || settings.whole_pixels != last.whole_pixels
            || is_window && settings.full_screen != last.full_screen;
        if settings.resolution > 0 && !settings.whole_pixels && is_window && has_changed {
            controls.wanted_size = Some(size_of(settings.resolution));
        }
        // A window has the size that was chosen, but a screen and a page do not.
        let is_stretched =
            controls.full_screen || settings.whole_pixels || cfg!(target_family = "wasm");
        controls.quality = Quality {
            rows: if is_stretched { settings.resolution as u32 } else { 0 },
            whole_pixels: settings.whole_pixels,
            is_unsynced: !settings.vsync,
            low_latency: settings.low_latency,
            brightness: settings.brightness,
        };
        controls.fps_cap = settings.fps_cap;
        controls.background_fps_cap = settings.background_fps_cap;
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
    LONGEST_CATCH_UP + frame_gap(fps_cap)
}

/// The time from one frame to the next that the game asks for, or nothing without a cap.
fn frame_gap(fps_cap: u32) -> Duration {
    Duration::from_secs(1).checked_div(fps_cap).unwrap_or_default()
}

/// Says how many ticks of the rules each frame has to do. All times are given to it.
#[derive(Default)]
struct Clock {
    /// Time that has passed but was not played yet.
    due: Duration,
    /// How long the ticks of this frame took.
    spent: Duration,
    /// Whether the last tick took longer than it lasts.
    was_slow: bool,
}

impl Clock {
    /// Begins a frame, this long after the last one.
    fn pass(&mut self, elapsed: Duration, fps_cap: u32) {
        self.due = (self.due + elapsed).min(longest_catch_up(fps_cap));
        self.spent = Duration::ZERO;
    }

    /// Whether another tick is due, which then counts as played.
    fn take_tick(&mut self) -> bool {
        let is_due = self.due >= TICK;
        if is_due {
            self.due -= TICK;
        }
        is_due
    }

    /// Call it after each tick with the time that it took. If it says yes, the frame has
    /// to be shown now, and the rest of what is due is never played.
    ///
    /// Ticks that take longer than they last can never be caught up with, and trying to
    /// would only show a few pictures a second. One slow tick says nothing about that, so
    /// it takes two in a row. And if the game wants long frames, ticks may fill them.
    fn gives_up(&mut self, took: Duration, fps_cap: u32) -> bool {
        self.spent += took;
        let is_slow = took > TICK;
        let was_slow = mem::replace(&mut self.was_slow, is_slow);
        let gives_up = is_slow && was_slow && self.spent >= frame_gap(fps_cap).max(SLOW_FRAME);
        if gives_up {
            self.due = self.due.min(TICK);
        }
        gives_up
    }

    /// How far the picture is from the tick before the last one to the last one.
    fn part(&self) -> f32 {
        (self.due.as_secs_f32() / TICK.as_secs_f32()).min(1.0)
    }
}

/// Does one tick of the rules. A crash names that tick as the editor does, which
/// counts the first one as 1.
fn step<W: Project>(dev: &mut Dev, sim: &mut Sim<W>, pads: &[Pad]) -> Result<(), Crash> {
    dev.step(sim, pads).map_err(|crash| Crash { tick: crash.tick + 1, ..crash })
}

/// What a window of this shape shows.
fn views<W: Project>(sim: &Sim<W>, window: u16) -> Vec<Scenery> {
    let mut views: Vec<Scenery> =
        sim.game().pictures_in(window).iter().map(lindworm_link::picture).collect();
    // What the rules draw for the person who makes the game is not for players.
    views.iter_mut().for_each(|view| view.marks.clear());
    views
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
    fn each_tick_is_worked_out_once_for_a_window() {
        let start = Sim::<World>::new(1, &Scene::default());
        let mut next = start.clone();
        next.step(&[Pad::default()]);
        let mut seen = Vec::new();
        look(&mut seen, [&start, &start], 100);
        look(&mut seen, [&start, &next], 100);
        let shown = |seen: &[Seen]| seen.iter().map(|it| (it.tick, it.window)).collect::<Vec<_>>();
        assert_eq!(shown(&seen), [(0, 100), (1, 100)]);

        // A mark shows which ones were kept.
        let mark = |seen: &mut Vec<Seen>| seen[1].views[0].background = [1, 2, 3, 4];
        let is_marked = |seen: &Seen| seen.views[0].background == [1, 2, 3, 4];
        mark(&mut seen);
        look(&mut seen, [&start, &next], 100);
        assert!(is_marked(&seen[1]), "nothing changed");
        let mut last = next.clone();
        last.step(&[Pad::default()]);
        look(&mut seen, [&next, &last], 100);
        assert!(is_marked(&seen[0]) && !is_marked(&seen[1]), "the last one is now the one before");
        look(&mut seen, [&next, &last], 200);
        assert!(!is_marked(&seen[0]), "a window of another shape shows something else");
        assert_eq!(shown(&seen), [(1, 200), (2, 200)]);
    }

    #[test]
    fn a_low_cap_does_not_slow_the_rules_down() {
        for cap in [1, 5, 10, 30] {
            let gap = Duration::from_secs(1) / cap;
            assert!(longest_catch_up(cap) >= gap + LONGEST_CATCH_UP, "{cap}");
        }
        assert_eq!(longest_catch_up(0), LONGEST_CATCH_UP);
    }

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// A screen, and what a game that runs on it needs.
    #[derive(Clone, Copy, Debug)]
    struct Run {
        /// Pictures that the screen shows in a second.
        screen: u32,
        vsync: bool,
        fps_cap: u32,
        /// How long it takes to draw a picture.
        drawing: Duration,
        /// Whether the window stands still now and then.
        stalls: bool,
    }

    #[derive(PartialEq, Debug)]
    struct Played {
        /// The ticks of each frame, and how far the picture was between two of them.
        frames: Vec<(u32, f32)>,
        ticks_per_second: f64,
        frames_per_second: f64,
    }

    /// Ten seconds or more of a game. `took` says how long the tick with a number takes,
    /// and `may_give_up` whether the clock may drop time.
    fn play_frames(run: Run, took: impl Fn(u32) -> Duration, may_give_up: bool) -> Played {
        let Run { screen, vsync, fps_cap, drawing, stalls } = run;
        let mut clock = Clock::default();
        let refresh = Duration::from_secs(1) / screen;
        let (mut elapsed, mut ticks, mut passed) = (refresh, 0, Duration::ZERO);
        let mut frames = Vec::new();
        for frame in 0..600_u32 {
            clock.pass(elapsed, fps_cap);
            let (mut done, mut work) = (0, drawing);
            while clock.take_tick() {
                let took = took(ticks);
                (ticks, done, work) = (ticks + 1, done + 1, work + took);
                if may_give_up && clock.gives_up(took, fps_cap) {
                    break;
                }
            }
            frames.push((done, clock.part()));
            // Without a screen to wait for, a frame still takes a moment.
            elapsed = work.max(frame_gap(fps_cap)).max(Duration::from_micros(500));
            if vsync {
                // Shown at the next refresh.
                let refreshes = elapsed.as_nanos().div_ceil(refresh.as_nanos()) as u32;
                elapsed = refresh * refreshes;
            }
            if stalls && frame % 97 == 50 {
                elapsed += millis(u64::from(frame) * 3);
            }
            passed += elapsed;
        }
        Played {
            frames,
            ticks_per_second: f64::from(ticks) / passed.as_secs_f64(),
            frames_per_second: 600.0 / passed.as_secs_f64(),
        }
    }

    fn screens() -> impl Iterator<Item = Run> {
        [30, 60, 144].into_iter().flat_map(|screen| {
            [true, false].into_iter().flat_map(move |vsync| {
                [0, 2, 5].map(|drawing| Run {
                    screen,
                    vsync,
                    fps_cap: 0,
                    drawing: millis(drawing),
                    stalls: false,
                })
            })
        })
    }

    #[test]
    fn ticks_that_are_fast_enough_run_as_if_there_were_no_limit() {
        let costs = [0, 1_000, 5_000, 12_000, 16_000, TICK.as_micros() as u64];
        for screen in screens() {
            for fps_cap in [0, 10, 30, 60, 144] {
                let run = Run { fps_cap, stalls: true, ..screen };
                for cost in costs.map(Duration::from_micros) {
                    let play = |may| play_frames(run, |_| cost, may);
                    assert_eq!(play(true), play(false), "{run:?}, {cost:?}");
                }
                // One slow tick among fast ones, such as one that loads a level.
                let took = |tick| millis(if tick % 41 == 7 { 500 } else { 5 });
                let play = |may| play_frames(run, took, may);
                assert_eq!(play(true), play(false), "{run:?}");
            }
        }
    }

    #[test]
    fn a_long_stall_is_made_up_as_far_as_ever() {
        let mut clock = Clock::default();
        clock.pass(millis(5000), 0);
        let mut ticks = 0;
        while clock.take_tick() {
            ticks += 1;
            assert!(!clock.gives_up(millis(1), 0));
        }
        assert_eq!(ticks, 6);
    }

    /// Against a clock without a limit. A screen that waits for its refresh costs a slow
    /// game some of its ticks, but never more than a sixth.
    #[test]
    fn ticks_that_are_too_slow_show_more_pictures_and_lose_little() {
        for run in screens() {
            for cost in [17, 18, 20, 25, 30, 40, 60] {
                let [now, before] =
                    [true, false].map(|may| play_frames(run, |_| millis(cost), may));
                let ticks = now.ticks_per_second / before.ticks_per_second;
                assert!(ticks > 0.83, "{run:?}, {cost} ms: {ticks} of the ticks");
                let pictures = now.frames_per_second / before.frames_per_second;
                assert!(pictures > 0.999, "{run:?}, {cost} ms: {pictures} of the pictures");
            }
        }
    }

    #[test]
    fn a_frame_of_a_slow_game_gets_the_time_of_three_ticks() {
        let screen = Run { fps_cap: 0, screen: 60, vsync: true, drawing: millis(2), stalls: true };
        for (cost, ticks) in [(17, 3), (20, 3), (30, 2), (40, 2), (60, 1)] {
            let frames = play_frames(screen, |_| millis(cost), true).frames;
            assert!(frames[10..].iter().all(|&frame| frame == (ticks, 1.0)), "{cost} ms");
        }
        // Where the game asks for long frames, ticks fill them.
        for (fps_cap, ticks) in [(60, 2), (30, 2), (10, 4)] {
            let frames = play_frames(Run { fps_cap, ..screen }, |_| millis(28), true).frames;
            assert!(frames[10..].iter().all(|&frame| frame == (ticks, 1.0)), "cap {fps_cap}");
        }
    }

    #[test]
    fn a_game_that_is_fast_again_runs_as_before() {
        let screen = Run { fps_cap: 0, screen: 60, vsync: true, drawing: millis(2), stalls: true };
        let took = |tick| millis(if tick < 100 { 30 } else { 5 });
        let frames = play_frames(screen, took, true).frames;
        // Once nothing is left over, there is one tick for each frame.
        assert!(frames[110..140].iter().all(|frame| frame.0 == 1), "{:?}", &frames[95..115]);
    }

    #[test]
    fn a_crash_names_the_tick_that_could_not_be_done() {
        let mut sim = Sim::<World>::new(0, &Scene::default());
        assert!(step(&mut Dev::default(), &mut sim, &[Pad::default()]).is_ok());
        assert!(step(&mut Dev::default(), &mut sim, &[Pad::default()]).is_ok());
        let crash =
            step(&mut Dev::default(), &mut sim, &[Pad::default()]).expect_err("the rule fails");
        assert_eq!((crash.tick, crash.system), (3, "fail"));
    }
}
