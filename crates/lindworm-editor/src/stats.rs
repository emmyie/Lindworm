//! The statistics over the game while it is played.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use lindworm_app::FrameTimes;
use lindworm_link::{DrawnLook, Moment, Work};
use lindworm_world::TICKS_PER_SECOND;

use crate::run::Run;

/// The text changes this often, because nobody could read it otherwise.
const NEW_TEXT_EVERY: Duration = Duration::from_millis(250);
/// How many frames and ticks an average is made of. Of the worst, there are twice as many, so
/// that a short one can still be read.
const AVERAGE_OF: usize = 60;
const WORST_OF: usize = 2 * AVERAGE_OF;
/// How many frames the graph shows.
pub const GRAPH: usize = 240;
/// For how long ticks that came late are told.
const TROUBLE_FOR: Duration = Duration::from_secs(10);
/// So many rules have a line of their own.
const SLOWEST: usize = 5;

/// From where on a time is yellow, and from where on it is red, in milliseconds. A tick of the
/// rules lasts 16.7.
pub const RULES: [f32; 2] = [8.0, 1000.0 / TICKS_PER_SECOND as f32];
const PICTURE: [f32; 2] = [4.0, 8.0];
/// Leaves room for a screen that is not quite even.
const FRAME: [f32; 2] = [18.0, 33.4];
/// So many ticks late, which are a tenth of a second.
const MANY_LATE: u32 = 6;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Level {
    #[default]
    Off,
    Small,
    Full,
}

impl Level {
    pub fn next(self) -> Level {
        match self {
            Level::Off => Level::Small,
            Level::Small => Level::Full,
            Level::Full => Level::Off,
        }
    }

    /// As it is remembered.
    pub fn name(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Small => "small",
            Level::Full => "full",
        }
    }

    pub fn named(name: &str) -> Option<Level> {
        [Level::Off, Level::Small, Level::Full].into_iter().find(|level| level.name() == name)
    }
}

/// How much a number has to worry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Worry {
    None,
    Some,
    Much,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Line {
    /// Above the lines that belong together.
    Heading(&'static str),
    /// The times of the last frames.
    Graph,
    Value {
        name: String,
        /// What stands in front of the times.
        text: String,
        /// The average and the worst.
        times: Option<[(String, Worry); 2]>,
        worry: Worry,
    },
}

#[derive(Default)]
pub struct Stats {
    pub level: Level,
    frames: VecDeque<Frame>,
    works: VecDeque<Work>,
    trouble: VecDeque<(Instant, Trouble)>,
    /// The number of the run in the last frame, and whether it went on.
    about: (u32, bool),
    lines: Vec<Line>,
    written: Option<Instant>,
}

/// What a frame of the editor took.
#[derive(Clone, Copy, Default)]
struct Frame {
    times: FrameTimes,
    /// How long it waited for the game, which is no work of the editor.
    waited: Duration,
}

/// What did not come in time.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Trouble {
    /// Ticks that had to wait because the one before was not done yet.
    pub late: u32,
    /// Time that the game does not catch up on.
    pub skipped: Duration,
}

