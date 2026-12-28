//! Random play that goes on from states where something new happened.
//!
//! Random keys from the start of a game rarely get far. So the states in which the game
//! showed something new are kept, and play goes on from them with other random keys. What
//! counts as new comes from the world alone, so that a game has to do nothing for it.
//! Some mistakes need a lot of time and nothing else, so every fourth round goes on with
//! one long game.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use lindworm_sim::{Rng, Sim, StateHash, StateHasher};
use lindworm_world::{AnyTable, Blocks, EntityId, Kind, Pads, Project, RandomPlayer, Scene, Wish};

use crate::failure::{Failure, Wrong, step_and_check};
use crate::history::ROOM;
use crate::run_file::{ENGINE_VERSION, RunFile};
use crate::shorten::shorten;

/// Ticks that are played from a kept state.
const ROUND: u32 = 120;
/// One of so many rounds goes on with the long game.
const LONG_EVERY: u32 = 4;
/// Ticks from one look at the state to the next.
const LOOK_EVERY: u32 = 10;
/// The state of a large game has half a megabyte.
const MOST_STATES: usize = 200;
/// Where a component is only matters while this few objects have the same ones. The
/// places of a crowd would be new all the time.
const FEW: usize = 4;
/// Units of the side of a cell, to tell places apart.
const CELL: i32 = 2;

/// What [`explore`] got to see.
#[derive(Clone, Debug, Default)]
pub struct Explored {
    /// Every level that was open, in the order they were first reached.
    pub levels: Vec<String>,
}

/// Plays a game with random keys for this many ticks, to find what makes a rule panic or
/// a [check](lindworm_world::Check) of the game fail. It goes on from states where
/// something new happened: another level, object, place, value or sound. The same seed
/// does the same.
///
/// # Errors
///
/// The first thing that goes wrong, with a run that is as short as [`shorten`] can make
/// it.
pub fn explore<W: Project>(
    seed: u64,
    scenes: &Scene,
    ticks: u32,
) -> Result<Explored, Box<Failure>> {
    let mut search = Search::<W>::new(seed, scenes);
    let mut left = ticks;
    for round in 0.. {
        if left == 0 {
            break;
        }
        if let Err((pads, wrong)) = search.round(round % LONG_EVERY == 0, &mut left) {
            let ticks_before = pads.len() as u32;
            let run =
                RunFile { seed, scenes: scenes.clone(), pads, engine: ENGINE_VERSION.to_owned() };
            // Rules that use something outside of the world might not fail a second time.
            return Err(shorten::<W>(&run).unwrap_or_else(|| {
                Box::new(Failure { run, ticks_before, wrong, repeats: false })
            }));
        }
    }
    Ok(search.explored)
}

/// A state to go on from.
struct Kept<W> {
    sim: Sim<W>,
    /// Where its inputs end in [`Search::paths`].
    path: usize,
    /// How often play went on from here.
    chosen: u32,
}

/// Inputs that follow those of an earlier part. The first part has none.
struct Path {
    before: usize,
    pads: Vec<Pads>,
}

struct Search<W> {
    random: Rng,
    player: RandomPlayer,
    states: Vec<Kept<W>>,
    /// Where the long game is, until it quits.
    long: Option<(Sim<W>, usize)>,
    paths: Vec<Path>,
    /// Numbers for everything that was seen.
    seen: BTreeSet<u64>,
    explored: Explored,
}

impl<W: Project> Search<W> {
    fn new(seed: u64, scenes: &Scene) -> Search<W> {
        let first = Kept { sim: Sim::new(seed, scenes), path: 0, chosen: 0 };
        let mut search = Search {
            // Apart from the numbers of the game, which begin with the same seed.
            random: Rng::new(seed, 0xE8),
            player: RandomPlayer::new(seed, &scenes.actions),
            states: Vec::new(),
            long: None,
            paths: vec![Path { before: 0, pads: Vec::new() }],
            seen: BTreeSet::new(),
            explored: Explored::default(),
        };
        search.look(first.sim.game());
        search.states.push(first);
        search
    }

    /// The one that play went on from least, of a few. New ones come first.
    fn choose(&mut self) -> usize {
        let all = self.states.len() as u32;
        let few = [(); 4].map(|()| self.random.below(all) as usize);
        let states = &self.states;
        let least = few.into_iter().min_by_key(|at| (states[*at].chosen, Reverse(*at)));
        least.expect("there are 4")
    }

    /// Plays on from where the long game is, or else from a kept state. If something goes
    /// wrong, it fails with all inputs from the start.
    fn round(&mut self, is_long: bool, left: &mut u32) -> Result<(), (Vec<Pads>, Wrong)> {
        let (mut sim, mut path) = match self.long.take() {
            Some(long) if is_long => long,
            long => {
                self.long = long;
                let at = if is_long { 0 } else { self.choose() };
                self.states[at].chosen += 1;
                (self.states[at].sim.clone(), self.states[at].path)
            }
        };
        let mut pads = Vec::new();
        // In half of the rounds, everything is held longer, to get somewhere.
        let stretch = if self.random.below(2) == 0 { 1 } else { 4 };
        let mut now = Pads::default();
        for tick in 0..ROUND.min(*left) {
            if tick % stretch == 0 {
                now = self.player.press_for(sim.game().blocks().keys.places());
            }
            if !sim.game().blocks().keys.is_writing() {
                // Nothing reads it, and the inputs would only get longer.
                let first = now.first().with_letter(None);
                now = now.with_first(first);
            }
            pads.push(now.clone());
            *left -= 1;
            if let Some(wrong) = step_and_check(&mut sim, &now) {
                let mut all = self.inputs(path);
                all.append(&mut pads);
                return Err((all, wrong));
            }
            let world = sim.game();
            // A game that asked to quit is over.
            if world.blocks().keys.wish() == Some(&Wish::Quit) {
                return Ok(());
            }
            let has_sound = !world.soundscape().played.is_empty();
            if (tick % LOOK_EVERY == LOOK_EVERY - 1 || has_sound) && self.look(world) {
                path = self.add_path(path, &mut pads);
                self.keep(Kept { sim: sim.clone(), path, chosen: 0 });
            }
        }
        if is_long {
            let path = self.add_path(path, &mut pads);
            self.long = Some((sim, path));
        }
        Ok(())
    }

