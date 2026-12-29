//! The order in which the pushes of a tick are worked out, on several threads.
//!
//! The whole tick is planned first: in which stages it goes on, and which blocks each of them
//! has. Whoever is free then takes the next block. As no two blocks of a stage change the same
//! numbers, it does not matter who does which one, or when.

use alloc::vec::Vec;
use core::mem::take;
use core::ops::Range;

use lindworm_crew::{Slot, Work, run};
use lindworm_sim::EntityId;

use super::colors::colored;
use super::convex::Convex;
use super::fine::{Fine, Fine2};
use super::joint::Pin;
use super::list::List;
use super::live::{Live, Shared2};
use super::rope::Line;
use super::solid::{Meeting, Solid};
use super::solver::{Contact, Grip, NEAR, Part, STEPS, Solver, meet, meet_forms, overlap};

/// How often all pushes are gone through in each step.
const ROUNDS: u32 = 2;

/// How many of them are in a block.
const MOVERS: u32 = 256;
const PARTS: u32 = 128;
const PAIRS: u32 = 48;
const PINS: u32 = 48;
const ROPES: u32 = 4;
/// A piece of a rope costs about as much as a pair does a part of.
const PIECES: u32 = 8;

/// One more thread is worth it for so many pairs or pins, or for so many movers.
const EACH: u32 = 64;
const EACH_MOVERS: u32 = 1024;

/// What a stage does with each of its blocks.
#[derive(Clone, Copy)]
enum Task {
    SpeedUp,
    SwingBack,
    /// Works out where the parts are.
    Place,
    /// Finds the contacts of the pairs, and looks up how they pushed before.
    Meet {
        is_first: bool,
    },
    PushPinsAgain,
    PushAgain,
    PushPins,
    Push,
    /// Lets the points of the ropes fall.
    DropRopes,
    /// Pulls the solid ropes, in turns with the contacts that push against them.
    PullLinks,
    PullRopes,
    /// Puts the points of the ropes where they are after the step.
    MoveRopes,
    LookAhead,
    Advance,
    /// Getting back into place must not leave any speed behind.
    CalmPins,
    Calm,
    Bounce,
    /// Remembers what touched and how it pushed.
    Keep,
}

/// Pairs that are worked on together, one after the other.
struct Block {
    /// Those of the same two objects are next to each other.
    groups: Vec<Range<u32>>,
    /// What came out for each of the pairs.
    found: List<Found>,
    contacts: Vec<(At, Contact)>,
    /// Those of the step before, in the order of their objects.
    grips: Vec<Grip>,
    /// Kept, because making a new one for each pair takes longer.
    meetings: Vec<Meeting>,
}

/// To which pair something belongs.
#[derive(Clone, Copy)]
struct At {
    pair: u32,
    /// Where its result is in the block.
    place: u32,
}

/// Whether two parts touched, and whether they held each other.
#[derive(Clone, Copy, Default)]
struct Found {
    touch: Option<Fine2>,
    is_held: bool,
}

/// Where a part is in this step.
#[derive(Default)]
struct Placed {
    center: Shared2,
    along: Shared2,
    /// Nothing of it is further away from its center.
    far: Fine,
    /// Its corners, if it has any of its own.
    form: Option<Slot<Convex>>,
}

/// What a tick leaves for the next one, so that it does not have to get memory for it.
#[derive(Default)]
pub struct Room {
    live: List<Live>,
    placed: List<Placed>,
}

impl Room {
    pub fn trimmed(self) -> Room {
        Room { live: self.live.trimmed(), placed: self.placed.trimmed() }
    }
}

/// A tick on its way.
struct Steps {
    solver: Solver,
    live: List<Live>,
    /// Parts that are in a pair. Most of the scenery of a level is in none.
    needed: List<u32>,
    placed: List<Placed>,
    /// With their places in the solver.
    pins: List<Slot<Vec<(u32, Pin)>>>,
    ropes: List<Slot<Vec<(u32, Line)>>>,
    blocks: List<Slot<Block>>,
    /// Those of the tick before.
    grips: Vec<Grip>,
    plan: Plan,
}