impl Stats {
    /// Call it in every frame before the run is updated, with the times of the last one.
    pub fn note(&mut self, times: FrameTimes, run: &mut Run) {
        let news = run.take_news();
        if self.level == Level::Off {
            *self = Stats::default();
            return;
        }
        let had = std::mem::replace(&mut self.about, (run.number(), run.is_moving()));
        if self.about != had && run.is_moving() {
            self.works.clear();
            self.trouble.clear();
        }
        push(&mut self.frames, Frame { times, waited: news.waited }, GRAPH);
        for work in news.works {
            push(&mut self.works, work, WORST_OF);
        }
        let now = Instant::now();
        if news.trouble != Trouble::default() {
            self.trouble.push_back((now, news.trouble));
        }
        while self.trouble.front().is_some_and(|(at, _)| now - *at > TROUBLE_FOR) {
            self.trouble.pop_front();
        }
        if self.written.is_none_or(|written| now - written > NEW_TEXT_EVERY) {
            self.written = Some(now);
            self.lines = self.write(run);
        }
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// How long the last frames were in milliseconds, the oldest one first.
    pub fn graph(&self) -> impl Iterator<Item = (f32, Worry)> {
        let limits = self.frame_limits();
        self.frames.iter().map(move |frame| {
            let time = millis(frame.times.frame);
            (time, worry(time, limits))
        })
    }

    /// A screen that shows fewer pictures is no reason to worry.
    pub fn frame_limits(&self) -> [f32; 2] {
        let refresh = self.frames.back().and_then(|frame| frame.times.refresh);
        let step = millis(refresh.unwrap_or_default());
        [FRAME[0].max(1.1 * step), FRAME[1].max(2.1 * step)]
    }

    fn write(&self, run: &Run) -> Vec<Line> {
        let mut lines = Vec::new();
        let frames = || self.frames.iter().map(|frame| frame.times.frame);
        if let Some([average, worst]) = average_and_worst(frames()) {
            let text = format!("{:.0} FPS", 1000.0 / average.max(0.001));
            lines.push(Line::timed("Frame", text, [average, worst], self.frame_limits()));
        }
        let recent = AVERAGE_OF as u32;
        if let Some((average, ..)) = run.speed().total_of_last(recent)
            && let Some((.., worst)) = run.speed().total_of_last(2 * recent)
        {
            lines.push(Line::timed("Rules", String::new(), [average, worst], RULES));
        }
        lines.extend(self.about_trouble());
        lines.push(Line::Graph);
        if self.level == Level::Full {
            self.write_rules(run, &mut lines);
            self.write_work(&mut lines);
            self.write_editor(&mut lines);
            if let Some(moment) = run.moment() {
                write_counts(moment, &mut lines);
            }
        }
        lines
    }

    fn about_trouble(&self) -> Option<Line> {
        let late: u32 = self.trouble.iter().map(|(_, trouble)| trouble.late).sum();
        let skipped: Duration = self.trouble.iter().map(|(_, trouble)| trouble.skipped).sum();
        let lost = millis(skipped);
        let ticks = (late > 0).then(|| format!("{late} late"));
        let time = (lost > 0.0).then(|| format!("{lost:.0} ms lost"));
        let text = ticks.into_iter().chain(time).collect::<Vec<_>>().join(", ");
        if text.is_empty() {
            return None;
        }
        let is_much = late > MANY_LATE || lost > MANY_LATE as f32 * RULES[1];
        let worry = if is_much { Worry::Much } else { Worry::Some };
        Some(Line::Value { name: "Too slow".to_owned(), text, times: None, worry })
    }

    fn write_rules(&self, run: &Run, lines: &mut Vec<Line>) {
        let rules = run.speed().of_last(WORST_OF as u32);
        if rules.is_empty() {
            return;
        }
        lines.push(Line::Heading("Slowest rules"));
        for rule in rules.iter().take(SLOWEST) {
            let times = [rule.average, rule.worst];
            lines.push(Line::timed(&rule.name, String::new(), times, RULES));
        }
    }

    fn write_work(&self, lines: &mut Vec<Line>) {
        let Some(last) = self.works.back() else { return };
        lines.push(Line::Heading("Around the rules"));
        let kept = bytes(last.kept);
        for (name, text, of, limits) in [
            ("Make the picture", String::new(), (|work| work.picture) as fn(&Work) -> u32, PICTURE),
            ("Send it", bytes(last.bytes), |work| work.sending, PICTURE),
            ("Keep it for later", kept, |work| work.keeping, RULES),
        ] {
            let times = self.works.iter().map(|work| Duration::from_nanos(of(work).into()));
            if let Some(times) = average_and_worst(times) {
                lines.push(Line::timed(name, text, times, limits));
            }
        }
    }

    fn write_editor(&self, lines: &mut Vec<Line>) {
        lines.push(Line::Heading("Editor"));
        let work = |frame: &Frame| Some(frame.times.program.saturating_sub(frame.waited));
        for (name, of) in [
            ("Panels", work as fn(&Frame) -> Option<Duration>),
            ("Drawing", |frame| Some(frame.times.drawing)),
            ("Graphics card", |frame| frame.times.graphics),
        ] {
            lines.push(match average_and_worst(self.frames.iter().filter_map(of)) {
                Some(times) => Line::timed(name, String::new(), times, RULES),
                None => Line::plain(name, "\u{2013}"),
            });
        }
    }
}

fn write_counts(moment: &Moment, lines: &mut Vec<Line>) {
    // What two players see is drawn twice.
    let drawn = || moment.views.iter().flat_map(|view| &view.items);
    let particles = drawn().map(|item| match &item.look {
        DrawnLook::Particles(swarm) => swarm.dots.len(),
        _ => 0,
    });
    lines.push(Line::Heading("In this tick"));
    for (name, count) in [
        ("Objects", moment.objects.len()),
        ("Drawn", drawn().count()),
        ("Particles", particles.sum()),
        ("Sounds", moment.sounds.played.len() + moment.sounds.going.len()),
    ] {
        lines.push(Line::plain(name, count));
    }
    if !moment.values.is_empty() {
        lines.push(Line::Heading("From your rules"));
        lines.extend(moment.values.iter().map(|(name, value)| Line::plain(name, value)));
    }
}

impl Line {
    fn timed(name: &str, text: String, times: [f32; 2], limits: [f32; 2]) -> Line {
        let times = times.map(|time| (time_text(time), worry(time, limits)));
        Line::Value { name: name.to_owned(), text, times: Some(times), worry: Worry::None }
    }

