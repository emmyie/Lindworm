use std::time::Duration;
use std::{io, mem, thread};

use lindworm_app::{
    Controls, Icon, KeyCode, Layer, Program, Quality, Screen, WindowSize, languages, open_window,
    storage,
};
use lindworm_draw::{Atlas, Canvas, Color, PictureTextures};
use lindworm_link::{PointerInfo, RegionFiles, SettingsInfo, WishInfo, soundscape};
use lindworm_run::Crash;
use lindworm_world::{Actions, Before, Chosen, GameSettings, Project, Scene, Sim};
use web_time::{Instant, SystemTime};

use crate::clock::{Clock, Ended, Ticking};
use crate::dev::Dev;
use crate::helper::Helper;
use crate::paint::Blend;
use crate::turn::{Done, Running, Seen, Task, pictured, turn};
use crate::{
    Fit, Fonts, KeyReader, Media, NORMAL_RATIO, Pictures, SoundPlayer, fill_layers, hold_mouse,
    icon_of, paint_crosshair,
};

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
pub fn play<W: Project + Send>(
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
    let before = Before::new(&mut start);
    let mut seen = Vec::new();
    // A game whose first picture cannot be made cannot start.
    look(&mut seen, [before.sim(), &start], 0).map_err(io::Error::other)?;
    let wanted = lindworm_link::settings(&start.game().blocks());
    let title = title(name, &scene.game);
    let player = Player {
        package: name.to_owned(),
        shown_title: in_language(&title, &start),
        title,
        icon,
        game: scene.game.clone(),
        saved_keys: keys.chosen(),
        saved,
        language,
        since_saving: SAVE_EVERY,
        settings: wanted.clone(),
        wanted,
        keys,
        running: Some(Box::new(Running { now: start, before })),
        helper: Helper::new("lindworm-rules", turn::<W>),
        seen,
        blend: Blend::default(),
        clock: Clock::default(),
        mouse: [0, 0],
        window: 0,
        switch: Switch::default(),
        wants_to_quit: false,
        crash: None,
        dev: Dev::default(),
        pictures,
        sounds,
        fonts,
    };
    open_window(player).map_err(io::Error::other)
}

