//! Lets the browser decode and mix all sounds. It goes on with music while the page
//! is busy, which a page without threads could not do by itself.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use lindworm_sound::{Effects, Start, Tone};
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::{Closure, wasm_bindgen};
use wasm_bindgen_futures::js_sys::{Float32Array, Promise, Uint8Array};
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::browser::look_up;

mod effects;

/// A compressor makes everything louder to make up for what it presses together. How
/// much follows from its values, in the same way in every browser. This was measured.
const LOUDER: f32 = 1.135;

#[wasm_bindgen]
extern "C" {
    type AudioContext;
    #[wasm_bindgen(constructor, catch)]
    fn new() -> Result<AudioContext, JsValue>;
    #[wasm_bindgen(method, getter)]
    fn state(this: &AudioContext) -> String;
    #[wasm_bindgen(method, getter, js_name = currentTime)]
    fn time(this: &AudioContext) -> f64;
    #[wasm_bindgen(method, getter)]
    fn destination(this: &AudioContext) -> Node;
    #[wasm_bindgen(method)]
    fn resume(this: &AudioContext) -> Promise;
    #[wasm_bindgen(method)]
    fn suspend(this: &AudioContext) -> Promise;
    #[wasm_bindgen(method, js_name = createBufferSource)]
    fn create_source(this: &AudioContext) -> Node;
    #[wasm_bindgen(method, js_name = createGain)]
    fn create_gain(this: &AudioContext) -> Node;
    #[wasm_bindgen(method, js_name = createStereoPanner)]
    fn create_panner(this: &AudioContext) -> Node;
    #[wasm_bindgen(method, js_name = createDynamicsCompressor)]
    fn create_compressor(this: &AudioContext) -> Node;
    #[wasm_bindgen(method, js_name = createBiquadFilter)]
    fn create_filter(this: &AudioContext) -> Node;
    #[wasm_bindgen(method, js_name = createDelay)]
    fn create_delay(this: &AudioContext, longest: f64) -> Node;
    #[wasm_bindgen(method, js_name = createConvolver)]
    fn create_convolver(this: &AudioContext) -> Node;
    #[wasm_bindgen(method, js_name = createBuffer)]
    fn create_buffer(this: &AudioContext, channels: u32, frames: u32, rate: f32) -> Buffer;
    #[wasm_bindgen(method, getter, js_name = sampleRate)]
    fn rate(this: &AudioContext) -> f32;

    /// Decodes sounds, also before the page may play any.
    type OfflineAudioContext;
    #[wasm_bindgen(constructor, catch)]
    fn new(channels: u32, frames: u32, rate: u32) -> Result<OfflineAudioContext, JsValue>;
    #[wasm_bindgen(method, js_name = decodeAudioData)]
    fn decode(this: &OfflineAudioContext, file: JsValue) -> Promise;

    #[wasm_bindgen(js_name = AudioBuffer)]
    #[derive(Clone)]
    type Buffer;
    #[wasm_bindgen(method, getter)]
    fn duration(this: &Buffer) -> f64;
    #[wasm_bindgen(method, js_name = copyToChannel)]
    fn copy_to(this: &Buffer, samples: &Float32Array, channel: u32);

    /// Any part of what turns buffers into sound. Each kind has some of these.
    #[wasm_bindgen(js_name = AudioNode)]
    type Node;
    #[wasm_bindgen(method)]
    fn connect(this: &Node, next: &Node);
    #[wasm_bindgen(method)]
    fn disconnect(this: &Node);
    #[wasm_bindgen(method, setter, js_name = type)]
    fn set_kind(this: &Node, kind: &str);
    #[wasm_bindgen(method, setter)]
    fn set_normalize(this: &Node, normalize: bool);
    #[wasm_bindgen(method, getter)]
    fn frequency(this: &Node) -> Dial;
    #[wasm_bindgen(method, getter, js_name = Q)]
    fn sharpness(this: &Node) -> Dial;
    #[wasm_bindgen(method, getter, js_name = delayTime)]
    fn delay_time(this: &Node) -> Dial;
    #[wasm_bindgen(method, setter)]
    fn set_buffer(this: &Node, buffer: &Buffer);
    #[wasm_bindgen(method, setter, js_name = loop)]
    fn set_repeats(this: &Node, repeats: bool);
    #[wasm_bindgen(method)]
    fn start(this: &Node, when: f64, from: f64);
    #[wasm_bindgen(method)]
    fn stop(this: &Node, when: f64);
    #[wasm_bindgen(method, getter, js_name = playbackRate)]
    fn pitch(this: &Node) -> Dial;
    #[wasm_bindgen(method, getter)]
    fn gain(this: &Node) -> Dial;
    #[wasm_bindgen(method, getter)]
    fn pan(this: &Node) -> Dial;
    #[wasm_bindgen(method, getter)]
    fn threshold(this: &Node) -> Dial;
    #[wasm_bindgen(method, getter)]
    fn knee(this: &Node) -> Dial;

    /// A number that changes with time.
    #[wasm_bindgen(js_name = AudioParam)]
    type Dial;
    #[wasm_bindgen(method, getter)]
    fn value(this: &Dial) -> f32;
    #[wasm_bindgen(method, setter)]
    fn set_value(this: &Dial, value: f32);
    #[wasm_bindgen(method, js_name = setValueAtTime)]
    fn set_at(this: &Dial, value: f32, when: f64);
    #[wasm_bindgen(method, js_name = linearRampToValueAtTime)]
    fn reach_at(this: &Dial, value: f32, when: f64);
    #[wasm_bindgen(method, js_name = setTargetAtTime)]
    fn ease_to(this: &Dial, value: f32, when: f64, pace: f64);
    #[wasm_bindgen(method, js_name = cancelScheduledValues)]
    fn cancel(this: &Dial, from: f64);

    #[wasm_bindgen(js_namespace = document, js_name = addEventListener)]
    fn listen(event: &str, listener: &Closure<dyn FnMut()>);
    #[wasm_bindgen(js_namespace = console)]
    fn error(text: &str, reason: &JsValue);
}

