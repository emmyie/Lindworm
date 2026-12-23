use std::path::PathBuf;
use std::time::Duration;

use lindworm_app::{
    Canvas, Color, Controls, KeyCode, LONGEST_CATCH_UP, Layer, Program, Screen, View, fit_viewport,
    new_seed,
};
use lindworm_run::{History, Replay};
use lindworm_sim::{Game, Sim};

use crate::describe::{changed, describe};
use crate::ui::{ACCENT, DIM, LINE_HEIGHT, Rect, TEXT, Ui};
use crate::{Event, GameOf, Inspect, Thing};

/// After a jump, effects such as sparks are rebuilt from this many ticks.
const EFFECT_TICKS: u32 = 60;
/// Ticks to step while Shift is held.
const LONG_STEP: u32 = 10;
/// How much slower slow motion is.
const SLOW_MOTION: u32 = 4;

const PANEL: u32 = 0x1b2030;
const CHANGED: u32 = 0xffe08a;
const PROBLEM: u32 = 0xff5d5d;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Paused,
    /// Repeats what was recorded.
    Replaying,
    /// The user plays, and it is recorded.
    Live,
}

pub struct Inspector<I: Inspect> {
    history: History<GameOf<I>>,
    /// Where the current run is saved. `None` until the user plays part of it.
    file: Option<PathBuf>,
    events: Vec<(u32, Event)>,

    /// The moment on screen, and the one a tick earlier.
    after: Sim<GameOf<I>>,
    before: Sim<GameOf<I>>,
    view: I::View,

    mode: Mode,
    slow: bool,
    /// Time that has passed but has not been simulated yet.
    unspent: Duration,
    selected: Option<String>,
    dragging_timeline: bool,
    /// How far down the values are scrolled.
    scroll: f32,
    message: String,
}

impl<I: Inspect> Inspector<I> {
    pub fn new_game() -> Inspector<I> {
        let mut inspector = Inspector::with(History::new(new_seed()));
        inspector.mode = Mode::Live;
        inspector.message = "PRESS TAB TO FREEZE".to_owned();
        inspector
    }

    /// Shows the end of a recording, where the interesting part usually is.
    pub fn open(replay: &Replay, name: &str) -> Result<Inspector<I>, String> {
        let history = History::load(replay).map_err(|error| error.to_string())?;
        let mut inspector = Inspector::with(history);
        inspector.message = name.to_owned();
        inspector.go_to(inspector.history.last_tick());
        Ok(inspector)
    }

    fn with(history: History<GameOf<I>>) -> Inspector<I> {
        let start = history.at(0);
        let mut events = Vec::new();
        let mut before = start.clone();
        for tick in 1..=history.last_tick() {
            let mut after = before.clone();
            after.step(&history.replay().inputs_at(tick - 1).expect("the tick is in the past"));
            events.extend(events_of::<I>(&before, &after));
            before = after;
        }
        Inspector {
            history,
            file: None,
            events,
            after: start.clone(),
            before: start,
            view: I::View::default(),
            mode: Mode::Paused,
            slow: false,
            unspent: Duration::ZERO,
            selected: None,
            dragging_timeline: false,
            scroll: 0.0,
            message: String::new(),
        }
    }

    fn tick(&self) -> u32 {
        self.after.tick()
    }

    fn go_to(&mut self, tick: u32) {
        let tick = tick.min(self.history.last_tick());
        if tick == self.tick() {
            return;
        }
        if tick != self.tick() + 1 {
            self.after = self.history.at(tick.saturating_sub(EFFECT_TICKS));
            self.before = self.after.clone();
            self.view = I::View::default();
        }
        while self.tick() < tick {
            let inputs = self.history.replay().inputs_at(self.tick());
            self.before.clone_from(&self.after);
            self.after.step(&inputs.expect("the tick is in the past"));
            self.view.after_tick(self.before.game(), self.after.game());
        }
    }

    /// Jumps to the closest event before or after the current tick.
    fn go_to_event(&mut self, forward: bool) {
        let now = self.tick();
        let mut ticks = self.events.iter().map(|(tick, _)| *tick);
        let target =
            if forward { ticks.find(|tick| *tick > now) } else { ticks.rfind(|tick| *tick < now) };
        self.mode = Mode::Paused;
        if let Some(tick) = target {
            self.go_to(tick);
        }
    }

    fn new_run(&mut self) {
        self.save();
        *self = Inspector::new_game();
    }

    /// Lets the user play on from the tick on screen, as a new recording.
    fn take_over(&mut self) {
        let tick = self.tick();
        let continues = self.file.is_some() && tick == self.history.last_tick();
        if !continues || self.history.crash().is_some() {
            self.history = self.history.branch(tick);
            self.events.retain(|(at, _)| *at <= tick);
            self.file = None;
        }
        self.mode = Mode::Live;
        self.message = format!("PLAYING FROM TICK {tick}");
    }