/// The stages of a tick.
struct Plan {
    /// What each stage does, and the first block that it does it with.
    tasks: List<(Task, u32)>,
    /// How many blocks each stage has.
    counts: Vec<u32>,
}

/// Moves everything by one tick. `grips` are those of the tick before, and this returns the ones
/// for the next.
pub fn advance(solver: Solver, grips: Vec<Grip>) -> (Solver, Vec<Grip>) {
    let pieces: u32 = solver.ropes.iter().map(|line| line.cord.count()).sum();
    // Bodies that touch nothing still have to be moved in every step.
    let pairs = solver.pairs.count() + solver.pins.count() + pieces / PIECES;
    let threads = 1 + pairs / EACH + solver.movers.count() / EACH_MOVERS;
    run(Steps::new(solver, grips), threads).end()
}

impl Steps {
    fn new(mut solver: Solver, grips: Vec<Grip>) -> Steps {
        let pins = colored(pushed_pins(&solver), solver.movers.count(), PINS);
        let ropes = colored(pushed_ropes(&solver), solver.movers.count(), ROPES);
        // What stands still pushes last, so that a heap does not sink into the ground.
        let free = colored(pushed_pairs(&solver, false), solver.movers.count(), PAIRS);
        let against = colored(pushed_pairs(&solver, true), solver.movers.count(), PAIRS);
        let colors: Vec<u32> = free.counts.into_iter().chain(against.counts).collect();
        let needed = needed_parts(&solver);
        let counts = [&pins.counts, &ropes.counts, &colors];
        let plan = Plan::new(solver.movers.count(), needed.count(), counts.map(Vec::as_slice));

        let own = |at: u32| (at, solver.pins[at].clone());
        let own = pins.blocks.into_iter().map(|block| block.into_iter().flatten().map(own));
        let pins = own.map(|block| Slot::new(block.collect())).collect();
        // Every rope is in one block, and goes back to its place at the end.
        let mut lines: List<Option<Line>> = solver.ropes.take().map(Some).collect();
        let mut of_block = |block: Vec<Range<u32>>| {
            let lines = block.into_iter().flatten().filter_map(|at| Some((at, lines[at].take()?)));
            Slot::new(lines.collect())
        };
        let ropes = ropes.blocks.into_iter().map(&mut of_block).collect();
        let blocks = free.blocks.into_iter().chain(against.blocks);
        let blocks = blocks.map(|groups| Slot::new(Block::new(groups))).collect();
        let Room { mut live, mut placed } = take(&mut solver.room);
        live.clear();
        live.extend(solver.movers.iter().map(Live::new));
        placed.clear();
        placed.extend(solver.parts.iter().map(Placed::new));
        Steps { solver, live, needed, placed, pins, ropes, blocks, grips, plan }
    }

    fn end(self) -> (Solver, Vec<Grip>) {
        let Steps { mut solver, live, placed, mut pins, mut ropes, mut blocks, .. } = self;
        for (mover, live) in solver.movers.iter_mut().zip(live.iter()) {
            live.write_back(mover);
        }
        for (at, pin) in pins.take().flat_map(Slot::into_inner) {
            solver.pins[at] = pin;
        }
        let mut lines: Vec<(u32, Line)> = ropes.take().flat_map(Slot::into_inner).collect();
        lines.sort_by_key(|(at, _)| *at);
        solver.ropes.extend(lines.into_iter().map(|(_, line)| line));
        let mut grips = Vec::new();
        for block in blocks.take().map(Slot::into_inner) {
            for (pair, found) in block.groups.into_iter().flatten().zip(block.found.iter()) {
                let pair = &mut solver.pairs[pair];
                (pair.touch, pair.is_held) = (found.touch, found.is_held);
            }
            grips.extend(block.grips);
        }
        solver.room = Room { live, placed };
        // All of the same two objects are in one block, and stay in their order.
        grips.sort_by_key(Grip::objects);
        (solver, grips)
    }

