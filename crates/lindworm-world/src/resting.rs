//! Things far from all players rest, so that a large world costs little time.
//!
//! Everything within some screens of what the cameras show goes on as usual. All else stands
//! still: rules do not see it, its time does not go on, and physics leaves it alone. Objects
//! inside of something that can rest go along with it. All of this follows from the state, so it
//! is the same on every computer.

use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_derive::{Choice, Component};
use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Table, Vec2, fx};

use crate::view::{Cameras, View};
use crate::{Blocks, Path};

/// What an object does far from all players.
#[derive(Choice, Default, Debug)]
pub enum WhenFar {
    /// What the settings of the game say.
    #[default]
    AsGame,
    /// It stands still. Rules do not see it, and its time does not go on.
    Rests,
    /// It goes on as if a player were there.
    Runs,
    /// Rules see it every few ticks, and physics leaves it alone.
    RunsSlower,
}

/// How an object behaves far from all players, where it differs from the rest of the game.
#[derive(Component, Debug)]
pub struct Far {
    /// What it does there.
    pub does: WhenFar,
    /// For `RunsSlower`: rules see it every so many ticks. There are 60 in a second.
    #[default(10)]
    pub every: i32,
    /// Whether time goes on for it while it rests, as for a plant that grows. Rules ask
    /// `world.passed(id)` how many ticks went by.
    pub counts_time: bool,
    /// How far around it the world stays awake, as around a camera. 0 for not at all.
    pub keeps_awake: Fx,
    /// In a level that is loaded in regions: it does not leave with its region.
    pub always_loaded: bool,
}

/// Each thing is looked at again every so many ticks, so that a large world costs little. It
/// wakes at most this much later, screens away from where anybody looks.
const TURNS: u32 = 8;

/// Who rests. One bit for each place in the pool of objects.
#[derive(Clone, Default)]
pub struct Resting {
    /// Physics leaves these alone.
    far: Arc<Vec<u64>>,
    /// Of those, the ones for which time stands still. The others count it or run slower.
    stops: Vec<u64>,
    /// How often rules see those that run slower.
    slow: Table<u32>,
    /// Rules do not see these in this tick.
    unseen: Arc<Vec<u64>>,
    /// Time stands still for these in this tick.
    stopped: Arc<Vec<u64>>,
    /// These were far in the last tick and are not any more.
    woken: Vec<u64>,
    /// What was new already when all of this was worked out.
    known: Vec<EntityId>,
    /// For what counts time or runs slower: the last tick in which rules saw it.
    seen: Table<u32>,
    /// Far bodies that something hit, in the order of the objects. They go on until they lie
    /// still.
    roused: Vec<EntityId>,
}

impl Resting {
    /// Whether nothing rests and nothing is left over from resting.
    pub fn is_idle(&self) -> bool {
        let is_clear = self.far.iter().all(|word| *word == 0);
        is_clear && self.seen.places() == 0 && self.roused.is_empty()
    }

    /// Whether physics leaves it alone, because it is far from all players.
    pub fn is_far(&self, id: EntityId) -> bool {
        has(&self.far, id)
    }

    /// The places in the pool of what was far in the last tick and is not any more.
    pub(crate) fn woken(&self) -> impl Iterator<Item = u32> {
        let words = self.woken.iter().zip((0_u32..).step_by(64)).filter(|(word, _)| **word != 0);
        words.flat_map(|(word, first)| {
            (0..64).filter(move |bit| word & (1 << bit) != 0).map(move |bit| first + bit)
        })
    }

    /// Whether a rope from `object` to `to` rests: it is far from all players, with what it
    /// hangs on.
    pub fn rests_rope(&self, object: EntityId, to: Option<EntityId>) -> bool {
        self.is_far(object) && to.is_none_or(|to| self.is_far(to))
    }

    /// Whether rules see it in this tick.
    pub fn is_unseen(&self, id: EntityId) -> bool {
        has(&self.unseen, id)
    }

    /// How many ticks went by since rules saw it, 1 for what they see all the time.
    pub fn passed(&self, id: EntityId, tick: u32) -> u32 {
        self.seen.get(id).map_or(1, |seen| tick.saturating_sub(*seen).max(1))
    }