    /// Stores the inputs that came after `before`, and takes them out of the list.
    fn add_path(&mut self, before: usize, pads: &mut Vec<Pads>) -> usize {
        self.paths.push(Path { before, pads: std::mem::take(pads) });
        self.paths.len() - 1
    }

    /// Makes space by dropping the state that play went on from most, but never the
    /// start.
    fn keep(&mut self, state: Kept<W>) {
        let bytes = |state: &Kept<W>| state.sim.game().bytes();
        let has_room = |states: &[Kept<W>]| {
            states.len() < MOST_STATES
                && states.iter().map(bytes).sum::<u64>() + bytes(&state) <= ROOM
        };
        while self.states.len() > 1 && !has_room(&self.states) {
            let most =
                (1..self.states.len()).max_by_key(|at| (self.states[*at].chosen, Reverse(*at)));
            self.states.remove(most.expect("there are many"));
        }
        self.states.push(state);
    }

    /// All inputs from the start to the end of this part.
    fn inputs(&self, mut path: usize) -> Vec<Pads> {
        let mut parts = Vec::new();
        while path > 0 {
            parts.push(&self.paths[path].pads);
            path = self.paths[path].before;
        }
        parts.into_iter().rev().flatten().cloned().collect()
    }

    /// Notes what there is to see, and tells whether any of it is new.
    fn look(&mut self, world: &W) -> bool {
        let blocks = world.blocks();
        let level = blocks.objects.level().map_or("", |level| blocks.objects.name(level));
        if !level.is_empty() && !self.explored.levels.iter().any(|known| known == level) {
            self.explored.levels.push(level.to_owned());
        }
        let before = self.seen.len();
        for sound in world.soundscape().played {
            self.note(level, &sound.file, &[]);
        }
        self.look_at_objects(world, &blocks, level);
        self.seen.len() > before
    }

    fn look_at_objects(&mut self, world: &W, blocks: &Blocks, level: &str) {
        let tables = world.tables();
        // Which components each object has, as bits.
        let mut sets: Vec<(u64, EntityId)> = blocks
            .objects
            .iter()
            .map(|(id, _)| {
                let has = tables.iter().enumerate().filter(|(_, (_, table))| table.has(id));
                (has.fold(0, |set, (place, _)| set | 1 << (place % 64)), id)
            })
            .collect();
        sets.sort_unstable_by_key(|(set, id)| (*set, id.to_bits()));
        for same in sets.chunk_by(|a, b| a.0 == b.0) {
            let set = same[0].0.cast_signed();
            self.note(level, "count", &[set, coarse(same.len() as i32).into()]);
            if same.len() > FEW {
                continue;
            }
            for (_, id) in same {
                if blocks.place.has(*id) {
                    let position = blocks.objects.place(blocks.place, *id).position;
                    let [x, y] = [position.x, position.y].map(|part| part.floor() / CELL);
                    self.note(level, "place", &[set, x.into(), y.into()]);
                }
                for (place, (_, table)) in tables.iter().enumerate() {
                    self.look_at_values(blocks, level, (place as u32, *table), *id);
                }
            }
        }
    }

    /// Numbers, switches, choices and animations. Numbers that are far from 0 are only
    /// told apart roughly, so that a clock is not new all the time.
    fn look_at_values(
        &mut self,
        blocks: &Blocks,
        level: &str,
        (place, table): (u32, &dyn AnyTable),
        id: EntityId,
    ) {
        // Where objects are was noted as cells.
        if !table.has(id) || place == 0 {
            return;
        }
        for (number, field) in (0..).zip(table.fields()) {
            let is_telling = matches!(
                field.kind,
                Kind::Number
                    | Kind::Whole
                    | Kind::Switch
                    | Kind::Vector
                    | Kind::Angle
                    | Kind::Frames
                    | Kind::Choice(_)
                    | Kind::Hidden
            );
            if !is_telling {
                continue;
            }
            let Some(text) = table.read(id, field.name, blocks.objects) else { continue };
            for (part, word) in (0..).zip(text.split(' ')) {
                let at = [i64::from(place), number, part];
                let whole = word.split('.').next().unwrap_or_default().parse::<i32>();
                let Ok(value) = whole else {
                    self.note(level, word, &at);
                    continue;
                };
                let value = if field.kind == Kind::Angle { value / 45 } else { coarse(value) };
                self.note(level, "value", &[at[0], at[1], at[2], value.into()]);
            }
        }
    }

    fn note(&mut self, level: &str, what: &str, numbers: &[i64]) {
        let mut hasher = StateHasher::new();
        for text in [level, what] {
            hasher.write(text.as_bytes());
            // No name has this byte, so two texts never run together.
            hasher.write(&[0]);
        }
        numbers.iter().for_each(|number| number.hash_into(&mut hasher));
        self.seen.insert(hasher.finish());
    }
}

/// Small numbers as they are, and others by how many digits they have in base 2.
fn coarse(value: i32) -> i32 {
    match value.unsigned_abs() {
        0..=8 => value,
        far => value.signum() * (8 + far.ilog2() as i32),
    }
}