    fn place(&self, part: u32) {
        let own = &self.solver.parts[part];
        let live = &self.live[own.mover];
        let solid = own.solid_at(live.position(), live.along(), live.turn());
        let placed = &self.placed[part];
        placed.center.set(solid.center);
        placed.along.set(solid.along);
        if let (Some(form), Some(placed)) = (&own.convex, &placed.form) {
            form.place(&solid, &mut placed.open());
        }
    }

    fn solid(&self, part: u32) -> Solid {
        let Placed { center, along, .. } = &self.placed[part];
        let Part { half, is_round, .. } = self.solver.parts[part];
        Solid { center: center.get(), along: along.get(), half, is_round }
    }

    fn meet(&self, block: &mut Block, is_first: bool) {
        let Block { groups, found, contacts, grips, meetings } = block;
        contacts.clear();
        let mut place = 0;
        for group in groups.iter() {
            let before = if is_first { &self.grips } else { &*grips };
            // Most pairs do not meet, so this is only looked up for those that do.
            let mut own = None;
            // Where the first contact of these two objects is.
            let first = contacts.len();
            for index in group.clone() {
                let at = At { pair: index, place };
                let pair = &self.solver.pairs[index];
                let parts = pair.parts.map(|part| &self.solver.parts[part]);
                let near = if pair.is_solid {
                    let haste = |part: &Part| self.live[part.mover].haste(part.reach);
                    NEAR + haste(parts[0]) + haste(parts[1])
                } else {
                    Fine::ZERO
                };
                let [a, b] = pair.parts.map(|part| &self.placed[part]);
                if a.is_apart(b, near) {
                    place += 1;
                    continue;
                }
                match (&a.form, &b.form) {
                    (Some(a), Some(b)) if pair.is_convex => {
                        meet_forms(pair, [&a.look(), &b.look()], near, meetings);
                    }
                    _ => {
                        let solids = pair.parts.map(|part| self.solid(part));
                        let block = parts[1].tile.map(|tile| self.solver.shapes.block(tile));
                        meet(pair, block, solids, near, meetings);
                    }
                }
                if !pair.is_solid {
                    let touch = &mut found[place].touch;
                    *touch = touch.or(overlap(meetings));
                    meetings.clear();
                }
                let bounces = parts.map(|part| self.solver.movers[part.mover].bounce);
                for meeting in &*meetings {
                    let objects = parts.map(|part| part.object);
                    let before = *own.get_or_insert_with(|| Grip::between(before, objects));
                    let new = Contact::new(parts, bounces, meeting, &self.live, before);
                    // Two tiles or two parts of a form can have the same corner.
                    if !contacts.iter().skip(first).any(|(_, other)| new.is_same(other)) {
                        contacts.push((at, new));
                    }
                }
                place += 1;
            }
        }
    }

    fn keep(&self, block: &mut Block) {
        let Block { found, contacts, grips, .. } = block;
        grips.clear();
        for (at, contact) in contacts {
            let found = &mut found[at.place];
            found.is_held = true;
            if contact.is_touch() {
                found.touch = found.touch.or(Some(contact.away));
            }
            grips.push(contact.grip(self.objects(at.pair)));
        }
    }

    /// The two objects of a pair.
    fn objects(&self, pair: u32) -> [EntityId; 2] {
        self.solver.pairs[pair].parts.map(|part| self.solver.parts[part].object)
    }
}

impl Work for Steps {
    fn stages(&self) -> &[u32] {
        &self.plan.counts
    }

