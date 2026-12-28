//! Lead 2: the cost of `Before::follow` (the generated `World::follow`, and with it
//! `Table::follow` and `Pool::follow` in `lindworm-sim/src/storage.rs`).
//!
//! Two measurements:
//!
//! 1. World level: a world with an explicit entity capacity, 0 or 20 filled dummy
//!    component tables, and a tick that changes nothing or half of the rows.
//!    `before.follow(&mut sim)` is timed around `sim.step`, as in `tools/bench`.
//! 2. Table level: `Table::follow` directly, at capacities 1k, 100k and 1M, with
//!    changes none (only the capacity/64 `filled` bitmap and the change bits are
//!    touched), half (half of the rows are cloned) and all (nobody knows what
//!    changed, so every row is cloned). Values are `u64` (copying allocates nothing)
//!    and `Box<str>` (every cloned row asks for memory), which separates the bitmap
//!    copying from the changed-row copying with numbers, not code reading.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

use lindworm_sim::{EntityId, Pool, Watch};
use lindworm_world::{
    Before, Camera, Component, Field, Objects, Pad, Place, Scene, Sim, StateHash, StateHasher, Table,
    fx,
};
use measure_leads::Step;
use measure_leads::counting::Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

/// A dummy component with one small field, so that a table of it has only the
/// fixed costs of a table: the rows, the `filled` bitmap and the watchers.
macro_rules! dummy {
    ($name:ident) => {
        #[derive(Clone, Default)]
        pub struct $name {
            pub value: u32,
        }

        impl StateHash for $name {
            fn hash_into(&self, hasher: &mut StateHasher) {
                self.value.hash_into(hasher);
            }
        }

        impl Component for $name {
            const DOC: &'static str = "A dummy component, only for measurement.";
            const FIELDS: &'static [Field] = &[];

            fn read(&self, _: &str, _: &Objects) -> Option<String> {
                None
            }

            fn write(&mut self, _: &str, _: &str, _: &Objects) -> Result<(), String> {
                Err("a dummy has no fields".into())
            }
        }
    };
}

dummy!(Dummy00);
dummy!(Dummy01);
dummy!(Dummy02);
dummy!(Dummy03);
dummy!(Dummy04);
dummy!(Dummy05);
dummy!(Dummy06);
dummy!(Dummy07);
dummy!(Dummy08);
dummy!(Dummy09);
dummy!(Dummy10);
dummy!(Dummy11);
dummy!(Dummy12);
dummy!(Dummy13);
dummy!(Dummy14);
dummy!(Dummy15);
dummy!(Dummy16);
dummy!(Dummy17);
dummy!(Dummy18);
dummy!(Dummy19);

lindworm_world::project! {
    components {
        dummy00: Dummy00,
        dummy01: Dummy01,
        dummy02: Dummy02,
        dummy03: Dummy03,
        dummy04: Dummy04,
        dummy05: Dummy05,
        dummy06: Dummy06,
        dummy07: Dummy07,
        dummy08: Dummy08,
        dummy09: Dummy09,
        dummy10: Dummy10,
        dummy11: Dummy11,
        dummy12: Dummy12,
        dummy13: Dummy13,
        dummy14: Dummy14,
        dummy15: Dummy15,
        dummy16: Dummy16,
        dummy17: Dummy17,
        dummy18: Dummy18,
        dummy19: Dummy19,
    }
    systems { set_up, change }
}

#[derive(Clone, Copy)]
struct Config {
    name: &'static str,
    /// Entities in the world, and so the capacity of every filled table.
    entities: u32,
    /// How many of the 20 dummy tables are filled to that capacity.
    tables: u32,
    /// Whether the tick changes half of the rows of every filled table.
    half: bool,
}

