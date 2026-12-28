//! What happens to a group of sounds on its way out: a low pass, an echo and a hall.
//!
//! The hall is Freeverb, which its author put into the public domain: eight delays with
//! a low pass in each, side by side, and four behind them that blur what comes out.

use std::f32::consts::PI;

use crate::RATE;
use crate::clip::Frame;

/// What happens to the sounds of a bus.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Effects {
    /// Muffled, from 0 to 1.
    pub dull: f32,
    /// How much of a room is heard around it, from 0 to 1.
    pub hall: f32,
    /// How large that room is, from 0 to 1: how long it rings on.
    pub hall_size: f32,
    /// How loud the sound comes back, from 0 to 1.
    pub echo: f32,
    /// How many seconds it takes until it comes back.
    pub echo_after: f32,
}

impl Default for Effects {
    fn default() -> Effects {
        Effects { dull: 0.0, hall: 0.0, hall_size: 0.5, echo: 0.0, echo_after: 0.3 }
    }
}

impl Effects {
    /// Whether it changes nothing.
    pub fn is_plain(&self) -> bool {
        self.dull <= 0.0 && self.hall <= 0.0 && self.echo <= 0.0
    }

    /// Numbers that can be worked with, whatever was asked for.
    fn checked(self) -> Effects {
        let part = |value: f32| if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
        let [shortest, longest] = ECHO_AFTER;
        let echo_after = self.echo_after.clamp(shortest, longest);
        Effects {
            dull: part(self.dull),
            hall: part(self.hall),
            hall_size: part(self.hall_size),
            echo: part(self.echo),
            echo_after: if echo_after.is_nan() { shortest } else { echo_after },
        }
    }
}

/// The shortest and the longest time until an echo comes back, in seconds.
const ECHO_AFTER: [f32; 2] = [0.02, 2.0];
/// How many frames go by before the filters are set again.
const STEP: usize = 32;
/// How many seconds a change of each effect takes. A room does not change as fast as a
/// wall that comes between.
const DULL_TAKES: f32 = 0.2;
const ROOM_TAKES: f32 = 0.5;
/// How high the highest tone is that gets through, with no dullness and with all of it.
const OPEN: f32 = 20_000.0;
const SHUT: f32 = 400.0;
/// Every time that an echo comes back, it is this much of the last time.
const AGAIN: f32 = 0.45;
/// How much of the echo is heard at its strongest.
const ECHO_LOUD: f32 = 0.7;
/// What is quieter than this cannot be heard.
const SILENT: f32 = 0.000_05;
/// After this many frames without anything to hear, there is nothing left in any delay.
const QUIET_FOR: usize = 3 * RATE as usize;

/// The lengths of the delays of the hall, in frames. The right side has a little longer
/// ones, which makes the room sound wide.
const COMBS: [usize; 8] = [1215, 1293, 1390, 1476, 1548, 1623, 1695, 1760];
const PASSES: [usize; 4] = [605, 480, 371, 245];
const WIDER: usize = 25;
const HALL_IN: f32 = 0.015;
const HALL_OUT: f32 = 3.0;

/// The effects of one bus, and all that still rings in them.
pub struct Bus {
    wanted: Effects,
    now: Effects,
    low_pass: LowPass,
    echo: Echo,
    hall: Box<Hall>,
    /// How many frames in a row nothing could be heard.
    quiet: usize,
}

impl Bus {
    /// A bus that changes nothing yet, and moves to `wanted`.
    pub fn new(wanted: Effects) -> Bus {
        let wanted = wanted.checked();
        let now = Effects { dull: 0.0, hall: 0.0, echo: 0.0, ..wanted };
        Bus {
            wanted,
            now,
            low_pass: LowPass::default(),
            echo: Echo::new(now.echo_after),
            hall: Box::default(),
            quiet: 0,
        }
    }

    pub fn want(&mut self, wanted: Effects) {
        let wanted = wanted.checked();
        // Without an effect, its settings mean nothing: what still rings stays as it is.
        let keep = |amount: f32, new: f32, old: f32| if amount > 0.0 { new } else { old };
        self.wanted = Effects {
            hall_size: keep(wanted.hall, wanted.hall_size, self.wanted.hall_size),
            echo_after: keep(wanted.echo, wanted.echo_after, self.wanted.echo_after),
            ..wanted
        };
    }

    /// Whether it changes nothing anymore, and nothing rings in it.
    pub fn is_done(&self) -> bool {
        self.wanted.is_plain() && self.now.is_plain() && self.quiet >= QUIET_FOR
    }