    fn do_block(&self, stage: u32, block: u32) {
        let (task, first) = self.plan.tasks[stage];
        let (block, live) = (first + block, &self.live);
        let pins = |work: &mut dyn FnMut(&mut Pin)| {
            self.pins[block].open().iter_mut().for_each(|(_, pin)| work(pin));
        };
        let ropes = |work: &mut dyn FnMut(&mut Line)| {
            self.ropes[block].open().iter_mut().for_each(|(_, line)| work(line));
        };
        let contacts = |work: &mut dyn FnMut(&mut Contact)| {
            self.blocks[block].open().contacts.iter_mut().for_each(|(_, contact)| work(contact));
        };
        match task {
            Task::SpeedUp => {
                for mover in within(block, MOVERS, live.count()) {
                    live[mover].speed_up(&self.solver.movers[mover]);
                }
            }
            Task::Advance => {
                within(block, MOVERS, live.count()).for_each(|mover| live[mover].advance());
            }
            Task::Place => {
                let parts = within(block, PARTS, self.needed.count());
                parts.for_each(|at| self.place(self.needed[at]));
            }
            Task::Meet { is_first } => self.meet(&mut self.blocks[block].open(), is_first),
            Task::Keep => self.keep(&mut self.blocks[block].open()),
            Task::SwingBack => pins(&mut |pin| pin.swing_back(live)),
            Task::PushPinsAgain => pins(&mut |pin| pin.push_again(live)),
            Task::PushPins => pins(&mut |pin| pin.push(live, true)),
            Task::CalmPins => pins(&mut |pin| {
                pin.push(live, false);
                pin.weigh(live);
            }),
            Task::DropRopes => ropes(&mut |line| line.start(live)),
            Task::PullLinks => ropes(&mut |line| {
                if line.is_solid {
                    line.pull(live);
                }
            }),
            Task::PullRopes => ropes(&mut |line| {
                if !line.is_solid {
                    line.pull(live);
                }
            }),
            Task::MoveRopes => ropes(&mut |line| line.finish(live)),
            Task::PushAgain => contacts(&mut |contact| contact.push_again(live)),
            Task::Push => contacts(&mut |contact| contact.push(live, true)),
            Task::LookAhead => contacts(&mut |contact| contact.look_ahead(live)),
            Task::Calm => contacts(&mut |contact| contact.push(live, false)),
            Task::Bounce => contacts(&mut |contact| contact.bounce(live)),
        }
    }
}

impl Placed {
    fn new(part: &Part) -> Placed {
        let form = part.convex.as_ref().map(|form| Slot::new(form.clone()));
        // Tiles can stick out of their cells, though never as far as twice their size.
        let half = if part.tile.is_some() { part.half + part.half } else { part.half };
        let far = if part.is_round { half.x } else { half.length() };
        Placed { form, far, ..Placed::default() }
    }

    /// Whether two of them are so far apart that nothing of them can meet. Most pairs are, and
    /// this tells it much sooner than their forms.
    fn is_apart(&self, other: &Placed, near: Fine) -> bool {
        let way = self.center.get() - other.center.get();
        way.x.abs().max(way.y.abs()) > self.far + other.far + near
    }
}

impl Block {
    fn new(groups: Vec<Range<u32>>) -> Block {
        let found = groups.iter().cloned().flatten().map(|_| Found::default()).collect();
        let (contacts, grips, meetings) = (Vec::new(), Vec::new(), Vec::new());
        Block { groups, found, contacts, grips, meetings }
    }
}

impl Plan {
    /// `pins`, `ropes` and `pairs` have the number of blocks of each color.
    fn new(movers: u32, parts: u32, [pins, ropes, pairs]: [&[u32]; 3]) -> Plan {
        let movers = movers.div_ceil(MOVERS);
        let blocks = pairs.iter().sum();
        let mut plan = Plan { tasks: List::new(), counts: Vec::new() };
        for step in 0..STEPS {
            plan.add(Task::SpeedUp, movers);
            plan.add_colors(Task::DropRopes, ropes);
            plan.add_colors(Task::SwingBack, pins);
            plan.add(Task::Place, parts.div_ceil(PARTS));
            plan.add(Task::Meet { is_first: step == 0 }, blocks);
            plan.add_colors(Task::PushAgain, pairs);
            plan.add_colors(Task::PushPinsAgain, pins);
            for _ in 0..ROUNDS {
                plan.add_colors(Task::PushPins, pins);
                plan.add_colors(Task::Push, pairs);
                plan.add_colors(Task::PullLinks, ropes);
            }
            // Once is enough for a rope, which goes on by itself until it is exact.
            plan.add_colors(Task::PullRopes, ropes);
            plan.add(Task::LookAhead, blocks);
            plan.add(Task::Advance, movers);
            plan.add_colors(Task::MoveRopes, ropes);
            plan.add_colors(Task::CalmPins, pins);
            plan.add_colors(Task::Calm, pairs);
            plan.add_colors(Task::Bounce, pairs);
            plan.add(Task::Keep, blocks);
        }
        plan
    }

