//! The threads that wait for work.

use std::hint::spin_loop;
use std::ops::Range;
use std::panic::resume_unwind;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, Thread};

use crate::cores;
use crate::work::{Shared, Work, wait};

/// So often, a thread that is done looks for more work before it goes to sleep. This takes a few
/// hundredths of a millisecond. Who asks once often asks again right away, and waking all threads
/// takes about as long.
const LOOKS: u32 = 2000;

/// Work of any kind.
trait Help: Send + Sync {
    fn help(&self);
}

impl<W: Work> Help for Shared<W> {
    fn help(&self) {
        Shared::help(self);
    }
}

/// Where a thread finds what to do next.
type Order = Arc<Mutex<Option<Arc<dyn Help>>>>;

struct Hand {
    thread: Thread,
    order: Order,
}

/// Whoever has this lock has all threads for themselves.
static CREW: Mutex<Vec<Hand>> = Mutex::new(Vec::new());

/// Does all of the work, on up to this many threads, and gives it back. `threads` counts the one
/// that asks. The result is the same for any number.
///
/// # Panics
///
/// If a block panics, with what it said. The stages after it do not run any more.
pub fn run<W: Work>(work: W, threads: u32) -> W {
    let shared = Arc::new(Shared::new(work));
    let others = threads.min(cores()).saturating_sub(1);
    match CREW.try_lock() {
        Ok(mut crew) if others > 0 => share(&mut crew, others, &shared),
        _ => shared.help(),
    }
    // The lock is free again, so that a panic cannot spoil it.
    take_back(shared).end().unwrap_or_else(|panic| resume_unwind(panic))
}

fn share<W: Work>(crew: &mut Vec<Hand>, others: u32, shared: &Arc<Shared<W>>) {
    while crew.len() < others as usize {
        let Some(hand) = hire(crew.len()) else { break };
        crew.push(hand);
    }
    let hands = &crew[..crew.len().min(others as usize)];
    for hand in hands {
        *locked(&hand.order) = Some(shared.clone());
        hand.thread.unpark();
    }
    shared.help();
    // Nobody has to wait for a thread that never woke up in time.
    for hand in hands {
        locked(&hand.order).take();
    }
}

/// Nothing if the system has no thread left. Then there are fewer of them.
/// How the names of the helpers begin.
const NAME: &str = "lindworm-crew";

/// Whether this is one of the threads that the work is shared with. What a panic hook keeps for
/// each thread does not reach whoever asked for the work from there.
pub fn is_helper() -> bool {
    thread::current().name().is_some_and(|name| name.starts_with(NAME))
}

fn hire(number: usize) -> Option<Hand> {
    let order = Order::default();
    let own = order.clone();
    let builder = thread::Builder::new().name(format!("{NAME}-{number}"));
    let handle = builder.spawn(move || wait_for_work(&own)).ok()?;
    Some(Hand { thread: handle.thread().clone(), order })
}

fn wait_for_work(order: &Order) {
    let mut looks = 0;
    loop {
        let work = locked(order).take();
        if let Some(work) = work {
            work.help();
            looks = 0;
        } else if looks < LOOKS {
            looks += 1;
            spin_loop();
        } else {
            thread::park();
        }
    }
}

/// No panic ever spoils one of these, because nothing panics while it is locked.
fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits until everybody has let go of it, which is about to happen.
fn take_back<W>(mut shared: Arc<Shared<W>>) -> Shared<W> {
    let mut looks = 0;
    loop {
        match Arc::try_unwrap(shared) {
            Ok(shared) => return shared,
            Err(still) => shared = still,
        }
        wait(&mut looks);
    }
}

/// One stage of blocks that each have a result.
struct Each<D, T, F> {
    data: D,
    make: F,
    results: Vec<Mutex<Option<T>>>,
    stages: [u32; 1],
}

impl<D, T, F> Work for Each<D, T, F>
where
    D: Send + Sync + 'static,
    T: Send + 'static,
    F: Fn(&D, u32) -> T + Send + Sync + 'static,
{
    fn stages(&self) -> &[u32] {
        &self.stages
    }

    fn do_block(&self, _: u32, block: u32) {
        let result = (self.make)(&self.data, block);
        *locked(&self.results[block as usize]) = Some(result);
    }
}

/// Makes something out of each number below `blocks`, on up to this many threads. The results
/// are in the order of the numbers. `data` is what all of them read, and comes back as well.
///
/// # Panics
///
/// If `make` panics, with what it said.
pub fn each<D, T, F>(data: D, blocks: u32, threads: u32, make: F) -> (D, Vec<T>)
where
    D: Send + Sync + 'static,
    T: Send + 'static,
    F: Fn(&D, u32) -> T + Send + Sync + 'static,
{
    let results = (0..blocks).map(|_| Mutex::new(None)).collect();
    let Each { data, results, .. } = run(Each { data, make, results, stages: [blocks] }, threads);
    let result = |slot: Mutex<Option<T>>| {
        slot.into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .expect("every block stores a result")
    };
    (data, results.into_iter().map(result).collect())
}

/// Makes something out of `count` items in blocks of this `size`, on all cores if there are enough
/// of them. `make` gets the numbers of the items in a block, and the results are in the order of
/// the blocks. `data` is what all of them read, and comes back as well.
///
/// A block should take at least a hundredth of a millisecond, or waking a thread for it takes
/// longer than the block itself.
///
/// # Panics
///
/// If `make` panics, with what it said.
pub fn each_block<D, T, F>(data: D, count: u32, size: u32, make: F) -> (D, Vec<T>)
where
    D: Send + Sync + 'static,
    T: Send + 'static,
    F: Fn(&D, Range<u32>) -> T + Send + Sync + 'static,
{
    assert!(size > 0, "each_block needs a block size of at least 1");
    let blocks = count.div_ceil(size);
    each(data, blocks, blocks, move |data, block| {
        let start = block * size;
        make(data, start..count.min(start.saturating_add(size)))
    })
}
