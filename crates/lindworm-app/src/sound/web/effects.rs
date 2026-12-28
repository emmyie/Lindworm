//! The effects of a group of sounds, out of the nodes of the browser. They are wired as
//! `lindworm-sound` mixes them: an echo and a hall beside the sound, and a low pass
//! behind all three.

use lindworm_sound::{Effects, Hall, RATE};
use wasm_bindgen_futures::js_sys::Float32Array;

use super::{AudioContext, Node, Output};

/// How long a change of each effect takes, as in the mixer. The browser is told a third
/// of it, which is how long it takes to get two thirds of the way.
const DULL_PACE: f64 = 0.2 / 3.0;
const ROOM_PACE: f64 = 0.5 / 3.0;
/// How long a bus has to be without effects until its nodes are let go of. What still
/// rings is long over by then.
const KEPT: f64 = 10.0;

/// Where the sounds of a group come in.
pub struct Bus {
    input: Node,
    /// Made once something happens to them.
    chain: Option<Chain>,
}

struct Chain {
    low_pass: Node,
    delay: Node,
    echo: Node,
    hall: Node,
    hall_loud: Node,
    /// The size that the hall was made for. Making one takes a while.
    hall_size: f32,
    /// Since when nothing happens to the sounds.
    plain_since: Option<f64>,
}

impl Bus {
    pub fn input(&self) -> &Node {
        &self.input
    }
}

impl Output {
    pub fn bus(&mut self, number: u32) -> &mut Bus {
        self.buses.entry(number).or_insert_with(|| {
            let input = self.context.create_gain();
            input.connect(&self.end);
            Bus { input, chain: None }
        })
    }

    pub fn set_effects(&mut self, number: u32, effects: Effects) {
        let is_plain = effects.is_plain();
        if is_plain && !self.buses.contains_key(&number) {
            return;
        }
        self.bus(number);
        let Output { context, end, buses } = self;
        let Some(bus) = buses.get_mut(&number) else { return };
        let now = context.time();
        if is_plain {
            let Some(chain) = &mut bus.chain else { return };
            if now - *chain.plain_since.get_or_insert(now) > KEPT {
                chain.disconnect();
                bus.input.disconnect();
                bus.input.connect(end);
                bus.chain = None;
                return;
            }
        }
        let input = &bus.input;
        let chain = bus.chain.get_or_insert_with(|| Chain::new(context, input, end));
        chain.set(context, effects, now);
    }
}

impl Chain {
    fn new(context: &AudioContext, input: &Node, end: &Node) -> Chain {
        let sum = context.create_gain();
        let low_pass = context.create_filter();
        low_pass.set_kind("lowpass");
        // In decibels. This is a flat top.
        low_pass.sharpness().set_value(-3.01);
        low_pass.frequency().set_value(context.rate() / 2.0);
        sum.connect(&low_pass);
        low_pass.connect(end);
        input.disconnect();
        input.connect(&sum);

        let delay = context.create_delay(2.0);
        let duller = context.create_filter();
        duller.set_kind("lowpass");
        duller.sharpness().set_value(-3.01);
        duller.frequency().set_value(3300.0);
        let again = context.create_gain();
        again.gain().set_value(0.45);
        let echo = context.create_gain();
        echo.gain().set_value(0.0);
        input.connect(&delay);
        delay.connect(&echo);
        delay.connect(&duller);
        duller.connect(&again);
        again.connect(&delay);
        echo.connect(&sum);

        let hall = context.create_convolver();
        hall.set_normalize(false);
        let hall_loud = context.create_gain();
        hall_loud.gain().set_value(0.0);
        input.connect(&hall);
        hall.connect(&hall_loud);
        hall_loud.connect(&sum);

        Chain { low_pass, delay, echo, hall, hall_loud, hall_size: -1.0, plain_since: None }
    }

    fn set(&mut self, context: &AudioContext, effects: Effects, now: f64) {
        self.plain_since = self.plain_since.filter(|_| effects.is_plain());
        let open = context.rate() / 2.0;
        // As the mixer does it, from 20,000 down to 400.
        let highest = 20_000.0 * (400.0_f32 / 20_000.0).powf(effects.dull.clamp(0.0, 1.0));
        let highest = if effects.dull > 0.0 { highest.min(open) } else { open };
        self.low_pass.frequency().ease_to(highest, now, DULL_PACE);
        self.echo.gain().ease_to(effects.echo.clamp(0.0, 1.0) * 0.7, now, ROOM_PACE);
        if effects.echo > 0.0 {
            let after = effects.echo_after.clamp(0.02, 2.0);
            self.delay.delay_time().ease_to(after, now, 0.03);
        }
        self.hall_loud.gain().ease_to(effects.hall.clamp(0.0, 1.0), now, ROOM_PACE);
        let size = effects.hall_size.clamp(0.0, 1.0);
        if effects.hall > 0.0 && size != self.hall_size {
            self.hall_size = size;
            self.answer_as(context, size);
        }
    }

    /// Gives the hall of the browser the sound of the one in the mixer.
    fn answer_as(&self, context: &AudioContext, size: f32) {
        // How long it takes until nothing is left of a sound, more or less.
        let fade = -20.0 * (size * 0.28 + 0.7).log10();
        let seconds = (60.0 / fade * 0.035).clamp(0.5, 8.0);
        let answer = Hall::answer(size, seconds);
        let rate = context.rate();
        let step = RATE as f32 / rate;
        let frames = (answer[0].len() as f32 / step) as u32;
        let buffer = context.create_buffer(2, frames.max(1), rate);
        for (side, samples) in (0..).zip(&answer) {
            // The browser may play at another rate than the mixer.
            let at = |frame: u32| {
                let at = frame as f32 * step;
                let (first, part) = (at as usize, at.fract());
                let sample = |index: usize| samples.get(index).copied().unwrap_or(0.0);
                (sample(first) * (1.0 - part) + sample(first + 1) * part) * step
            };
            let samples: Vec<f32> = (0..frames).map(at).collect();
            buffer.copy_to(&Float32Array::from(samples.as_slice()), side);
        }
        self.hall.set_buffer(&buffer);
    }

    fn disconnect(&self) {
        for node in [&self.low_pass, &self.delay, &self.echo, &self.hall, &self.hall_loud] {
            node.disconnect();
        }
    }
}