    pub fn process(&mut self, frames: &mut [Frame]) {
        for part in frames.chunks_mut(STEP) {
            self.step(part.len());
            for frame in part {
                let heard = self.frame(*frame);
                let is_quiet = frame.iter().chain(&heard).all(|sample| sample.abs() < SILENT);
                self.quiet = if is_quiet { self.quiet.saturating_add(1) } else { 0 };
                *frame = heard;
            }
        }
    }

    /// Moves a little towards what is wanted.
    fn step(&mut self, frames: usize) {
        let towards = |now: f32, wanted: f32, takes: f32| {
            let most = frames as f32 / (takes * RATE as f32);
            now + (wanted - now).clamp(-most, most)
        };
        self.now.dull = towards(self.now.dull, self.wanted.dull, DULL_TAKES);
        self.now.hall = towards(self.now.hall, self.wanted.hall, ROOM_TAKES);
        self.now.hall_size = towards(self.now.hall_size, self.wanted.hall_size, ROOM_TAKES);
        self.now.echo = towards(self.now.echo, self.wanted.echo, ROOM_TAKES);
        self.now.echo_after = self.wanted.echo_after;
        self.low_pass.set(self.now.dull);
    }

    fn frame(&mut self, input: Frame) -> Frame {
        let echo = self.echo.add(input, self.now.echo_after);
        let hall = self.hall.add(input, self.now.hall_size);
        let mixed: Frame = std::array::from_fn(|side| {
            input[side] + echo[side] * self.now.echo * ECHO_LOUD + hall[side] * self.now.hall
        });
        let dull = self.low_pass.add(mixed);
        // All of the filter from a little dullness on, so that it comes in without a step.
        let through = (self.now.dull * 8.0).min(1.0);
        std::array::from_fn(|side| mixed[side] + (dull[side] - mixed[side]) * through)
    }
}

/// Numbers next to zero take very long to work with, and nobody hears them.
fn flush(value: f32) -> f32 {
    if value.abs() < 1e-15 { 0.0 } else { value }
}

/// The low pass of the audio cookbook of Robert Bristow-Johnson, with a flat top.
#[derive(Default)]
struct LowPass {
    /// How much of the last three inputs, and of the last two outputs.
    of_in: [f32; 3],
    of_out: [f32; 2],
    inputs: [Frame; 2],
    outputs: [Frame; 2],
}

impl LowPass {
    fn set(&mut self, dull: f32) {
        let highest = OPEN * (SHUT / OPEN).powf(dull);
        let angle = 2.0 * PI * highest / RATE as f32;
        let (sine, cosine) = angle.sin_cos();
        let alpha = sine / std::f32::consts::SQRT_2;
        let scale = 1.0 / (1.0 + alpha);
        let side = (1.0 - cosine) / 2.0;
        self.of_in = [side * scale, (1.0 - cosine) * scale, side * scale];
        self.of_out = [-2.0 * cosine * scale, (1.0 - alpha) * scale];
    }

    fn add(&mut self, input: Frame) -> Frame {
        let output: Frame = std::array::from_fn(|side| {
            let from_in = self.of_in[0] * input[side]
                + self.of_in[1] * self.inputs[0][side]
                + self.of_in[2] * self.inputs[1][side];
            let from_out =
                self.of_out[0] * self.outputs[0][side] + self.of_out[1] * self.outputs[1][side];
            flush(from_in - from_out)
        });
        self.inputs = [input, self.inputs[0]];
        self.outputs = [output, self.outputs[0]];
        output
    }
}

/// A delay that feeds itself, a little duller every time.
struct Echo {
    line: Vec<Frame>,
    next: usize,
    /// How many frames back it is read, and where it is on its way to.
    back: usize,
    next_back: usize,
    /// From 0 to 1, how far it is on that way.
    moved: f32,
    dulled: Frame,
}

/// How many seconds it takes to go from one time of an echo to another.
const MOVE_TAKES: f32 = 0.1;

impl Echo {
    fn new(after: f32) -> Echo {
        let longest = (ECHO_AFTER[1] * RATE as f32) as usize;
        let back = frames_in(after);
        Echo {
            line: vec![Frame::default(); longest + 1],
            next: 0,
            back,
            next_back: back,
            moved: 0.0,
            dulled: Frame::default(),
        }
    }

