//! Work comes out the same with any number of threads, and nothing waits forever.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use lindworm_crew::{Work, each, each_block, run, use_cores};

/// More than most computers have, so that threads also have to share cores.
const THREADS: [u32; 5] = [1, 2, 3, 8, 24];

/// Each block changes its own number, using its neighbor's one from the stage before.
struct Rows {
    stages: Vec<u32>,
    numbers: [Vec<AtomicU64>; 2],
}

impl Rows {
    fn new(stages: Vec<u32>, wide: u32) -> Rows {
        let numbers = [0, 1].map(|_| (0..wide).map(|at| AtomicU64::new(at.into())).collect());
        Rows { stages, numbers }
    }

    fn sum(&self) -> Vec<u64> {
        self.numbers.iter().flatten().map(|number| number.load(Ordering::Relaxed)).collect()
    }
}

impl Work for Rows {
    fn stages(&self) -> &[u32] {
        &self.stages
    }

    fn do_block(&self, stage: u32, block: u32) {
        let [from, to] = [stage % 2, (stage + 1) % 2].map(|row| &self.numbers[row as usize]);
        let neighbor = &from[(block as usize + 1) % from.len()];
        let number = neighbor.load(Ordering::Relaxed).wrapping_mul(31) + u64::from(stage);
        to[block as usize].store(number, Ordering::Relaxed);
    }
}

#[test]
fn each_stage_waits_for_the_one_before() {
    use_cores(24);
    // Also with stages that have nothing to do, at the start, at the end and in a row.
    let mut stages: Vec<u32> = (0..600).map(|stage| [0, 0, 7, 40, 1, 40][stage % 6]).collect();
    stages.extend([40, 0, 0]);
    let alone = run(Rows::new(stages.clone(), 40), 1).sum();
    for threads in THREADS.iter().cycle().take(60) {
        let together = run(Rows::new(stages.clone(), 40), *threads).sum();
        assert_eq!(together, alone, "with {threads} threads");
    }
}

#[test]
fn work_without_blocks_ends() {
    for stages in [vec![], vec![0], vec![0, 0, 0]] {
        run(Rows::new(stages, 1), 8);
    }
}

#[test]
fn results_are_in_their_order() {
    use_cores(24);
    for threads in THREADS {
        let (data, results) =
            each(vec![3u64; 500], 500, threads, |data, at| data[at as usize] * u64::from(at));
        assert_eq!(results, (0..500).map(|at| at * 3).collect::<Vec<u64>>());
        assert_eq!(data.len(), 500);
    }
}

#[test]
fn every_item_is_in_one_block() {
    use_cores(24);
    for count in [0, 1, 9, 10, 11, 1000] {
        let ((), blocks) = each_block((), count, 10, |(), items| items);
        assert_eq!(blocks.len() as u32, count.div_ceil(10));
        assert!(blocks.iter().all(|items| !items.is_empty() && items.len() <= 10));
        assert!(blocks.into_iter().flatten().eq(0..count), "{count} items");
    }
}

/// Of several blocks that panic, it is always the first one that says why.
#[test]
fn a_panic_reaches_whoever_asked() {
    use_cores(24);
    let _quiet = Quiet::new();
    for threads in THREADS.iter().cycle().take(100) {
        let work = || each((), 200, *threads, |(), at| assert!(at % 50 != 49, "block {at}"));
        let panic = catch_unwind(AssertUnwindSafe(work)).expect_err("it should have panicked");
        assert_eq!(panic.downcast_ref::<String>().unwrap(), "block 49");
        // Everything still works after it.
        assert_eq!(each((), 9, *threads, |(), at| at).1.len(), 9);
    }
}

/// While the threads are busy, others do their work alone. This also holds for a block that has
/// work to share itself.
#[test]
fn many_can_ask_at_once() {
    use_cores(24);
    let ask = |number: u64| {
        for _ in 0..200 {
            let (_, results) = each(number, 20, 8, |number, at| {
                let (_, inner) = each(*number, 3, 8, |number, at| number * u64::from(at));
                inner.iter().sum::<u64>() + u64::from(at)
            });
            assert_eq!(results.iter().sum::<u64>(), number * 60 + 190);
        }
    };
    thread::scope(|scope| {
        for number in 0..6 {
            scope.spawn(move || ask(number));
        }
    });
}

/// Keeps the panics that a test wants out of its output.
struct Quiet;

impl Quiet {
    fn new() -> Quiet {
        std::panic::set_hook(Box::new(|_| ()));
        Quiet
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        let _ = std::panic::take_hook();
    }
}
