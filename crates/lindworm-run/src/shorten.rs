//! Makes a run that fails as short and simple as it can, while the same thing still goes
//! wrong. It tries changes of the run and keeps those that still fail.

use std::cell::Cell;
use std::panic;
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};

use lindworm_sim::Sim;
use lindworm_world::{Pad, PadBits, Pads, Project, Ways};

use crate::failure::{Failure, Wrong, parts, step_and_check, way_of, way_part};
use crate::history::{ROOM, bytes_of, has_room};
use crate::run_file::RunFile;

/// Ticks that are played to try shorter runs, so that long runs stay quick. A long run
/// gets a few times its own length on top.
const EFFORT: u32 = 300_000;
const EFFORT_PER_TICK: u32 = 4;
/// States of the shortest run that are kept, to not play its start again and again.
const MOST_KEPT: usize = 100;
const CLOSEST_KEPT: usize = 30;
/// How finely the start of a run is cut off.
const START_PARTS: usize = 16;
/// Shorter spans of ticks are not tried, because there are too many of them.
const SHORTEST_SPAN: usize = 8;

/// Shortens a run that fails: a [check](lindworm_world::Check) of the game does not hold,
/// or a rule panics. The result fails with the same check, or with the same panic. Returns
/// nothing if the run does not fail at all.
///
/// The same run always gives the same result.
pub fn shorten<W: Project>(run: &RunFile) -> Option<Box<Failure>> {
    shorten_while::<W>(run, &mut || true)
}

/// Like [`shorten`], and asks `go_on` before each tick that it plays, so that a slow game
/// can show that it still works. With `false`, it takes the shortest run so far, for those
/// who cannot wait. That is nothing if it has not yet got to where the run fails.
pub fn shorten_while<W: Project>(
    run: &RunFile,
    go_on: &mut dyn FnMut() -> bool,
) -> Option<Box<Failure>> {
    shorten_in::<W>(run, go_on, ROOM)
}

/// The same with this many bytes for the states that are kept.
fn shorten_in<W: Project>(
    run: &RunFile,
    go_on: &mut dyn FnMut() -> bool,
    room: u64,
) -> Option<Box<Failure>> {
    let mut best = Best::<W>::first(run, go_on, room)?;
    let ticks_before = best.pads.len() as u32;
    quietly(|| best.shorten());
    let Best { pads, first_pads, wrong, go_on, .. } = best;
    let mut run = RunFile { pads, ..run.clone() };
    // This one is played to the end, also when there is no time left.
    let mut to_the_end = || {
        go_on();
        true
    };
    let (repeats, wrong) = match Best::<W>::first(&run, &mut to_the_end, room) {
        Some(again) if again.wrong.is_like(&wrong) && again.pads == run.pads => (true, again.wrong),
        _ => {
            run.pads = first_pads;
            (false, wrong)
        }
    };
    Some(Box::new(Failure { run, ticks_before, wrong, repeats }))
}

/// The shortest run so far that fails.
struct Best<'a, W> {
    wrong: Wrong,
    pads: Vec<Pads>,
    /// As it was before anything was changed.
    first_pads: Vec<Pads>,
    /// The state after every `stride` ticks, from the start.
    kept: Vec<Sim<W>>,
    stride: usize,
    /// How many bytes the kept states may take.
    room: u64,
    effort: u32,
    go_on: &'a mut dyn FnMut() -> bool,
}