    /// The places that loops in rules leave out.
    pub(crate) fn unseen(&self) -> Option<Arc<Vec<u64>>> {
        some(&self.unseen)
    }

    /// The places that time leaves alone.
    pub(crate) fn stopped(&self) -> Option<Arc<Vec<u64>>> {
        some(&self.stopped)
    }

    /// The places that walkers and followers leave alone: those that time leaves alone, and
    /// bodies far away, which physics does not move even where time goes on. `bodies` marks
    /// who has one.
    pub(crate) fn unmoved(&self, bodies: &[u64]) -> Option<Arc<Vec<u64>>> {
        if !self.far.iter().zip(bodies).any(|(far, bodies)| far & bodies != 0) {
            return self.stopped();
        }
        let words = self.far.iter().enumerate().map(|(at, far)| {
            let stopped = self.stopped.get(at).copied().unwrap_or(0);
            far & bodies.get(at).copied().unwrap_or(0) | stopped
        });
        Some(Arc::new(words.collect()))
    }

    /// These are new in this tick. One may have the place of something that rested and is gone.
    pub(crate) fn forget(&mut self, new: &[EntityId]) {
        let new = new.iter().copied().filter(|id| self.known.binary_search(id).is_err());
        let new: Vec<EntityId> = new.collect();
        self.wake_up(&new);
    }

    /// Something hit these far bodies.
    pub(crate) fn rouse(&mut self, bodies: &[EntityId]) {
        for id in bodies {
            if let Err(place) = self.roused.binary_search(id) {
                self.roused.insert(place, *id);
            }
        }
        self.wake_up(bodies);
    }

    /// From now on, these are like all that never rested.
    fn wake_up(&mut self, ids: &[EntityId]) {
        if !ids.iter().any(|id| self.is_far(*id)) {
            return;
        }
        let far = Arc::make_mut(&mut self.far);
        let (unseen, stopped) = (Arc::make_mut(&mut self.unseen), Arc::make_mut(&mut self.stopped));
        for id in ids {
            for marks in [&mut *far, &mut self.stops, &mut *unseen, &mut *stopped] {
                unmark(marks, *id);
            }
            self.slow.remove(*id);
        }
    }

    /// It lies still again.
    pub(crate) fn calm_down(&mut self, id: EntityId) {
        if let Ok(place) = self.roused.binary_search(&id) {
            self.roused.remove(place);
        }
    }

    pub(crate) fn is_roused(&self, id: EntityId) -> bool {
        self.roused.binary_search(&id).is_ok()
    }
}

impl StateHash for Resting {
    fn hash_into(&self, hasher: &mut StateHasher) {
        // The others follow from the state at the start of each tick.
        let Resting { far, stops, slow, unseen: _, stopped: _, woken: _, known: _, seen, roused } =
            self;
        for marks in [far.as_slice(), stops.as_slice()] {
            for (word, number) in marks.iter().zip(0_u32..).filter(|(word, _)| **word != 0) {
                number.hash_into(hasher);
                word.hash_into(hasher);
            }
        }
        slow.hash_into(hasher);
        seen.hash_into(hasher);
        roused.hash_into(hasher);
    }
}

fn some(marks: &Arc<Vec<u64>>) -> Option<Arc<Vec<u64>>> {
    marks.iter().any(|word| *word != 0).then(|| marks.clone())
}

/// The word and the bit for the place of an object in the pool.
#[expect(clippy::disallowed_types, reason = "turns a u32 index into a place in a list")]
pub(crate) fn place_of(id: EntityId) -> (usize, u64) {
    (id.index() as usize / 64, 1 << (id.index() % 64))
}

fn has(marks: &[u64], id: EntityId) -> bool {
    let (word, bit) = place_of(id);
    marks.get(word).is_some_and(|word| word & bit != 0)
}

fn mark(marks: &mut [u64], id: EntityId) {
    let (word, bit) = place_of(id);
    if let Some(word) = marks.get_mut(word) {
        *word |= bit;
    }
}

fn unmark(marks: &mut [u64], id: EntityId) {
    let (word, bit) = place_of(id);
    if let Some(word) = marks.get_mut(word) {
        *word &= !bit;
    }
}