/// How long a change of the volume takes. A sudden step would click.
const EASE: f64 = 0.005;

/// A sound that is decoded, or soon will be.
#[derive(Clone)]
pub struct Sound(Rc<RefCell<Option<Buffer>>>);

/// Reads a sound file in the background. The editor has checked it before.
///
/// # Errors
///
/// If the browser can play no sounds at all.
pub fn read(file: &[u8]) -> Result<Sound, String> {
    const RATE: u32 = 48_000;
    let decoder = OfflineAudioContext::new(2, 1, RATE)
        .map_err(|_| "this browser cannot play sounds".to_owned())?;
    let decoded = decoder.decode(Uint8Array::from(file).buffer().into());
    let sound = Sound(Rc::default());
    let place = sound.0.clone();
    spawn_local(async move {
        match JsFuture::from(decoded).await {
            Ok(buffer) => *place.borrow_mut() = Some(buffer.into()),
            Err(reason) => error("The browser cannot decode a sound:", &reason),
        }
    });
    Ok(sound)
}

/// Plays sounds. A browser allows that only after the first click or key.
#[derive(Default)]
pub struct Speakers {
    output: Option<Output>,
    voices: BTreeMap<u64, Voice>,
}

struct Output {
    context: Rc<AudioContext>,
    /// Where all sounds come together.
    end: Node,
    /// Where the sounds of each group come in, on their way there.
    buses: BTreeMap<u32, effects::Bus>,
}

struct Voice {
    source: Node,
    volume: Node,
    panner: Node,
    fade: Node,
    tone: Tone,
    /// When it is over. A sound that repeats never is.
    end: f64,
}

impl Speakers {
    pub fn open() -> Speakers {
        Speakers::default()
    }

    /// Whether sounds can be started already.
    pub fn are_ready(&mut self) -> bool {
        if self.output.is_none() && was_page_used() {
            self.output = Output::open();
        }
        let Some(output) = &self.output else { return false };
        let is_running = output.context.state() == "running";
        if !is_running {
            let _ = output.context.resume();
        }
        is_running
    }