/// The title of the window in the language of the game.
fn in_language<W: Project>(title: &str, sim: &Sim<W>) -> String {
    let blocks = sim.game().blocks();
    blocks.scenes.in_language(title, &blocks.settings.language).into_owned()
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

/// Works out what these two ticks look like. That takes the longest of all with many
/// particles, and each tick is needed for more than one frame. The pictures that are missing
/// are made first, so that a panic in one leaves the old ones in place. Returns how many
/// pictures were made.
fn look<W: Project>(
    seen: &mut Vec<Seen>,
    ticks: [&Sim<W>; 2],
    window: u16,
) -> Result<usize, String> {
    let mut made: Vec<(u32, Seen)> = Vec::new();
    for sim in ticks {
        let is_it = |seen: &Seen| (seen.tick, seen.window) == (sim.tick(), window);
        let is_made = |made: &(u32, Seen)| (made.0, made.1.window) == (sim.tick(), window);
        if !seen.iter().any(is_it) && !made.iter().any(is_made) {
            made.push((sim.tick(), pictured(sim, window)?));
        }
    }
    let count = made.len();
    // Nothing above can panic now; swap the old pictures for the new ones.
    let mut old = mem::take(seen);
    let mut made = made.into_iter();
    for sim in ticks {
        let is_it = |seen: &Seen| (seen.tick, seen.window) == (sim.tick(), window);
        // Two sims of the same tick keep the one picture between them.
        if let Some(place) = seen.iter().position(is_it) {
            seen.push(seen[place].clone());
            continue;
        }
        match old.iter().position(is_it) {
            Some(place) => seen.push(old.remove(place)),
            None => {
                let (_, made) = made.next().expect("a picture was made for each missing tick");
                seen.push(made);
            }
        }
    }
    Ok(count)
}

/// Somebody switched the window between full screen and not, which the rules have to hear of
/// once. They answer only when their tick is done, which may be frames later.
#[derive(Default)]
struct Switch {
    /// The next tick is to hear of it.
    is_wanted: bool,
    /// A tick that heard of it has not been taken back.
    is_out: bool,
}

impl Switch {
    /// Whether the window and the rules, as of the last tick taken back, are full screen.
    fn note(&mut self, window: bool, rules: bool) {
        self.is_wanted = window != (rules ^ self.is_out);
    }

    /// Whether the tick that is handed out now hears of it.
    fn hand_out(&mut self) -> bool {
        let is_wanted = mem::take(&mut self.is_wanted);
        self.is_out |= is_wanted;
        is_wanted
    }

    fn take_back(&mut self) {
        self.is_out = false;
    }
}

struct Player<W: Project + Send> {
    package: String,
    /// As the game has it.
    title: String,
    /// In the language of the last tick.
    shown_title: String,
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
    /// What the rules want of them, as of the last tick.
    wanted: SettingsInfo,
    /// The running game. It is away while a tick of it is done.
    running: Option<Box<Running<W>>>,
    helper: Helper<Task<W>, Done<W>>,
    /// What the tick before the last one and the last one look like.
    seen: Vec<Seen>,
    /// The same between the two, as it is shown.
    blend: Blend,
    clock: Clock,
    mouse: [i16; 2],
    /// The shape of the window, as in [`lindworm_world::Pad::with_window`].
    window: u16,
    switch: Switch,
    wants_to_quit: bool,
    crash: Option<Crash>,
    dev: Dev,
    pictures: Pictures,
    sounds: SoundPlayer,
    fonts: Fonts,
}

impl<W: Project + Send> Program for Player<W> {
    fn title(&self) -> String {
        self.shown_title.clone()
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

    fn frame(
        &mut self,
        controls: &mut Controls,
        screen: Screen,
        elapsed: Duration,
        layers: &mut Vec<Layer>,
    ) {
        let viewport = [0.0, 0.0, screen.size[0], screen.size[1]];
        hold_mouse(controls, viewport, &self.settings);
        let is_full =
            controls.pressed(KeyCode::F11) || controls.alt() && controls.pressed(KeyCode::Enter);
        controls.full_screen ^= is_full;

        self.keys.read(controls);
        self.save_keys();
        let fps_cap = controls.current_cap();
        self.since_saving += elapsed;
        self.switch.note(controls.full_screen, self.settings.full_screen);
        let mut clock = mem::take(&mut self.clock);
        // The times that the controls have are those of the last frame, and so is this.
        let waited = clock.waited();
        clock.run(elapsed, fps_cap, self.settings.vsync, self);
        self.clock = clock;
        controls.quit |= mem::take(&mut self.wants_to_quit);

        self.follow_settings(controls);
        if self.crash.is_none() {
            controls.rumble = self.keys.rumble(&self.settings);
        }

        let part = self.clock.part();
        // While the game is away, the window shows what it showed, even if it has another
        // shape by now.
        if let Some(game) = &self.running
            && let Err(message) = look(&mut self.seen, [game.before.sim(), &game.now], self.window)
        {
            // The picture could not be made; say so and stop, as after a crash of the rules.
            self.crash = Some(Crash { tick: game.now.tick() + 1, system: "picture", message });
            self.sounds.hush();
        }
        // `look` puts one picture for each of the two ticks, and leaves the old ones in place
        // when it fails, so there are always two here.
        let [before, now] = [&self.seen[0], &self.seen[1]];
        let ticks = [before.number, now.number];
        let views = self.blend.at(ticks, [&before.views, &now.views], part);
        views.iter_mut().for_each(|view| self.keys.fill_in(view));
        // A window shows at least one picture, as `Cameras::views` promises, so this is never
        // empty.
        let fit = Fit::new(&views[0], screen.size);
        let [x, y] = controls.mouse_pixels;
        let from_middle = [x - screen.size[0] / 2.0, screen.size[1] / 2.0 - y];
        self.mouse = fit.mouse(from_middle);
        self.window = fit.window();
        self.fonts.allow(controls.largest_picture);
        self.fonts.begin_frame();
        self.pictures.begin_frame(1.0);
        let media = Media { pictures: &self.pictures, fonts: &self.fonts };
        fill_layers(layers, views, viewport, media);
        if let (Some(Layer { canvas, .. }), Some(top)) = (layers.last_mut(), views.last()) {
            if self.settings.pointer == PointerInfo::Crosshair && self.crash.is_none() {
                paint_crosshair(canvas, Fit::new(top, screen.size).world(from_middle));
            }
            if let Some(crash) = &self.crash {
                show_crash(canvas, crash);
            }
        }
        self.dev.frame(controls, screen, layers, (views, waited), media);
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

impl<W: Project + Send> Ticking for Player<W> {
    fn is_done_elsewhere(&self) -> bool {
        self.helper.is_threaded()
    }

    fn begin(&mut self) {
        if self.crash.is_some() {
            return;
        }
        let Some(game) = self.running.take() else { return };
        let pads = self.keys.pads(self.mouse);
        let mut first = pads.first().with_window(self.window);
        if self.switch.hand_out() {
            first = first.with_switched_window();
        }
        self.keys.next_tick();
        let pads = pads.with_first(first).to_vec();
        self.helper.hand_out(Task { game, pads, window: self.window });
    }

    fn end(&mut self, waits: bool) -> Option<Ended> {
        if self.running.is_some() {
            return None;
        }
        let waiting = Instant::now();
        let done = self.helper.take_back(waits)?;
        self.switch.take_back();
        // Where there is no other thread, the tick was done when it was begun.
        let waited = if self.helper.is_threaded() { waiting.elapsed() } else { done.took };
        self.dev.note(done.measured);
        // The one before the last one is not needed any more. Where the picture could not be
        // made, the window keeps showing the last good one.
        if let Some(seen) = done.seen {
            self.seen.remove(0);
            self.seen.push(seen);
        }
        let game = self.running.insert(done.game);
        if let Some(crash) = done.crash {
            eprintln!("{crash}");
            self.crash = Some(crash);
            self.sounds.hush();
            return None;
        }
        let blocks = game.now.game().blocks();
        self.sounds.hear(&soundscape(&game.now.game().soundscape()));
        self.wanted = lindworm_link::settings(&blocks);
        self.keys.follow(&self.wanted);
        if let Some(wish) = blocks.keys.wish() {
            let wish = lindworm_link::wish(wish);
            // A page cannot close itself, and would only stand still.
            self.wants_to_quit |= wish == WishInfo::Quit && !cfg!(target_family = "wasm");
            self.keys.grant(&wish);
        }
        self.shown_title = in_language(&self.title, &game.now);
        if self.since_saving >= SAVE_EVERY {
            self.save_chosen();
        }
        Some(Ended { took: done.took, waited })
    }
}

impl<W: Project + Send> Drop for Player<W> {
    fn drop(&mut self) {
        // What the last tick chose is saved too. Not while the program is already going down:
        // the thread of the rules may be what stopped, and asking it would panic once more.
        if self.running.is_none() && !thread::panicking() {
            self.end(true);
        }
        self.save_chosen();
    }
}

impl<W: Project + Send> Player<W> {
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
        let Some(game) = &self.running else { return };
        let chosen = game.now.game().blocks().chosen();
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
        let mut settings = self.wanted.clone();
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
    use lindworm_world::Pad;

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
    fn a_switch_of_the_window_is_told_once() {
        let mut switch = Switch::default();
        switch.note(true, false);
        assert!(switch.hand_out());
        // The tick is not done within its frame, so the rules still have their old answer.
        switch.note(true, false);
        switch.take_back();
        assert!(!switch.hand_out(), "the next tick would switch the window back");
        switch.note(true, true);
        assert!(!switch.hand_out());
        // Switched again while a tick with the first switch is out.
        switch.note(false, true);
        assert!(switch.hand_out());
        switch.note(true, true);
        switch.take_back();
        assert!(switch.hand_out());
    }

    #[test]
    fn each_tick_is_worked_out_once_for_a_window() {
        let start = Sim::<World>::new(1, &Scene::default());
        let mut next = start.clone();
        next.step(&[Pad::default()]);
        let mut seen = Vec::new();
        let made = look(&mut seen, [&start, &start], 100).expect("a picture");
        // One picture is made for two sims of the same tick, and kept for both.
        assert_eq!(made, 1);
        assert_eq!(seen[0].number, seen[1].number);
        let made = look(&mut seen, [&start, &next], 100).expect("a picture");
        // Only the tick that is not seen yet is worked out.
        assert_eq!(made, 1);
        let shown = |seen: &[Seen]| seen.iter().map(|it| (it.tick, it.window)).collect::<Vec<_>>();
        assert_eq!(shown(&seen), [(0, 100), (1, 100)]);

        // A mark shows which ones were kept.
        let mark = |seen: &mut Vec<Seen>| seen[1].views[0].background = [1, 2, 3, 4];
        let is_marked = |seen: &Seen| seen.views[0].background == [1, 2, 3, 4];
        mark(&mut seen);
        let made = look(&mut seen, [&start, &next], 100).expect("a picture");
        assert_eq!(made, 0, "both ticks are already seen");
        assert!(is_marked(&seen[1]), "nothing changed");
        let mut last = next.clone();
        last.step(&[Pad::default()]);
        let made = look(&mut seen, [&next, &last], 100).expect("a picture");
        assert_eq!(made, 1);
        assert!(is_marked(&seen[0]) && !is_marked(&seen[1]), "the last one is now the one before");
        let made = look(&mut seen, [&next, &last], 200).expect("a picture");
        assert_eq!(made, 2, "a window of another shape needs both pictures anew");
        assert!(!is_marked(&seen[0]), "a window of another shape shows something else");
        assert_eq!(shown(&seen), [(1, 200), (2, 200)]);
        // Two sims of one tick share the picture that there is, and none is made anew.
        let made = look(&mut seen, [&last, &last], 200).expect("a picture");
        assert_eq!(made, 0);
        assert_eq!(shown(&seen), [(2, 200), (2, 200)]);
        assert_eq!(seen[0].number, seen[1].number);
    }
}