    /// Takes the next frame, and gives what comes back now.
    fn add(&mut self, input: Frame, after: f32) -> Frame {
        let wanted = frames_in(after);
        if self.back == self.next_back && wanted != self.back {
            self.next_back = wanted;
            self.moved = 0.0;
        }
        let long = self.line.len();
        let at = |back: usize| self.line[(self.next + long - back) % long];
        let (old, new) = (at(self.back), at(self.next_back));
        // Jumping from one place to another would click.
        let heard: Frame =
            std::array::from_fn(|side| old[side] + (new[side] - old[side]) * self.moved);
        if self.back != self.next_back {
            self.moved += 1.0 / (MOVE_TAKES * RATE as f32);
            if self.moved >= 1.0 {
                (self.back, self.moved) = (self.next_back, 0.0);
            }
        }
        self.dulled = std::array::from_fn(|side| {
            flush(self.dulled[side] + (heard[side] - self.dulled[side]) * 0.35)
        });
        self.line[self.next] = std::array::from_fn(|side| input[side] + self.dulled[side] * AGAIN);
        self.next = (self.next + 1) % long;
        heard
    }
}

fn frames_in(seconds: f32) -> usize {
    ((seconds * RATE as f32) as usize).max(1)
}

/// A room, for both sides.
pub struct Hall {
    sides: [Side; 2],
}

impl Default for Hall {
    fn default() -> Hall {
        Hall { sides: [Side::new(0), Side::new(WIDER)] }
    }
}

impl Hall {
    /// What the room gives back for one frame.
    fn add(&mut self, input: Frame, size: f32) -> Frame {
        let into = (input[0] + input[1]) * HALL_IN;
        let back = size * 0.28 + 0.7;
        std::array::from_fn(|side| self.sides[side].add(into, back) * HALL_OUT)
    }

    /// What a room of this size answers to a single click, for both sides. A browser
    /// makes its hall out of that, so that it sounds the same there.
    pub fn answer(size: f32, seconds: f32) -> [Vec<f32>; 2] {
        let mut hall = Hall::default();
        let frames = frames_in(seconds);
        let mut answer = [Vec::with_capacity(frames), Vec::with_capacity(frames)];
        for number in 0..frames {
            let click = if number == 0 { [1.0, 1.0] } else { [0.0; 2] };
            let heard = hall.add(click, size.clamp(0.0, 1.0));
            answer[0].push(heard[0]);
            answer[1].push(heard[1]);
        }
        answer
    }
}

/// The delays of one side of the hall.
struct Side {
    combs: [Comb; 8],
    passes: [Delay; 4],
}

impl Side {
    fn new(wider: usize) -> Side {
        Side {
            combs: COMBS.map(|long| Comb { delay: Delay::new(long + wider), dulled: 0.0 }),
            passes: PASSES.map(|long| Delay::new(long + wider)),
        }
    }

    fn add(&mut self, input: f32, back: f32) -> f32 {
        let mut sum: f32 = self.combs.iter_mut().map(|comb| comb.add(input, back)).sum();
        for pass in &mut self.passes {
            let old = pass.oldest();
            pass.put(flush(sum + old * 0.5));
            sum = old - sum;
        }
        sum
    }
}

struct Comb {
    delay: Delay,
    dulled: f32,
}

impl Comb {
    fn add(&mut self, input: f32, back: f32) -> f32 {
        let old = self.delay.oldest();
        self.dulled = flush(old * 0.8 + self.dulled * 0.2);
        self.delay.put(input + self.dulled * back);
        old
    }
}

/// Gives back what was put in as many frames ago as it is long.
struct Delay {
    line: Vec<f32>,
    next: usize,
}

impl Delay {
    fn new(long: usize) -> Delay {
        Delay { line: vec![0.0; long], next: 0 }
    }

    fn oldest(&self) -> f32 {
        self.line[self.next]
    }

