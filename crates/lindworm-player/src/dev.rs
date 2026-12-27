//! What a development export shows whoever makes the game: how long the pictures and the rules
//! take, as the statistics of the editor do. F3 shows and hides it. An export for players is
//! built without any of this.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use lindworm_app::{Controls, FrameTimes, KeyCode, Layer, Screen};
use lindworm_draw::{Canvas, Color};
use lindworm_link::{DrawnLook, Scenery};
use lindworm_run::{Crash, step_and_watch};
use lindworm_world::{Pad, Project, Sim};
use web_time::Instant;

/// The text changes this often, because nobody could read it otherwise.
const NEW_TEXT_EVERY: Duration = Duration::from_millis(250);
/// How many frames and ticks an average is made of. Of the worst, there are twice as many, so
/// that a short one can still be read.
const AVERAGE_OF: usize = 60;
const WORST_OF: usize = 2 * AVERAGE_OF;
/// So many rules have a line of their own.
const SLOWEST: usize = 5;
/// From where on a time is yellow, and from where on it is red, in milliseconds. A tick lasts
/// 16.7.
const RULES: [f32; 2] = [8.0, 16.7];
const DRAWING: [f32; 2] = [4.0, 8.0];
const FRAME: [f32; 2] = [18.0, 33.4];

const PLAIN: Color = Color::hex(0xE8ECF5);
const SOME: Color = Color::hex(0xF2C14E);
const MUCH: Color = Color::hex(0xF27C7C);

#[derive(Default)]
pub(crate) struct Dev {
    is_shown: bool,
    ticks: VecDeque<Measured>,
    frames: VecDeque<FrameTimes>,
    lines: Vec<(String, Color)>,
    written: Option<Instant>,
}