    /// Starts a sound. `number` is what it is called afterwards. Returns whether that
    /// was possible: it may not be decoded yet.
    pub fn start(&mut self, number: u64, sound: &Sound, tone: Tone, start: Start) -> bool {
        let (Some(output), Some(buffer)) = (&mut self.output, &*sound.0.borrow()) else {
            return false;
        };
        let context = output.context.clone();
        let now = context.time();
        self.voices.retain(|_, voice| voice.end > now);
        let length = buffer.duration();
        let mut from = f64::from(start.age) * f64::from(tone.pitch);
        if start.repeats {
            from %= length;
        }
        let voice = Voice {
            source: context.create_source(),
            volume: context.create_gain(),
            panner: context.create_panner(),
            fade: context.create_gain(),
            tone,
            end: if start.repeats {
                f64::INFINITY
            } else {
                now + (length - from).max(0.0) / f64::from(tone.pitch)
            },
        };
        voice.source.connect(&voice.volume);
        voice.volume.connect(&voice.panner);
        voice.panner.connect(&voice.fade);
        voice.fade.connect(output.bus(start.bus).input());
        voice.volume.gain().set_value(tone.volume);
        voice.panner.pan().set_value(tone.pan);
        if start.fade > 0.0 {
            voice.fade.gain().set_at(0.0, now);
            voice.fade.gain().reach_at(1.0, now + f64::from(start.fade));
        }
        voice.source.pitch().set_value(tone.pitch);
        voice.source.set_buffer(buffer);
        voice.source.set_repeats(start.repeats);
        voice.source.start(0.0, from);
        self.voices.insert(number, voice);
        true
    }

    /// Sets what happens to the sounds of a bus, from now on.
    pub fn set_effects(&mut self, bus: u32, effects: Effects) {
        if let Some(output) = &mut self.output {
            output.set_effects(bus, effects);
        }
    }

    pub fn change(&mut self, number: u64, tone: Tone) {
        let (Some(output), Some(voice)) = (&self.output, self.voices.get_mut(&number)) else {
            return;
        };
        if voice.tone == tone {
            return;
        }
        voice.tone = tone;
        let now = output.context.time();
        voice.volume.gain().ease_to(tone.volume, now, EASE);
        voice.panner.pan().ease_to(tone.pan, now, EASE);
        voice.source.pitch().ease_to(tone.pitch, now, EASE);
    }

    /// Fades a sound out.
    pub fn stop(&mut self, number: u64, seconds: f32) {
        let (Some(output), Some(voice)) = (&self.output, self.voices.remove(&number)) else {
            return;
        };
        let now = output.context.time();
        let end = now + f64::from(seconds);
        let fade = voice.fade.gain();
        let loudness = fade.value();
        fade.cancel(now);
        fade.set_at(loudness, now);
        fade.reach_at(0.0, end);
        voice.source.stop(end);
    }

    /// Fades everything out.
    pub fn stop_all(&mut self, seconds: f32) {
        let numbers: Vec<u64> = self.voices.keys().copied().collect();
        numbers.into_iter().for_each(|number| self.stop(number, seconds));
    }

    pub fn is_playing(&self, number: u64) -> bool {
        let now = self.output.as_ref().map_or(0.0, |output| output.context.time());
        self.voices.get(&number).is_some_and(|voice| voice.end > now)
    }
}

impl Output {
    fn open() -> Option<Output> {
        let context = Rc::new(AudioContext::new().ok()?);
        // Browsers cut off what is too loud. This presses it together before that.
        let end = context.create_compressor();
        end.threshold().set_value(-3.0);
        end.knee().set_value(3.0);
        let quieter = context.create_gain();
        quieter.gain().set_value(1.0 / LOUDER);
        end.connect(&quieter);
        quieter.connect(&context.destination());
        // A hidden page gets no frames, so the game stands still. When it is seen
        // again, `are_ready` goes on.
        let hidden = context.clone();
        let listener = Closure::<dyn FnMut()>::new(move || {
            if is_page_hidden() {
                let _ = hidden.suspend();
            }
        });
        listen("visibilitychange", &listener);
        // There is one of these for as long as the page is open.
        listener.forget();
        Some(Output { context, end, buses: BTreeMap::new() })
    }
}

fn is_page_hidden() -> bool {
    look_up(&["document", "hidden"]).is_truthy()
}

/// Whether there was a click or a key yet. Old browsers do not tell, and complain if
/// it was too early.
fn was_page_used() -> bool {
    let answer = look_up(&["navigator", "userActivation", "hasBeenActive"]);
    answer.is_undefined() || answer.is_truthy()
}