/// A part of the world that is awake.
#[derive(Clone, Copy)]
struct Area {
    low: Vec2,
    high: Vec2,
}

impl Area {
    fn around(center: Vec2, half: Vec2) -> Area {
        let low = Vec2::new(center.x.saturating_sub(half.x), center.y.saturating_sub(half.y));
        let high = Vec2::new(center.x.saturating_add(half.x), center.y.saturating_add(half.y));
        Area { low, high }
    }

    /// Whether something that reaches this far from its middle is partly inside.
    fn meets(&self, center: Vec2, reach: Fx) -> bool {
        let within = |value: Fx, low: Fx, high: Fx| {
            value.saturating_add(reach) >= low && value.saturating_sub(reach) <= high
        };
        within(center.x, self.low.x, self.high.x) && within(center.y, self.low.y, self.high.y)
    }
}

/// What is awake: where a resting thing wakes, and where one that is awake stays so. The second
/// is a little larger, so that nothing at the edge goes to and fro.
#[derive(Default)]
struct Awake {
    wakes: Vec<Area>,
    stays: Vec<Area>,
}

/// The width of a screen for each unit of its height. What rests never follows from the shape
/// of the window.
const WIDE: Fx = Fx::ratio(16, 9);

impl Awake {
    fn add(&mut self, center: Vec2, half: Vec2, extra: Vec2) {
        self.wakes.push(Area::around(center, half));
        let half = Vec2::new(half.x.saturating_add(extra.x), half.y.saturating_add(extra.y));
        self.stays.push(Area::around(center, half));
    }

    /// Around all that players look at, and around what keeps the world awake.
    fn of(blocks: &Blocks) -> Awake {
        let mut awake = Awake::default();
        let screens = blocks.game.far_screens.max(Fx::ZERO);
        let views = Cameras::of(blocks).views();
        for view in views.iter().filter(|view| !view.is_small) {
            let high = view.height.max(Fx::ZERO);
            let wide = high.saturating_mul(WIDE);
            let reach = |side: Fx| {
                side.saturating_mul(fx!(0.5)).saturating_add(side.saturating_mul(screens))
            };
            let extra = Vec2::new(wide, high) * fx!(0.25);
            let half = Vec2::new(reach(wide), reach(high));
            for center in centers(blocks, view) {
                awake.add(center, half, extra);
            }
        }
        for (id, far) in blocks.far.iter_all().filter(|(_, far)| far.keeps_awake > Fx::ZERO) {
            let center = blocks.objects.place(blocks.place, id).position;
            let half = Vec2::new(far.keeps_awake, far.keeps_awake);
            awake.add(center, half, half * fx!(0.25));
        }
        awake
    }
}

/// The boxes around all that is awake, and around what runs far away, for what has to be
/// loaded there.
pub(crate) fn areas(blocks: &Blocks) -> Vec<(Vec2, Vec2)> {
    let awake = Awake::of(blocks);
    let mut areas: Vec<(Vec2, Vec2)> =
        awake.wakes.iter().map(|area| (area.low, area.high)).collect();
    let runs = blocks.far.iter_all().filter(|(_, far)| far.does == WhenFar::Runs);
    let places = runs.map(|(id, _)| blocks.objects.place(blocks.place, id).position);
    areas.extend(places.map(|position| (position, position)));
    areas
}

/// Where a camera is, and what it goes after. It may lag far behind that.
fn centers(blocks: &Blocks, view: &View) -> impl Iterator<Item = Vec2> {
    let camera = view.camera.and_then(|id| blocks.camera.get(id));
    let followed = camera.and_then(|camera| camera.follow);
    let followed = followed.filter(|id| blocks.objects.get(*id).is_some());
    let followed = followed.map(|id| blocks.objects.place(blocks.place, id).position);
    core::iter::once(view.center).chain(followed)
}