    fn freeze(&mut self) {
        self.mode = Mode::Paused;
        self.save();
    }

    /// Saves the run if the user has played part of it.
    fn save(&mut self) {
        let Some(path) = &self.file else { return };
        let saved = std::fs::create_dir_all("runs")
            .and_then(|()| std::fs::write(path, self.history.replay().to_text()));
        self.message = match saved {
            Ok(()) => format!("SAVED {}", path.display()),
            Err(error) => format!("CANNOT SAVE {}: {error}", path.display()),
        };
    }

    fn play_tick(&mut self, controls: &Controls) {
        let inputs = self.view.inputs(self.after.game(), controls);
        self.file.get_or_insert_with(unused_file::<GameOf<I>>);
        if self.history.push(&inputs).is_err() {
            return self.freeze();
        }
        let next = self.history.at(self.tick() + 1);
        self.before = std::mem::replace(&mut self.after, next);
        self.view.after_tick(self.before.game(), self.after.game());
        self.events.extend(events_of::<I>(&self.before, &self.after));
    }

    fn handle_keys(&mut self, controls: &Controls) {
        if self.mode == Mode::Live {
            if controls.pressed(KeyCode::Tab) {
                self.freeze();
            } else if self.view.wants_restart(self.after.game(), controls) {
                self.new_run();
            }
            return;
        }
        if controls.pressed(KeyCode::Tab) {
            return self.take_over();
        }
        if controls.pressed(KeyCode::Space) {
            self.toggle_replay();
        }
        let shift = controls.key(KeyCode::ShiftLeft) || controls.key(KeyCode::ShiftRight);
        let step = if shift { LONG_STEP } else { 1 };
        for (key, tick) in [
            (KeyCode::ArrowLeft, self.tick().saturating_sub(step)),
            (KeyCode::ArrowRight, self.tick() + step),
            (KeyCode::Home, 0),
            (KeyCode::End, self.history.last_tick()),
        ] {
            if controls.typed(key) {
                self.mode = Mode::Paused;
                self.go_to(tick);
            }
        }
        if controls.typed(KeyCode::ArrowUp) {
            self.go_to_event(false);
        }
        if controls.typed(KeyCode::ArrowDown) {
            self.go_to_event(true);
        }
    }

    fn toggle_replay(&mut self) {
        self.mode = match self.mode {
            Mode::Replaying => Mode::Paused,
            // At the end, start over instead of doing nothing.
            _ if self.tick() == self.history.last_tick() => {
                self.go_to(0);
                Mode::Replaying
            }
            _ => Mode::Replaying,
        };
    }

    /// Runs as many ticks as real time calls for. Returns how far the next tick
    /// has come, from 0 to 1.
    fn catch_up(&mut self, controls: &Controls, elapsed: Duration) -> f32 {
        let slowdown = if self.slow { SLOW_MOTION } else { 1 };
        let tick_length = Duration::from_secs(1) / I::View::TICKS_PER_SECOND * slowdown;
        self.unspent += elapsed.min(LONGEST_CATCH_UP);
        while self.unspent >= tick_length {
            self.unspent -= tick_length;
            match self.mode {
                Mode::Paused => {}
                Mode::Live => self.play_tick(controls),
                Mode::Replaying if self.tick() == self.history.last_tick() => {
                    self.mode = Mode::Paused;
                }
                Mode::Replaying => self.go_to(self.tick() + 1),
            }
        }
        match self.mode {
            Mode::Paused => 1.0,
            _ => self.unspent.as_secs_f32() / tick_length.as_secs_f32(),
        }
    }

    fn select(&mut self, [x, y]: [f32; 2]) {
        let things = I::things(self.after.game());
        let hit = things.iter().rev().find(|thing| {
            let [dx, dy] = [thing.position[0] - x, thing.position[1] - y];
            dx.hypot(dy) <= thing.radius * 1.5
        });
        self.selected = hit.map(|thing| thing.name.clone());
        self.scroll = 0.0;
    }

    fn draw_game(&self, blend: f32) -> Canvas {
        let mut canvas = Canvas::new(I::View::VIEW_HALF);
        self.view.draw(self.before.game(), self.after.game(), blend, &mut canvas);
        if let (Mode::Paused, Some(name)) = (self.mode, &self.selected)
            && let Some(thing) = I::things(self.after.game()).iter().find(|it| it.name == *name)
        {
            draw_corners(&mut canvas, thing);
        }
        canvas
    }