    fn put(&mut self, sample: f32) {
        self.line[self.next] = sample;
        self.next = (self.next + 1) % self.line.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What comes out for `seconds`, after a click at the start.
    fn click(effects: Effects, seconds: f32) -> Vec<Frame> {
        let mut bus = Bus::new(effects);
        // Until the effects are where they are wanted.
        bus.process(&mut vec![[0.0; 2]; RATE as usize]);
        let mut frames = vec![[0.0; 2]; frames_in(seconds)];
        frames[0] = [0.5, 0.5];
        bus.process(&mut frames);
        frames
    }

    fn loudest(frames: &[Frame]) -> f32 {
        frames.iter().flatten().fold(0.0, |most, sample| most.max(sample.abs()))
    }

    #[test]
    fn a_plain_bus_changes_nothing() {
        let frames = click(Effects::default(), 0.5);
        assert_eq!(frames[0], [0.5, 0.5]);
        assert_eq!(loudest(&frames[1..]), 0.0);
    }

    #[test]
    fn an_echo_comes_back_and_again() {
        let effects = Effects { echo: 1.0, echo_after: 0.25, ..Effects::default() };
        let frames = click(effects, 1.0);
        let after = frames_in(0.25);
        assert_eq!(loudest(&frames[1..after]), 0.0);
        let [first, second] = [after, 2 * after].map(|at| loudest(&frames[at - 8..at + 64]));
        assert!(first > 0.2, "{first}");
        assert!((0.02..first * 0.5).contains(&second), "{second} after {first}");
    }

    #[test]
    fn a_hall_rings_on_and_a_large_one_longer() {
        let ring = |hall_size| {
            let effects = Effects { hall: 1.0, hall_size, ..Effects::default() };
            let frames = click(effects, 2.5);
            [frames_in(0.1), frames_in(2.0)].map(|at| loudest(&frames[at..at + frames_in(0.1)]))
        };
        let [[small_early, small_late], [large_early, large_late]] = [ring(0.1), ring(1.0)];
        assert!(small_early > 0.001 && large_early > 0.001, "{small_early} {large_early}");
        assert!(large_late > small_late * 4.0, "{large_late} {small_late}");
        // It never gets louder than what went in.
        assert!(large_early < 0.5);
    }

    #[test]
    fn dull_takes_the_high_tones_and_leaves_the_low_ones() {
        let loudness = |tone: f32, dull: f32| {
            let mut bus = Bus::new(Effects { dull, ..Effects::default() });
            let wave = |number: usize| (2.0 * PI * tone * number as f32 / RATE as f32).sin() * 0.5;
            let mut frames: Vec<Frame> = (0..RATE as usize).map(|n| [wave(n); 2]).collect();
            bus.process(&mut frames);
            loudest(&frames[RATE as usize / 2..])
        };
        assert!(loudness(100.0, 1.0) > 0.45);
        assert!(loudness(8000.0, 1.0) < 0.01);
        // Six samples of each wave of that height, and none of them at its top.
        assert!(loudness(8000.0, 0.0) > 0.43);
        assert!(loudness(8000.0, 0.5) < loudness(8000.0, 0.2));
    }

    #[test]
    fn a_change_comes_without_a_click() {
        let mut bus = Bus::new(Effects::default());
        let wave = |number: usize| (2.0 * PI * 200.0 * number as f32 / RATE as f32).sin() * 0.5;
        let mut frames: Vec<Frame> = (0..RATE as usize).map(|n| [wave(n); 2]).collect();
        let (before, after) = frames.split_at_mut(1000);
        bus.process(before);
        bus.want(Effects { dull: 1.0, hall: 1.0, echo: 1.0, ..Effects::default() });
        bus.process(after);
        let steps = frames.windows(2).map(|pair| (pair[0][0] - pair[1][0]).abs());
        let largest = steps.fold(0.0, f32::max);
        assert!(largest < 0.06, "{largest}");
    }

    #[test]
    fn it_is_done_once_nothing_rings_anymore() {
        let mut bus = Bus::new(Effects { hall: 1.0, echo: 1.0, ..Effects::default() });
        let mut frames = vec![[0.0; 2]; RATE as usize];
        frames[0] = [1.0, 1.0];
        bus.process(&mut frames);
        bus.want(Effects::default());
        let mut seconds = 0;
        while !bus.is_done() {
            bus.process(&mut vec![[0.0; 2]; RATE as usize]);
            seconds += 1;
            assert!(seconds < 30);
        }
        assert!(seconds >= 3);
    }

    #[test]
    fn what_cannot_be_is_made_into_what_can() {
        let effects = Effects {
            dull: f32::NAN,
            hall: 7.0,
            hall_size: -1.0,
            echo: f32::INFINITY,
            echo_after: 100.0,
        };
        let checked = effects.checked();
        assert_eq!((checked.dull, checked.hall, checked.hall_size), (0.0, 1.0, 0.0));
        assert_eq!((checked.echo, checked.echo_after), (0.0, 2.0));
        assert!(loudest(&click(effects, 0.5)).is_finite());
    }
}