/// Finds out who rests in the tick that begins. `restable` marks all that has something to see or
/// to touch.
pub(crate) fn look(blocks: &Blocks, restable: &[u64]) -> Resting {
    let before = blocks.resting;
    let game = blocks.game;
    let is_wanted = !matches!(game.far, WhenFar::AsGame | WhenFar::Runs);
    if !is_wanted && blocks.far.iter_all().next().is_none() {
        return Resting { woken: before.far.to_vec(), ..Resting::default() };
    }
    let words = blocks.objects.places().div_ceil(64);
    // What is gone or has nothing to see any more is forgotten.
    let kept = |marks: &[u64]| {
        let marks = marks.iter().copied().chain(core::iter::repeat(0));
        let restable = restable.iter().copied().chain(core::iter::repeat(0));
        let both = marks.zip(restable).map(|(marks, restable)| marks & restable);
        (0..words).zip(both).map(|(_, word)| word).collect::<Vec<u64>>()
    };
    // In the order of their numbers, because thousands can be new in one tick, and every
    // system looks each of them up.
    let mut known = blocks.objects.new_ones().to_vec();
    known.sort();
    let mut now = Resting {
        stops: kept(&before.stops),
        slow: before.slow.clone(),
        known,
        seen: before.seen.clone(),
        roused: before.roused.clone(),
        ..Resting::default()
    };
    let mut far = kept(&before.far);
    decide(blocks, restable, &mut far, &mut now);
    now.roused.retain(|id| blocks.objects.get(*id).is_some());
    now.slow.retain(|id| has(&far, id));
    let still_far = far.iter().copied().chain(core::iter::repeat(0));
    now.woken = before.far.iter().zip(still_far).map(|(before, far)| before & !far).collect();
    let mut unseen = far.clone();
    for (id, every) in now.slow.iter() {
        if blocks.tick.wrapping_add(id.index()).is_multiple_of(*every) {
            unmark(&mut unseen, id);
        }
    }
    let stopped = far.iter().zip(&now.stops).map(|(far, stops)| far & stops).collect();
    remember(blocks, &unseen, &far, &mut now);
    (now.far, now.unseen, now.stopped) = (Arc::new(far), Arc::new(unseen), Arc::new(stopped));
    now
}

/// Looks again at those whose turn it is, and in the first tick at all.
fn decide(blocks: &Blocks, restable: &[u64], far: &mut [u64], now: &mut Resting) {
    let is_first = blocks.resting.far.is_empty();
    let turn = blocks.tick % TURNS;
    let mut group = Vec::new();
    for (id, _) in blocks.objects.iter() {
        if !has(restable, id) {
            continue;
        }
        // All of a group have the turn of its head.
        let head = head_of(blocks, restable, id);
        if (is_first || head.index() % TURNS == turn) && !is_on_screen(blocks, id) {
            group.push((id, head));
        }
    }
    let near = near_groups(blocks, &group, far.iter().map(|_| 0).collect());
    for (id, head) in group {
        let settings = settings_of(blocks, head).filter(|_| !has(&near, head));
        unmark(&mut now.stops, id);
        now.slow.remove(id);
        let Some(settings) = settings else {
            unmark(far, id);
            continue;
        };
        mark(far, id);
        if let Some(every) = settings.every {
            now.slow.set(id, every);
        } else if !settings.counts_time {
            mark(&mut now.stops, id);
        }
    }
}

/// Marks the head of each group of which any part is near, or was hit and goes on.
fn near_groups(blocks: &Blocks, group: &[(EntityId, EntityId)], mut near: Vec<u64>) -> Vec<u64> {
    let before = blocks.resting;
    let awake = Awake::of(blocks);
    for (id, head) in group.iter().copied() {
        if has(&near, head) {
            continue;
        }
        let center = blocks.objects.place(blocks.place, id).position;
        let areas = if before.is_far(id) { &awake.wakes } else { &awake.stays };
        let is_in = |reach: Fx| areas.iter().any(|area| area.meets(center, reach));
        // Most are decided without asking how large they are.
        if before.is_roused(id) || is_in(Fx::ZERO) || is_in(reach_of(blocks, id)) {
            mark(&mut near, head);
        }
    }
    near
}

