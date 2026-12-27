//! What a development export shows whoever makes the game: how long the pictures and the rules
//! take, as the statistics of the editor do. F3 shows and hides it. An export for players is
//! built without any of this.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use lindworm_app::{Controls, FrameTimes, KeyCode, Layer, Screen};
use lindworm_draw::{Canvas, Color};
use lindworm_link::{Drawn, DrawnLook, Scenery, Words};
use lindworm_run::{Crash, step_and_watch};
use lindworm_world::{Pad, Project, Sim};
use web_time::Instant;

use crate::Media;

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
    /// How long each frame stood still until the thread of the rules was done.
    waits: VecDeque<Duration>,
    lines: Vec<(String, Color)>,
    written: Option<Instant>,
}

/// What one tick took, each rule of it, and the picture that was made after it.
pub(crate) struct Measured {
    whole: Duration,
    rules: Vec<(&'static str, Duration)>,
    picture: Duration,
    objects: usize,
}

impl Measured {
    /// Does one tick of the rules, and measures it.
    pub(crate) fn step<W: Project>(
        sim: &mut Sim<W>,
        pads: &[Pad],
    ) -> (Result<(), Crash>, Measured) {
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
        let whole = began.elapsed();
        let objects = sim.game().blocks().objects.iter().count();
        (result, Measured { whole, rules, picture: Duration::ZERO, objects })
    }

    /// Says how long it took to make the picture of the tick.
    pub(crate) fn pictured(&mut self, took: Duration) {
        self.picture = took;
    }
}

impl Dev {
    /// Keeps what a tick took.
    pub(crate) fn note(&mut self, measured: Measured) {
        push(&mut self.ticks, measured);
    }

    /// Call it in every frame. Draws over the whole window, if it is shown.
    pub(crate) fn frame(
        &mut self,
        controls: &mut Controls,
        screen: Screen,
        layers: &mut Vec<Layer>,
        (views, waited): (&[Scenery], Duration),
        media: Media,
    ) {
        let mut times = controls.times;
        // Standing still for a tick is not painting, and the tick has a time of its own.
        times.program = times.program.saturating_sub(waited);
        push(&mut self.frames, times);
        push(&mut self.waits, waited);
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
            self.lines = self.write(views);
        }
        layers.push(panel(&self.lines, screen.size, media));
    }

    fn write(&self, views: &[Scenery]) -> Vec<(String, Color)> {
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
        if let Some(times) = average_and_worst(self.ticks.iter().map(|tick| tick.picture)) {
            lines.push(timed("Picture", times, RULES));
        }
        // What the thread of the window does before the graphics card gets the frame.
        if let Some(times) = average_and_worst(self.frames.iter().map(|frame| frame.program)) {
            lines.push(timed("Painting", times, DRAWING));
        }
        if let Some(times) = average_and_worst(self.frames.iter().map(|frame| frame.drawing)) {
            lines.push(timed("Drawing", times, DRAWING));
        }
        let graphics = self.frames.iter().filter_map(|frame| frame.graphics);
        if let Some(times) = average_and_worst(graphics.collect::<Vec<_>>().into_iter()) {
            lines.push(timed("Graphics card", times, DRAWING));
        }
        if let Some(times) = average_and_worst(self.waits.iter().copied()) {
            lines.push(timed("Waiting for rules", times, RULES));
        }
        // Time to spare, so it is no cause for concern.
        if let Some(times) = average_and_worst(self.frames.iter().map(|frame| frame.waiting)) {
            lines.push(timed("Waiting for screen", times, FRAME));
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
        let objects = self.ticks.back().map_or(0, |tick| tick.objects);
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
fn panel(lines: &[(String, Color)], [width, height]: [f32; 2], media: Media) -> Layer {
    let letter = (height / 75.0).max(10.0).round();
    let step = letter * 2.0;
    let [left, top] = [letter - width / 2.0, height / 2.0 - letter];
    let rows = lines.iter().zip(0..).map(|((text, color), row)| {
        let at = [left + letter, top - letter - row as f32 * step];
        written(text, *color, at, letter)
    });
    let mut scenery = Scenery { items: rows.collect(), ..Scenery::default() };
    media.fonts.measure(&mut scenery, media.pictures);
    let widths = scenery.items.iter().filter_map(|item| match &item.look {
        DrawnLook::Text(words) => words.area.map(|[_, half]| half[0] * 2.0),
        _ => None,
    });
    let box_width = widths.fold(0.0, f32::max) + letter * 2.0;
    let box_height = lines.len() as f32 * step + letter;
    let mut canvas = Canvas::new([width / 2.0, height / 2.0]);
    canvas.background = canvas.background.opacity(0.0);
    let half = [box_width / 2.0, box_height / 2.0];
    canvas.rect([left + half[0], top - half[1]], half, Color::hex(0x14161B).opacity(0.85));
    for item in &scenery.items {
        if let DrawnLook::Text(words) = &item.look {
            media.fonts.paint(&mut canvas, item, words, media.pictures);
        }
    }
    Layer { viewport: [0.0, 0.0, width, height], canvas }
}

/// A line of the smooth font, with its left end and the middle of its letters at a place.
fn written(text: &str, color: Color, center: [f32; 2], letter: f32) -> Drawn {
    let words = Words {
        text: text.to_owned(),
        font: "smooth".to_owned(),
        anchor: [-1.0, 0.0],
        ..Words::default()
    };
    Drawn {
        object: 0,
        center,
        angle: 0.0,
        half: [0.0, letter / 2.0],
        color: color.0,
        glow: 0.0,
        look: DrawnLook::Text(words),
        area: None,
        repeat: [0.0; 2],
        stays: false,
    }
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