fn configs() -> &'static [Config] {
    static CONFIGS: OnceLock<Vec<Config>> = OnceLock::new();
    CONFIGS.get_or_init(|| {
        let mut all = Vec::new();
        for (entities, e) in [(1_000, "1k"), (100_000, "100k")] {
            for tables in [0, 20] {
                for half in [false, true] {
                    let name = Box::leak(
                        format!("e{e}-t{tables}-{}", if half { "half" } else { "none" })
                            .into_boxed_str(),
                    ) as &'static str;
                    all.push(Config { name, entities, tables, half });
                }
            }
        }
        all
    })
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

fn current() -> Config {
    configs()[CURRENT.load(Relaxed)]
}

/// Makes the objects and fills the dummy tables in the first tick.
fn set_up(world: &mut World) {
    if world.objects.iter().next().is_some() {
        return;
    }
    let cfg = current();
    let camera = world.objects.add("Camera");
    world.place.set(camera, Place::default());
    world.camera.set(camera, Camera::default());
    let ids: Vec<EntityId> = (0..cfg.entities)
        .map(|_| {
            let id = world.objects.add("Thing");
            world.place.set(id, Place::default());
            id
        })
        .collect();
    macro_rules! fill {
        ($($table:ident : $number:expr),*) => {$(
            if $number < cfg.tables {
                for id in &ids {
                    world.$table.set(*id, Default::default());
                }
            }
        )*};
    }
    fill! {
        dummy00: 0, dummy01: 1, dummy02: 2, dummy03: 3, dummy04: 4,
        dummy05: 5, dummy06: 6, dummy07: 7, dummy08: 8, dummy09: 9,
        dummy10: 10, dummy11: 11, dummy12: 12, dummy13: 13, dummy14: 14,
        dummy15: 15, dummy16: 16, dummy17: 17, dummy18: 18, dummy19: 19
    }
}

/// Changes half of the rows of every filled table, each noted for its own place,
/// so that `follow` knows what to copy.
fn change(world: &mut World) {
    let cfg = current();
    if !cfg.half {
        return;
    }
    let ids: Vec<EntityId> = world.objects.iter().map(|(id, _)| id).step_by(2).collect();
    for id in &ids {
        world.place[*id].position.x += fx!(0.05);
    }
    macro_rules! change_dummies {
        ($($table:ident),*) => {$(
            for id in &ids {
                if let Some(it) = world.$table.get_mut(*id) {
                    it.value += 1;
                }
            }
        )*};
    }
    change_dummies! {
        dummy00, dummy01, dummy02, dummy03, dummy04, dummy05, dummy06, dummy07,
        dummy08, dummy09, dummy10, dummy11, dummy12, dummy13, dummy14, dummy15,
        dummy16, dummy17, dummy18, dummy19
    }
}

const WARM_UP: u32 = 10;
const TICKS: u32 = 60;
const ROUNDS: u32 = 3;

fn measure(index: usize, cfg: Config) {
    CURRENT.store(index, Relaxed);
    let scene = Scene::default();
    let mut sim = Sim::<World>::new(1, &scene);
    sim.step(&[Pad::default()]);
    let mut before = Before::new(&mut sim);
    let (mut follow, mut tick) = (Step::new("follow"), Step::new("tick"));
    for number in 0..WARM_UP + TICKS {
        let measured = number >= WARM_UP;
        follow.run(measured, || before.follow(&mut sim));
        tick.run(measured, || sim.step(&[Pad::default()]));
    }
    let world = sim.game();
    let objects = world.objects.iter_all().count();
    let dummy_rows = if cfg.tables > 0 { world.dummy00.places() } else { 0 };
    let dummy_filled = if cfg.tables > 0 { world.dummy00.filled().len() } else { 0 };
    println!(
        "{} entities={} objects={objects} place_rows={} place_filled_words={} dummy00_rows={} dummy00_filled_words={} filled_tables={}",
        cfg.name,
        cfg.entities,
        world.place.places(),
        world.place.filled().len(),
        dummy_rows,
        dummy_filled,
        cfg.tables
    );
    println!("{}", follow.report());
    println!("{}", tick.report());
}