/// Notes when rules last saw what counts time or runs slower.
fn remember(blocks: &Blocks, unseen: &[u64], far: &[u64], now: &mut Resting) {
    let before = blocks.resting;
    let tick = blocks.tick;
    // Those that are left out from now on. Time stands still for the others, so they do not count.
    let words = (0..).step_by(64).zip(unseen).zip(&now.stops).enumerate();
    let newly = words.flat_map(|(number, ((first, unseen), stops))| {
        let seen_before = before.unseen.get(number).copied().unwrap_or(0);
        let bits = unseen & !stops & !seen_before;
        (0..64).filter(move |bit| bits & (1 << bit) != 0).map(move |bit| first + bit)
    });
    let newly = newly.filter_map(|index| blocks.objects.at_index(index).map(|(id, _)| id));
    let ids: Vec<EntityId> = now.seen.ids().into_iter().chain(newly).collect();
    for id in ids {
        if blocks.objects.get(id).is_none() {
            now.seen.remove(id);
            continue;
        }
        // It was seen in the last tick, unless it was left out there.
        let was_seen = !before.is_unseen(id);
        let kept = now.seen.get(id).copied();
        let last = if was_seen { tick.checked_sub(1) } else { kept };
        // Once it is awake again, and rules have heard of the gap, there is nothing to keep.
        let is_done = !has(far, id) && was_seen;
        match last.filter(|_| !is_done) {
            Some(last) => now.seen.set(id, last),
            None => _ = now.seen.remove(id),
        }
    }
}

/// Whether it is inside of something whose place is on the screen and not in the world, such as
/// a button of a menu or a picture that is held by a camera. That never rests.
pub(crate) fn is_on_screen(blocks: &Blocks, id: EntityId) -> bool {
    let holds = |around| {
        blocks.overlay.has(around) || blocks.camera.has(around) || blocks.backdrop.has(around)
    };
    blocks.objects.parents(id).any(holds)
}

/// The outermost object around this one that can rest as well, or else itself. It and all
/// inside of it rest together, and are awake if any of them is near. A folder of many things is not one of those, because it has nothing to see.
fn head_of(blocks: &Blocks, restable: &[u64], id: EntityId) -> EntityId {
    let around = blocks.objects.parents(id).filter(|around| has(restable, *around));
    around.last().unwrap_or(id)
}

struct Settings {
    /// How often rules see it far away, if at all.
    every: Option<u32>,
    counts_time: bool,
}

/// How an object behaves far away, or nothing if it goes on there.
fn settings_of(blocks: &Blocks, id: EntityId) -> Option<Settings> {
    let own = blocks.far.get(id);
    let does = own.map_or(WhenFar::AsGame, |far| far.does);
    let (does, every) = match does {
        WhenFar::AsGame => (blocks.game.far, blocks.game.far_every),
        does => (does, own.map_or(blocks.game.far_every, |far| far.every)),
    };
    let counts_time = own.is_some_and(|far| far.counts_time);
    match does {
        WhenFar::AsGame | WhenFar::Runs => None,
        WhenFar::Rests => Some(Settings { every: None, counts_time }),
        WhenFar::RunsSlower => {
            Some(Settings { every: Some(u32::try_from(every).unwrap_or(1).max(1)), counts_time })
        }
    }
}

/// How far an object reaches from its middle, at least.
fn reach_of(blocks: &Blocks, id: EntityId) -> Fx {
    let longer = |size: Vec2| size.x.abs().max(size.y.abs());
    let shape = blocks.shape.get(id).map(|shape| longer(shape.size));
    let sprite = blocks.sprite.get(id).map(|sprite| longer(sprite.size));
    let collider = blocks.collider.get(id);
    let collider = collider.map(|it| longer(it.size).saturating_add(longer(it.offset)));
    let line = blocks.line.get(id).map(|line| furthest(&line.points));
    let own = [shape, sprite, collider, line].into_iter().flatten().max();
    let scale = blocks.place.get(id).map_or(Fx::ONE, |place| longer(place.scale));
    own.unwrap_or(Fx::ONE).saturating_mul(scale.max(Fx::ONE))
}

fn furthest(points: &Path) -> Fx {
    let longer = |point: Vec2| point.x.abs().max(point.y.abs());
    points.iter().map(longer).max().unwrap_or(Fx::ZERO)
}