impl<'a, W: Project> Best<'a, W> {
    /// The run up to where it first fails.
    fn first(run: &RunFile, go_on: &'a mut dyn FnMut() -> bool, room: u64) -> Option<Best<'a, W>> {
        let mut stride = (run.pads.len() / MOST_KEPT).max(CLOSEST_KEPT);
        let mut sim = Sim::<W>::new(run.seed, &run.scenes);
        let mut kept = vec![sim.clone()];
        for (ticks, pads) in (1..).zip(&run.pads) {
            if !go_on() {
                return None;
            }
            if let Some(wrong) = step_and_check(&mut sim, pads) {
                let pads = run.pads[..ticks].to_vec();
                let first_pads = pads.clone();
                let effort = EFFORT + EFFORT_PER_TICK * pads.len() as u32;
                return Some(Best { wrong, pads, first_pads, kept, stride, room, effort, go_on });
            }
            if ticks % stride == 0 {
                kept.push(sim.clone());
                if bytes_of(&kept) > room {
                    // Every second one, from the start.
                    let mut place = 0..;
                    kept.retain(|_| place.next().is_some_and(|it: usize| it.is_multiple_of(2)));
                    stride *= 2;
                }
            }
        }
        None
    }

    /// Everything that could be simpler, for each player there ever was.
    fn simpler(&self) -> impl Iterator<Item = Simpler> + use<W> {
        let most = self.pads.iter().map(|pads| pads.len()).max().unwrap_or(1);
        (0..most).flat_map(|place| changes().map(move |change| Simpler { place, change }))
    }

    fn shorten(&mut self) {
        loop {
            let before = self.pads.clone();
            // In the whole run at once, which is cheap and makes the changes much fewer.
            for simpler in self.simpler() {
                if simpler.changes(&self.pads) {
                    self.attempt(simpler.apply(&self.pads));
                }
            }
            self.cut_start();
            self.take_out();
            self.take_out_ticks();
            self.simplify_spans();
            self.hold_shorter();
            if self.pads == before || self.effort == 0 {
                return;
            }
        }
    }

    /// Plays other inputs, and takes them if the same goes wrong. They must be shorter,
    /// or hold less.
    fn attempt(&mut self, mut pads: Vec<Pads>) -> bool {
        if pads == self.pads || self.effort == 0 {
            return false;
        }
        let same = pads.iter().zip(&self.pads).take_while(|(a, b)| a == b).count();
        let known = (same / self.stride).min(self.kept.len() - 1);
        let mut sim = self.kept[known].clone();
        let mut new = Vec::new();
        for ticks in known * self.stride + 1..=pads.len() {
            let Some(effort) = self.effort.checked_sub(1) else { return false };
            if !(self.go_on)() {
                self.effort = 0;
                return false;
            }
            self.effort = effort;
            if let Some(wrong) = step_and_check(&mut sim, &pads[ticks - 1]) {
                if !self.wrong.is_like(&wrong) {
                    return false;
                }
                pads.truncate(ticks);
                (self.wrong, self.pads) = (wrong, pads);
                self.kept.truncate(known + 1);
                self.kept.append(&mut new);
                return true;
            }
            // They have to come one after the other, so nothing is kept after a gap.
            let is_next = ticks == (known + new.len() + 1) * self.stride;
            if is_next && has_room(&new, &sim, self.room) {
                new.push(sim.clone());
            }
        }
        false
    }

    /// Where each span of equal inputs starts, and where the last one ends.
    fn edges(&self) -> Vec<usize> {
        let mut edges = vec![0];
        for same in self.pads.chunk_by(|a, b| a == b) {
            edges.push(edges[edges.len() - 1] + same.len());
        }
        edges
    }

    /// Starts later: rules that send everything back to where it was make the whole
    /// start of a run needless, up to ticks that no change of inputs begins at.
    fn cut_start(&mut self) {
        for part in (1..START_PARTS).rev() {
            let later = self.pads.len() * part / START_PARTS;
            self.attempt(self.pads[later..].to_vec());
        }
    }

    /// Takes out spans of changes, or else lets go of everything in them: all of them at
    /// once, then halves, quarters, and so on down to single ones.
    fn take_out(&mut self) {
        let mut size = (self.edges().len() - 1).max(1);
        while self.effort > 0 {
            // From the end, because then less has to be played again.
            let mut end = self.edges().len() - 1;
            while end > 0 && self.effort > 0 {
                let edges = self.edges();
                end = end.min(edges.len() - 1);
                let start = end.saturating_sub(size);
                let span = edges[start]..edges[end];
                let mut pads = self.pads.clone();
                pads.drain(span.clone());
                if !self.attempt(pads) {
                    let mut pads = self.pads.clone();
                    pads[span].fill(Pads::default());
                    self.attempt(pads);
                }
                end = start;
            }
            if size == 1 {
                return;
            }
            size /= 2;
        }
    }

    /// The same with spans of ticks, which can start and end in the middle of a change.
    fn take_out_ticks(&mut self) {
        let mut size = self.pads.len() / 2;
        while size >= SHORTEST_SPAN && self.effort > 0 {
            let mut end = self.pads.len();
            while end >= size && self.effort > 0 {
                let mut pads = self.pads.clone();
                pads.drain(end - size..end);
                self.attempt(pads);
                end = (end - size).min(self.pads.len());
            }
            size /= 2;
        }
    }

    /// Presses something simpler in one span of equal inputs at a time.
    fn simplify_spans(&mut self) {
        for simpler in self.simpler() {
            // Most of them change nothing anywhere.
            if !simpler.changes(&self.pads) {
                continue;
            }
            let mut at = 0;
            while at + 1 < self.edges().len() && self.effort > 0 {
                let edges = self.edges();
                let (start, end) = (edges[at], edges[at + 1]);
                let mut pads = self.pads.clone();
                let changed = simpler.apply(&pads[start..end]);
                pads[start..end].clone_from_slice(&changed);
                self.attempt(pads);
                at += 1;
            }
        }
    }

    /// Holds each span for as few ticks as still fail, found by halving.
    fn hold_shorter(&mut self) {
        let mut at = 0;
        while at + 1 < self.edges().len() && self.effort > 0 {
            let edges = self.edges();
            let (start, mut high) = (edges[at], edges[at + 1] - edges[at]);
            let held = self.pads[start].clone();
            let mut low = 1;
            while low < high && self.effort > 0 {
                let middle = low.midpoint(high);
                let mut pads = self.pads.clone();
                // The run can have ended in this span by now.
                let end = (start + high).min(pads.len());
                if pads.get(start) != Some(&held) || start + middle >= end {
                    break;
                }
                pads.drain(start + middle..end);
                if self.attempt(pads) {
                    high = middle;
                } else {
                    low = middle + 1;
                }
            }
            at += 1;
        }
    }
}

/// The pad in this place, which is 0 for that of no player.
fn pad_at(pads: &Pads, place: usize) -> Pad {
    pads.get(place).copied().unwrap_or_default()
}

fn holds(pad: Pad, part: PadBits) -> bool {
    pad.to_bits().iter().zip(part).any(|(bits, part)| bits & part != 0)
}

/// A way to press something simpler, for the pad in one place.
#[derive(Clone, Copy)]
struct Simpler {
    place: usize,
    change: Change,
}

#[derive(Clone, Copy)]
enum Change {
    /// Lets go of what has these bits: a key, action, direction, the mouse or all.
    LetGo(PadBits),
    /// Turns the direction in this place to one that keys can point in.
    Turn(usize, fn([i8; 2]) -> [i8; 2]),
}

fn changes() -> impl Iterator<Item = Change> {
    let turns = (0..Ways::default().len()).flat_map(|place| {
        [Change::Turn(place, along_one_axis), Change::Turn(place, along_both_axes)]
    });
    let everything = Change::LetGo([u128::MAX; 3]);
    std::iter::once(everything).chain(parts().map(Change::LetGo)).chain(turns)
}

impl Change {
    fn apply(self, pad: Pad) -> Pad {
        let mut bits = pad.to_bits();
        let (mask, new) = match self {
            Change::LetGo(part) => (part, PadBits::default()),
            Change::Turn(place, turn) => {
                let way = turn(way_of(pad, place));
                let mask = way_part(place, [-1, -1]).to_bits();
                (mask, way_part(place, way).to_bits())
            }
        };
        for ((bits, mask), new) in bits.iter_mut().zip(mask).zip(new) {
            *bits = *bits & !mask | new;
        }
        Pad::from_bits(bits)
    }
}

impl Simpler {
    /// Whether anything is pressed differently with it in one of these ticks.
    fn changes(self, pads: &[Pads]) -> bool {
        pads.iter().map(|pads| pad_at(pads, self.place)).any(|pad| match self.change {
            Change::LetGo(part) => holds(pad, part),
            Change::Turn(place, turn) => turn(way_of(pad, place)) != way_of(pad, place),
        })
    }