/// `Table::follow` directly, with the changes made before each timed follow.
/// `make` makes the value of a row, `tag` says which case is measured.
fn micro<C: Clone>(kind: &str, cap: u32, make: impl Fn(u32) -> C) {
    let mut pool = Pool::new();
    let ids: Vec<EntityId> = (0..cap).map(|number| pool.add(number)).collect();
    let mut now: Table<C> = Table::new();
    for (number, id) in ids.iter().enumerate() {
        now.set(*id, make(number as u32));
    }
    let watch = Watch::default();
    now.watch(&watch);
    let mut before: Table<C> = Table::new();
    // The first follow copies everything; it is the warm-up, not a measurement.
    before.follow(&mut now, &watch);
    let cases = ["none", "half", "all"];
    let mut steps = cases.map(|case| Step::new(Box::leak(format!("{kind}-cap{cap}-{case}").into_boxed_str())));
    const REPS: u32 = 5;
    for _ in 0..REPS {
        for (case, step) in cases.iter().zip(&mut steps) {
            match *case {
                "none" => {}
                "half" => {
                    for id in ids.iter().step_by(2) {
                        now.set(*id, make(0));
                    }
                }
                _ => {
                    // Nobody knows what changed: every row may have.
                    let _ = now.iter_mut();
                }
            }
            step.run(true, || before.follow(&mut now, &watch));
        }
    }
    for step in &steps {
        println!("{}", step.report());
    }
}

fn main() {
    println!(
        "follow lead, world level: follow = before.follow(&mut sim) around sim.step, {WARM_UP} warm-up + {TICKS} measured ticks, {ROUNDS} alternating rounds"
    );
    for round in 0..ROUNDS {
        for (index, cfg) in configs().iter().enumerate() {
            println!("--- round {} ---", round + 1);
            measure(index, *cfg);
        }
    }
    println!("follow lead, table level: Table::follow directly, 5 alternating repetitions per case");
    for cap in [1_000, 100_000, 1_000_000] {
        micro("u64", cap, |number| u64::from(number).wrapping_mul(2_654_435_761));
        micro("boxstr", cap, |number| {
            format!("value-{number}-abcdefgh").into_boxed_str()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the setup of one config, follows once, and steps once more.
    fn followed(index: usize) -> (Sim<World>, Before<World>) {
        CURRENT.store(index, Relaxed);
        let scene = Scene::default();
        let mut sim = Sim::<World>::new(1, &scene);
        sim.step(&[Pad::default()]);
        let mut before = Before::new(&mut sim);
        sim.step(&[Pad::default()]);
        before.follow(&mut sim);
        (sim, before)
    }

    #[test]
    fn follow_makes_the_before_hash_equal_after_changes() {
        // e1k-t20-half: half of every filled table changes in the tick.
        let (sim, before) = followed(3);
        assert_eq!(before.sim().hash(), sim.hash());
        assert_eq!(before.sim().tick(), sim.tick());
    }

    #[test]
    fn follow_makes_the_before_hash_equal_without_changes() {
        // e1k-t20-none.
        let (sim, before) = followed(2);
        assert_eq!(before.sim().hash(), sim.hash());
    }

    #[test]
    fn a_followed_table_holds_the_same_rows_as_its_source() {
        let mut pool = Pool::new();
        let ids: Vec<EntityId> = (0..100).map(|number| pool.add(number)).collect();
        let mut now: Table<u64> = Table::new();
        for (number, id) in ids.iter().enumerate() {
            now.set(*id, number as u64);
        }
        let watch = Watch::default();
        now.watch(&watch);
        let mut before: Table<u64> = Table::new();
        before.follow(&mut now, &watch);
        // Half of the rows change, then everything may have changed.
        for id in ids.iter().step_by(2) {
            now.set(*id, 7);
        }
        before.follow(&mut now, &watch);
        let _ = now.iter_mut();
        before.follow(&mut now, &watch);
        let same = before
            .iter_all()
            .zip(now.iter_all())
            .all(|((a, x), (b, y))| a == b && x == y);
        assert!(same);
        assert_eq!(before.iter_all().count(), now.iter_all().count());
    }
}