    fn draw_header(&self, ui: &mut Ui, mut row: Rect) {
        let (name, color) = match self.mode {
            Mode::Live => ("LIVE", PROBLEM),
            Mode::Replaying => ("REPLAY", ACCENT),
            Mode::Paused => ("PAUSED", CHANGED),
        };
        row.cut_left(12.0);
        ui.label(row.cut_left(72.0), Color::hex(color), name);
        let ticks = format!("TICK {} / {}", self.tick(), self.history.last_tick());
        ui.label(row.cut_left(190.0), Color::hex(TEXT), &ticks);
        if let Some(crash) = self.history.crash() {
            ui.label(row, Color::hex(PROBLEM), &crash.to_string());
        } else {
            ui.label(row, Color::hex(DIM), &self.message);
        }
    }

    fn draw_values(&mut self, ui: &mut Ui, panel: Rect, controls: &Controls) {
        ui.fill(panel, Color::hex(PANEL));
        let area = panel.inset(12.0);
        if panel.contains(ui.mouse) {
            self.scroll -= controls.scrolled * LINE_HEIGHT * 3.0;
        }

        let mut rows: Vec<(f32, String, String, Color)> = Vec::new();
        let mut list = |title: &str, before: Option<&dyn std::fmt::Debug>, after| {
            rows.push((0.0, title.to_owned(), String::new(), Color::hex(ACCENT)));
            let lines = describe(after);
            let marks = before.map(|before| changed(&describe(before), &lines));
            for (index, line) in lines.into_iter().enumerate() {
                let is_new = marks.as_ref().is_some_and(|marks| marks[index]);
                let color = Color::hex(if is_new { CHANGED } else { TEXT });
                rows.push((line.depth as f32 * 12.0 + 8.0, line.name, line.value, color));
            }
            rows.push((0.0, String::new(), String::new(), Color::hex(TEXT)));
        };
        if let Some(name) = &self.selected {
            let [before, after] =
                [&self.before, &self.after].map(|sim| I::things(sim.game()).into_iter());
            let same = |thing: &Thing<'_>| thing.name == *name;
            let (before, after) = (before.into_iter().find(same), after.into_iter().find(same));
            match after {
                Some(thing) => list(name, before.map(|thing| thing.state), thing.state),
                None => list(&format!("{name} IS NOT HERE NOW"), None, &()),
            }
        }
        list("EVERYTHING", Some(self.before.game()), self.after.game());

        let furthest = (rows.len() as f32 * LINE_HEIGHT - area.height).max(0.0);
        self.scroll = self.scroll.clamp(0.0, furthest).round();
        let first = (self.scroll / LINE_HEIGHT) as usize;
        let mut rest = area;
        for (indent, name, value, color) in rows.into_iter().skip(first) {
            if rest.height < LINE_HEIGHT {
                break;
            }
            let mut row = rest.cut_top(LINE_HEIGHT);
            row.cut_left(indent);
            let name_color = if value.is_empty() { color } else { Color::hex(DIM) };
            let width = if value.is_empty() { row.width } else { 130.0 - indent };
            ui.label(row.cut_left(width), name_color, &name);
            ui.label(row, color, &value);
        }
    }

    fn draw_timeline(&mut self, ui: &mut Ui, bar: Rect) {
        let last = self.history.last_tick().max(1) as f32;
        let place = |tick: u32| bar.left + bar.width * tick as f32 / last;
        ui.fill(bar, Color::hex(PANEL));
        let played = Rect { width: place(self.tick()) - bar.left, ..bar };
        ui.fill(played, Color::hex(ACCENT).opacity(0.18));
        for (tick, event) in &self.events {
            let mark = Rect { left: place(*tick) - 1.0, width: 2.0, ..bar.inset(6.0) };
            ui.fill(mark, event.color);
        }
        let cursor = Rect { left: place(self.tick()) - 1.0, width: 3.0, ..bar };
        ui.fill(cursor, Color::hex(TEXT));

        if ui.clicked && bar.contains(ui.mouse) {
            self.dragging_timeline = true;
            if self.mode == Mode::Live {
                self.freeze();
            }
            self.mode = Mode::Paused;
        }
        self.dragging_timeline &= ui.held;
        if self.dragging_timeline {
            let along = ((ui.mouse[0] - bar.left) / bar.width).clamp(0.0, 1.0);
            self.go_to((along * last).round() as u32);
        }
    }