/// What one tick took, and each rule of it.
struct Measured {
    whole: Duration,
    rules: Vec<(&'static str, Duration)>,
}

impl Dev {
    /// Does one tick of the rules, and measures it.
    pub(crate) fn step<W: Project>(&mut self, sim: &mut Sim<W>, pads: &[Pad]) -> Result<(), Crash> {
        let mut rules = Vec::new();
        let mut running: Option<(&'static str, Instant)> = None;
        let began = Instant::now();
        let result = step_and_watch(sim, pads, &mut |next| {
            let now = Instant::now();
            if let Some((name, since)) = running.take() {
                rules.push((name, now - since));
            }
            running = next.map(|name| (name, now));
        });
        push(&mut self.ticks, Measured { whole: began.elapsed(), rules });
        result
    }

    /// Call it in every frame. Draws over the whole window, if it is shown.
    pub(crate) fn frame<W: Project>(
        &mut self,
        controls: &mut Controls,
        screen: Screen,
        layers: &mut Vec<Layer>,
        (views, sim): (&[Scenery], &Sim<W>),
    ) {
        push(&mut self.frames, controls.times);
        if controls.pressed(KeyCode::F3) {
            self.is_shown = !self.is_shown;
            self.written = None;
        }
        // The graphics card only says what it takes if somebody asks.
        controls.wants_times = self.is_shown;
        if !self.is_shown {
            return;
        }
        if self.written.is_none_or(|written| written.elapsed() > NEW_TEXT_EVERY) {
            self.written = Some(Instant::now());
            let objects = sim.game().blocks().objects.iter().count();
            self.lines = self.write(views, objects);
        }
        layers.push(panel(&self.lines, screen.size));
    }

    fn write(&self, views: &[Scenery], objects: usize) -> Vec<(String, Color)> {
        let mut lines = Vec::new();
        let frames = self.frames.iter().map(|frame| frame.frame);
        if let Some([average, worst]) = average_and_worst(frames) {
            let rate = 1000.0 / average.max(0.001);
            let name = format!("Frame ({rate:.0} FPS)");
            lines.push(timed(&name, [average, worst], FRAME));
        }
        if let Some(times) = average_and_worst(self.ticks.iter().map(|tick| tick.whole)) {
            lines.push(timed("Rules", times, RULES));
        }
        if let Some(times) = average_and_worst(self.frames.iter().map(|frame| frame.drawing)) {
            lines.push(timed("Drawing", times, DRAWING));
        }
        let graphics = self.frames.iter().filter_map(|frame| frame.graphics);
        if let Some(times) = average_and_worst(graphics.collect::<Vec<_>>().into_iter()) {
            lines.push(timed("Graphics card", times, DRAWING));
        }
        lines.push(("Slowest rules".to_owned(), PLAIN));
        for (name, times) in self.slowest() {
            lines.push(timed(&format!("  {name}"), times, RULES));
        }
        let drawn = || views.iter().flat_map(|view| &view.items);
        let particles = drawn().map(|item| match &item.look {
            DrawnLook::Particles(swarm) => swarm.dots.len(),
            _ => 0,
        });
        lines.push((format!("Objects {objects}"), PLAIN));
        lines.push((format!("Drawn {}", drawn().count()), PLAIN));
        lines.push((format!("Particles {}", particles.sum::<usize>()), PLAIN));
        lines
    }

    /// The rules that take the most time, with their average and worst, the slowest first.
    fn slowest(&self) -> Vec<(&'static str, [f32; 2])> {
        let mut rules: BTreeMap<&'static str, (Duration, Duration)> = BTreeMap::new();
        for (age, tick) in self.ticks.iter().rev().enumerate() {
            for (name, time) in &tick.rules {
                let (sum, worst) = rules.entry(name).or_default();
                if age < AVERAGE_OF {
                    *sum += *time;
                }
                *worst = (*worst).max(*time);
            }
        }
        let ticks = self.ticks.len().clamp(1, AVERAGE_OF) as f32;
        let mut slowest: Vec<(&'static str, [f32; 2])> = rules
            .into_iter()
            .map(|(name, (sum, worst))| (name, [millis(sum) / ticks, millis(worst)]))
            .collect();
        slowest.sort_by(|one, other| other.1[0].total_cmp(&one.1[0]));
        slowest.truncate(SLOWEST);
        slowest
    }
}

/// A dark box at the top left with the lines in it, in pixels of the window.
fn panel(lines: &[(String, Color)], [width, height]: [f32; 2]) -> Layer {
    let letter = (height / 60.0).max(12.0).round();
    let step = letter * 1.6;
    let mut canvas = Canvas::new([width / 2.0, height / 2.0]);
    canvas.background = canvas.background.opacity(0.0);
    let widest = lines.iter().map(|(text, _)| Canvas::text_width(letter, text));
    let box_width = widest.fold(0.0, f32::max) + letter * 2.0;
    let box_height = lines.len() as f32 * step + letter;
    let [left, top] = [letter - width / 2.0, height / 2.0 - letter];
    let half = [box_width / 2.0, box_height / 2.0];
    canvas.rect([left + half[0], top - half[1]], half, Color::hex(0x14161B).opacity(0.85));
    for ((text, color), row) in lines.iter().zip(0..) {
        let middle = left + letter + Canvas::text_width(letter, text) / 2.0;
        canvas.text([middle, top - letter - row as f32 * step], letter, *color, text);
    }
    Layer { viewport: [0.0, 0.0, width, height], canvas }
}

fn timed(name: &str, [average, worst]: [f32; 2], [some, much]: [f32; 2]) -> (String, Color) {
    let color = match worst {
        _ if worst > much => MUCH,
        _ if worst > some => SOME,
        _ => PLAIN,
    };
    (format!("{name}  {average:.2} ms  worst {worst:.2}"), color)
}

fn push<T>(list: &mut VecDeque<T>, item: T) {
    list.push_back(item);
    if list.len() > WORST_OF {
        list.pop_front();
    }
}

/// Of the last ones, in milliseconds.
fn average_and_worst(times: impl DoubleEndedIterator<Item = Duration> + Clone) -> Option<[f32; 2]> {
    let last = times.clone().rev().take(AVERAGE_OF);
    let count = last.clone().count();
    let worst = times.rev().take(WORST_OF).max()?;
    Some([millis(last.sum::<Duration>()) / count.max(1) as f32, millis(worst)])
}

fn millis(time: Duration) -> f32 {
    time.as_secs_f32() * 1000.0
}
