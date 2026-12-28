//! How several threads get through one piece of work together.

use std::any::Any;
use std::hint::spin_loop;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread::yield_now;

/// For so many looks, a thread that has to wait keeps its core. Stages are short, and going to
/// sleep would take longer than most of them.
const LOOKS: u32 = 2000;

/// Work in stages. A stage begins when all blocks of the one before are done.
///
/// It owns everything it needs, and [`run`](crate::run) gives it back in the end.
pub trait Work: Send + Sync + 'static {
    /// How many blocks each stage has.
    fn stages(&self) -> &[u32];

    /// Several threads do this at the same time, in any order. So the result of a block must not
    /// depend on any other block of the same stage.
    fn do_block(&self, stage: u32, block: u32);
}

/// What a panic says.
type Panic = Box<dyn Any + Send>;

/// Work, and how far it is.
pub struct Shared<W> {
    pub work: W,
    /// The stage in the upper half, and the next block that nobody has taken in the lower one.
    /// Both are one number, so that a thread that comes late cannot take a block of a stage that
    /// it does not know about yet.
    next: AtomicU64,
    /// How many blocks of this stage are done.
    done: AtomicU32,
    /// The first block of the stage that panicked. It is the same one with any number of threads,
    /// because the stage still goes on to its end.
    panic: Mutex<Option<(u32, Panic)>>,
}

impl<W: Work> Shared<W> {
    pub fn new(work: W) -> Shared<W> {
        let first = first_with_blocks(work.stages(), 0);
        Shared {
            work,
            next: AtomicU64::new(begin(first)),
            done: AtomicU32::new(0),
            panic: Mutex::new(None),
        }
    }

    /// Takes one block after the other, until all of the work is done.
    pub fn help(&self) {
        let stages = self.work.stages();
        let mut looks = 0;
        loop {
            let next = self.next.load(Ordering::Acquire);
            let (stage, block) = ((next >> 32) as u32, next as u32);
            let Some(count) = stages.get(stage as usize) else { return };
            if block >= *count {
                wait(&mut looks);
                continue;
            }
            let (now, then) = (Ordering::AcqRel, Ordering::Relaxed);
            if self.next.compare_exchange_weak(next, next + 1, now, then).is_err() {
                continue;
            }
            looks = 0;
            self.do_block(stage, block);
            if self.done.fetch_add(1, Ordering::AcqRel) + 1 == *count {
                self.done.store(0, Ordering::Relaxed);
                let following =
                    if self.panic().is_some() { stages.len() as u32 } else { stage + 1 };
                self.next.store(begin(first_with_blocks(stages, following)), Ordering::Release);
            }
        }
    }

    fn do_block(&self, stage: u32, block: u32) {
        let result = catch_unwind(AssertUnwindSafe(|| self.work.do_block(stage, block)));
        if let Err(new) = result {
            let mut panic = self.panic();
            if panic.as_ref().is_none_or(|(first, _)| block < *first) {
                *panic = Some((block, new));
            }
        }
    }

    fn panic(&self) -> std::sync::MutexGuard<'_, Option<(u32, Panic)>> {
        self.panic.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The work, or what it said when it panicked.
    pub fn end(self) -> Result<W, Panic> {
        match self.panic.into_inner().unwrap_or_else(PoisonError::into_inner) {
            Some((_, panic)) => Err(panic),
            None => Ok(self.work),
        }
    }
}

/// The first stage from here on that has anything to do.
fn first_with_blocks(stages: &[u32], from: u32) -> u32 {
    let empty = stages.iter().skip(from as usize).take_while(|count| **count == 0);
    from + empty.count() as u32
}

/// Nobody has taken anything of this stage.
fn begin(stage: u32) -> u64 {
    u64::from(stage) << 32
}

/// Waits a moment. Whoever has waited for long lets other programs go first, because one of them
/// may keep the core that everybody waits for.
pub fn wait(looks: &mut u32) {
    if *looks < LOOKS {
        *looks += 1;
        spin_loop();
    } else {
        yield_now();
    }
}