    fn apply(self, pads: &[Pads]) -> Vec<Pads> {
        let change = |pads: &Pads| {
            let mut all = pads.to_vec();
            if let Some(pad) = all.get_mut(self.place) {
                *pad = self.change.apply(*pad);
            }
            Pads::from(all.as_slice())
        };
        pads.iter().map(change).collect()
    }
}

/// The larger part of a way, all the way. Nothing stays nothing.
fn along_one_axis([x, y]: [i8; 2]) -> [i8; 2] {
    let is_flat = x.unsigned_abs() >= y.unsigned_abs();
    if is_flat { [x.signum() * Pad::WAY_UNIT, 0] } else { [0, y.signum() * Pad::WAY_UNIT] }
}

/// One of the 8 ways of the arrow keys.
fn along_both_axes(way: [i8; 2]) -> [i8; 2] {
    let longest = way.map(i8::unsigned_abs).into_iter().max().unwrap_or_default();
    way.map(|part| {
        let is_telling = part.unsigned_abs() > longest / 2;
        if is_telling { part.signum() * Pad::WAY_UNIT } else { 0 }
    })
}

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// How many threads are quiet right now. Rules also run on the helpers that share the work,
/// which are then quiet as well.
static HUSHED: AtomicU32 = AtomicU32::new(0);

/// Does work in which rules panic again and again, without a report of each panic. Other
/// threads report theirs as before.
fn quietly(work: impl FnOnce()) {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let before = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let is_hushed = HUSHED.load(Ordering::Relaxed) > 0 && lindworm_crew::is_helper();
            if !QUIET.get() && !is_hushed {
                before(info);
            }
        }));
    });
    // Puts the reporting back, also when the work panics.
    struct Guard(bool);
    impl Drop for Guard {
        fn drop(&mut self) {
            HUSHED.fetch_sub(1, Ordering::Relaxed);
            QUIET.set(self.0);
        }
    }
    let prev = QUIET.replace(true);
    HUSHED.fetch_add(1, Ordering::Relaxed);
    let _guard = Guard(prev);
    work();
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Button, Rng, Scene};

    use super::*;

    /// There is more and more, and late in the run it breaks a while after two keys were down.
    fn grow(world: &mut World) {
        world.objects.add("One more");
        let is_down = [Button::A, Button::D].iter().all(|key| world.keys.held(*key));
        if is_down && world.tick > 700 {
            world.objects.add("Fuse");
        }
    }

    fn is_whole(world: &World) -> Option<String> {
        let is_broken = world.tick % 120 == 119 && world.objects.find("Fuse").is_some();
        is_broken.then(|| "planted".to_owned())
    }

    lindworm_world::project! {
        components {}
        systems { grow }
        checks { is_whole }
    }

    #[test]
    fn a_run_is_shortened_as_well_with_little_memory() {
        let mut random = Rng::new(1, 0);
        let mut pad = || {
            let keys = [Button::A, Button::D, Button::W].into_iter();
            Pad::new(keys.filter(|_| random.below(4) == 0), [0, 0]).into()
        };
        let pads = (0..900).map(|_| pad()).collect();
        let run = RunFile { seed: 1, scenes: Scene::default(), pads, ..RunFile::default() };
        // The state after 900 ticks alone has 450,000 bytes.
        let room = 1_000_000;
        let mut always = || true;
        let best = Best::<World>::first(&run, &mut always, room).expect("it fails");
        assert!(bytes_of(&best.kept) <= room && best.kept.len() > 1);
        for (state, place) in best.kept.iter().zip(0..) {
            assert_eq!(state.tick() as usize, place * best.stride);
        }
        let [little, much] = [room, ROOM].map(|room| {
            let failure = shorten_in::<World>(&run, &mut || true, room).expect("it fails");
            assert!(failure.repeats);
            failure.run.pads
        });
        assert!(little == much && little.len() == 719, "{} and {}", little.len(), much.len());
        let held = |pads: &[Pads]| pads.iter().filter(|pads| **pads != Pads::default()).count();
        assert_eq!(held(&little), 1, "only the two keys are left");
    }

    // Wasm cannot catch a panic, so this test does not run there.
    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn a_panicking_work_is_not_left_quiet() {
        let panicked = panic::catch_unwind(|| {
            quietly(|| {
                assert!(QUIET.get());
                assert!(HUSHED.load(Ordering::Relaxed) >= 1);
                panic!("x");
            });
        })
        .is_err();
        assert!(panicked);
        assert!(!QUIET.get(), "the guard puts the reporting back");
    }
}