    /// A stage with all blocks at once, because none of them changes what another one reads.
    fn add(&mut self, task: Task, blocks: u32) {
        self.tasks.push((task, 0));
        self.counts.push(blocks);
    }

    /// A stage for each color.
    fn add_colors(&mut self, task: Task, colors: &[u32]) {
        let mut first = 0;
        for blocks in colors {
            self.tasks.push((task, first));
            self.counts.push(*blocks);
            first += blocks;
        }
    }
}

/// The numbers from the start of a block to its end, if each has `size` of `count` many.
fn within(block: u32, size: u32, count: u32) -> Range<u32> {
    block * size..((block + 1) * size).min(count)
}

/// Every part that is in a pair which moves.
fn needed_parts(solver: &Solver) -> List<u32> {
    let mut is_needed: List<bool> = solver.parts.iter().map(|_| false).collect();
    for part in solver.pairs.iter().filter(|pair| pair.can_move).flat_map(|pair| pair.parts) {
        is_needed[part] = true;
    }
    (0..).zip(is_needed.iter()).filter(|(_, is)| **is).map(|(part, _)| part).collect()
}

/// The movers out of these that can be pushed.
fn loose(solver: &Solver, movers: [u32; 2]) -> [Option<u32>; 2] {
    movers.map(|mover| Some(mover).filter(|mover| solver.movers[*mover].is_loose()))
}

fn pushed_ropes(solver: &Solver) -> impl Iterator<Item = (Range<u32>, [Option<u32>; 2])> {
    (0..).zip(solver.ropes.iter()).map(|(at, line)| (at..at + 1, loose(solver, line.movers())))
}

fn pushed_pins(solver: &Solver) -> impl Iterator<Item = (Range<u32>, [Option<u32>; 2])> {
    (0..).zip(solver.pins.iter()).map(|(at, pin)| (at..at + 1, loose(solver, pin.movers)))
}

/// Groups of pairs of the same two objects and movers, and what they push: two movers, or only
/// one if they are `against` something that nothing can push. Pairs that push different movers
/// (such as the points of a solid rope) go into groups of their own, so that the coloring sees
/// every mover a group pushes.
fn pushed_pairs(
    solver: &Solver,
    against: bool,
) -> impl Iterator<Item = (Range<u32>, [Option<u32>; 2])> {
    let ends = |pair: u32| solver.pairs[pair].parts.map(|part| &solver.parts[part]);
    let objects = move |pair: u32| ends(pair).map(|part| part.object);
    let movers = move |pair: u32| ends(pair).map(|part| part.mover);
    let mut pairs = (0..solver.pairs.count()).peekable();
    let groups = core::iter::from_fn(move || {
        let start = pairs.next()?;
        let mut end = start + 1;
        while pairs
            .next_if(|pair| objects(*pair) == objects(start) && movers(*pair) == movers(start))
            .is_some()
        {
            end += 1;
        }
        Some(start..end)
    });
    let pushed = move |group: &Range<u32>| loose(solver, movers(group.start));
    groups.map(move |group| (pushed(&group), group)).filter_map(move |(pushed, group)| {
        let is_wanted = match pushed {
            [None, None] => false,
            [Some(_), Some(_)] => !against,
            _ => against,
        };
        is_wanted.then_some((group, pushed))
    })
}