    fn plain(name: &str, value: impl ToString) -> Line {
        let (name, text) = (name.to_owned(), value.to_string());
        Line::Value { name, text, times: None, worry: Worry::None }
    }
}

fn push<T>(list: &mut VecDeque<T>, item: T, most: usize) {
    list.push_back(item);
    if list.len() > most {
        list.pop_front();
    }
}

/// Of the last ones, in milliseconds.
fn average_and_worst(times: impl DoubleEndedIterator<Item = Duration> + Clone) -> Option<[f32; 2]> {
    let last = times.clone().rev().take(AVERAGE_OF);
    let count = last.clone().count();
    let worst = times.rev().take(WORST_OF).max()?;
    Some([millis(last.sum::<Duration>()) / count as f32, millis(worst)])
}

fn millis(time: Duration) -> f32 {
    time.as_secs_f32() * 1000.0
}

/// In milliseconds, with as many digits as say something.
pub fn time_text(time: f32) -> String {
    if time < 1.0 { format!("{time:.2}") } else { format!("{time:.1}") }
}

pub fn worry(time: f32, [some, much]: [f32; 2]) -> Worry {
    match time {
        _ if time > much => Worry::Much,
        _ if time > some => Worry::Some,
        _ => Worry::None,
    }
}

fn bytes(count: u64) -> String {
    match count {
        0..1000 => format!("{count} B"),
        1000..1_000_000 => format!("{:.0} kB", count as f32 / 1e3),
        _ => format!("{:.0} MB", count as f32 / 1e6),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const FRAME_TIME: Duration = Duration::from_millis(10);

    fn frame(frame: Duration) -> FrameTimes {
        FrameTimes { frame, program: frame / 2, ..FrameTimes::default() }
    }

    #[test]
    fn a_short_stop_shows_in_the_worst_and_not_in_the_average() {
        let mut run = Run::new(Path::new("."));
        let mut stats = Stats { level: Level::Small, ..Stats::default() };
        stats.note(frame(Duration::from_millis(100)), &mut run);
        for _ in 0..80 {
            stats.note(frame(FRAME_TIME), &mut run);
        }
        let expected = |worst: &str, worry| Line::Value {
            name: "Frame".to_owned(),
            text: "100 FPS".to_owned(),
            times: Some([("10.0".to_owned(), Worry::None), (worst.to_owned(), worry)]),
            worry: Worry::None,
        };
        assert_eq!(stats.write(&run)[0], expected("100.0", Worry::Much));
        (0..40).for_each(|_| stats.note(frame(FRAME_TIME), &mut run));
        assert_eq!(stats.write(&run)[0], expected("10.0", Worry::None));
        assert_eq!(stats.graph().map(|(time, _)| time).fold(0.0, f32::max), 100.0);
    }

    #[test]
    fn trouble_is_added_up_and_told() {
        let trouble = |late, skipped| Trouble { late, skipped: Duration::from_millis(skipped) };
        let told = |all: &[Trouble]| {
            let trouble = all.iter().map(|trouble| (Instant::now(), *trouble)).collect();
            match (Stats { trouble, ..Stats::default() }).about_trouble() {
                Some(Line::Value { text, worry, .. }) => Some((text, worry)),
                _ => None,
            }
        };
        assert_eq!(told(&[]), None);
        assert_eq!(told(&[trouble(1, 0), trouble(2, 0)]), Some(("3 late".into(), Worry::Some)));
        assert_eq!(told(&[trouble(0, 250)]), Some(("250 ms lost".into(), Worry::Much)));
        let both = [trouble(4, 20), trouble(3, 0)];
        assert_eq!(told(&both), Some(("7 late, 20 ms lost".into(), Worry::Much)));
    }

    #[test]
    fn nothing_is_kept_while_nobody_looks() {
        let mut run = Run::new(Path::new("."));
        let mut stats = Stats { level: Level::Full, ..Stats::default() };
        stats.note(frame(FRAME_TIME), &mut run);
        assert!(!stats.lines().is_empty());
        stats.level = Level::Off;
        stats.note(frame(FRAME_TIME), &mut run);
        assert_eq!((stats.lines(), stats.graph().count()), (&[][..], 0));
    }

    #[test]
    fn a_slow_screen_is_no_reason_to_worry() {
        let mut run = Run::new(Path::new("."));
        let mut worst = |refresh| {
            let mut stats = Stats { level: Level::Small, ..Stats::default() };
            let time = Duration::from_millis(33);
            stats.note(FrameTimes { refresh, ..frame(time) }, &mut run);
            stats.graph().next().unwrap().1
        };
        assert_eq!(worst(None), Worry::Some);
        assert_eq!(worst(Some(Duration::from_millis(33))), Worry::None);
    }

    #[test]
    fn levels_are_remembered_by_their_names() {
        let mut level = Level::Off;
        for _ in 0..3 {
            assert_eq!(Level::named(level.name()), Some(level));
            level = level.next();
        }
        assert_eq!((level, Level::named("all")), (Level::Off, None));
    }
}