    /// Names what happened at the current tick, or near the mouse on the
    /// timeline.
    fn draw_events(&self, ui: &mut Ui, mut row: Rect, bar: Rect) {
        let last = self.history.last_tick().max(1) as f32;
        let (from, to) = if bar.contains(ui.mouse) {
            let near = |x: f32| ((x - bar.left) / bar.width * last).max(0.0) as u32;
            (near(ui.mouse[0] - 4.0), near(ui.mouse[0] + 4.0))
        } else {
            (self.tick(), self.tick())
        };
        for (tick, event) in self.events.iter().filter(|(at, _)| (from..=to).contains(at)) {
            let text = format!("{tick} {}", event.text);
            let width = Canvas::text_width(crate::ui::TEXT_HEIGHT, &text);
            ui.label(row.cut_left(width + 16.0), event.color, &text);
        }
    }

    fn draw_buttons(&mut self, ui: &mut Ui, mut row: Rect) {
        if self.mode == Mode::Live {
            if ui.button(&mut row, "FREEZE [TAB]") {
                self.freeze();
            }
        } else {
            if ui.button(&mut row, "PLAY FROM HERE [TAB]") {
                self.take_over();
            }
            let label =
                if self.mode == Mode::Replaying { "PAUSE [SPACE]" } else { "REPLAY [SPACE]" };
            if ui.button(&mut row, label) {
                self.toggle_replay();
            }
            for (text, tick) in [
                ("< [LEFT]", self.tick().saturating_sub(1)),
                ("> [RIGHT]", self.tick().saturating_add(1)),
            ] {
                if ui.button(&mut row, text) {
                    self.mode = Mode::Paused;
                    self.go_to(tick);
                }
            }
            if ui.button(&mut row, "<< EVENT [UP]") {
                self.go_to_event(false);
            }
            if ui.button(&mut row, "EVENT >> [DOWN]") {
                self.go_to_event(true);
            }
        }
        if ui.button(&mut row, if self.slow { "SPEED 1/4" } else { "SPEED 1" }) {
            self.slow = !self.slow;
        }
        if ui.button(&mut row, "NEW GAME") {
            self.new_run();
        }
    }
}

impl<I: Inspect> Program for Inspector<I> {
    fn title(&self) -> String {
        format!("{} - inspector", I::View::TITLE)
    }

    fn frame(
        &mut self,
        controls: &mut Controls,
        screen: Screen,
        elapsed: Duration,
    ) -> Result<Vec<Layer>, String> {
        let mut ui = Ui::new(screen, controls);
        let mut area = ui.area();
        let header = area.cut_top(32.0);
        let mut bottom = area.cut_bottom(100.0).inset(8.0);
        let panel = area.cut_right((area.width * 0.4).min(330.0));
        let viewport = fit_viewport(ui.pixels(area), I::View::VIEW_HALF);
        controls.locate_mouse(viewport, I::View::VIEW_HALF);

        self.handle_keys(controls);
        if ui.clicked && self.mode != Mode::Live && area.contains(ui.mouse) {
            self.mode = Mode::Paused;
            self.select(controls.mouse);
        }
        let blend = self.catch_up(controls, elapsed);

        let bar = bottom.cut_top(30.0);
        self.draw_timeline(&mut ui, bar);
        self.draw_events(&mut ui, bottom.cut_top(22.0), bar);
        self.draw_buttons(&mut ui, bottom.cut_top(28.0));
        self.draw_header(&mut ui, header);
        self.draw_values(&mut ui, panel, controls);
        let game = Layer { viewport, canvas: self.draw_game(blend) };
        Ok(vec![ui.into_layer(), game])
    }

    fn closing(&mut self) {
        self.save();
    }
}

fn events_of<I: Inspect>(
    before: &Sim<GameOf<I>>,
    after: &Sim<GameOf<I>>,
) -> impl Iterator<Item = (u32, Event)> {
    let tick = after.tick();
    I::events(before.game(), after.game()).into_iter().map(move |event| (tick, event))
}

/// The first name that is not taken, so that no recording is overwritten.
fn unused_file<G: Game>() -> PathBuf {
    (1..)
        .map(|number| PathBuf::from(format!("runs/{}-inspector-{number}.replay", G::NAME)))
        .find(|path| !path.exists())
        .expect("there are always more numbers")
}

/// Marks a thing with the four corners of a square around it.
fn draw_corners(canvas: &mut Canvas, thing: &Thing<'_>) {
    let reach = thing.radius * 1.6 + 0.15;
    let (length, thickness) = (reach * 0.3, 0.05);
    for [x, y] in [[-1.0, -1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]] {
        let corner = [thing.position[0] + x * reach, thing.position[1] + y * reach];
        let color = Color::hex(CHANGED);
        canvas.rect([corner[0] - x * length, corner[1]], [length, thickness], color);
        canvas.rect([corner[0], corner[1] - y * length], [thickness, length], color);
    }
}
